use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use picasa_format::FolderMeta;
use picasa_format::folder::{INI_NAMES, ORIGINALS_DIRS};

use crate::metadata::{self, Metadata};

/// Extensions (lowercase) of the pictures we can decode, RAW files apart.
pub const PHOTO_EXTENSIONS: [&str; 9] = [
    "jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "webp", "jpe",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Photo {
    pub path: PathBuf,
    pub file_name: String,
    pub modified: SystemTime,
    pub size: u64,
    /// The untouched file Picasa set aside when an edit was saved into this
    /// one, if there is one.
    pub original: Option<PathBuf>,
    /// What the file says about itself; `None` until it has been read,
    /// which a scan leaves for later because it takes far longer than
    /// listing the folder.
    pub embedded: Option<Metadata>,
}

/// Enough about a file to tell whether it changed since it was last read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub modified: SystemTime,
    pub size: u64,
}

impl Stamp {
    fn of(meta: &std::fs::Metadata) -> Self {
        Stamp {
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            size: meta.len(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub path: PathBuf,
    pub meta: Option<FolderMeta>,
    /// The ini file `meta` was read from, as it was then.
    pub ini: Option<Stamp>,
    /// In the order of [`compare_names`].
    pub photos: Vec<Photo>,
}

impl Folder {
    pub fn display_name(&self) -> String {
        if let Some(name) = self.meta.as_ref().and_then(FolderMeta::name) {
            return name.to_owned();
        }
        match self.path.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => self.path.display().to_string(),
        }
    }

    /// Reads the folder's ini again, unless the file is as it was.
    pub fn reload_meta(&mut self) {
        let (meta, ini) = load_meta(&self.path, Some(self));
        self.meta = meta;
        self.ini = ini;
    }
}

/// The order of the photos in a folder: by name without regard to case, as
/// on the file systems Picasa ran on, and names that differ only in case
/// in a fixed order of their own.
#[must_use]
pub fn compare_names(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

pub(crate) fn sort_photos(photos: &mut [Photo]) {
    photos.sort_by_cached_key(|p| (p.file_name.to_lowercase(), p.file_name.clone()));
}

/// What earlier scans found, by folder: a file that has not changed since
/// is not read again.
pub type Known = HashMap<PathBuf, Folder>;

/// Hidden directories are skipped, which covers Picasa's `.picasaoriginals`
/// backups, and symlinked directories are not followed. Unreadable
/// directories are skipped silently: a partial library is more useful than
/// none.
#[must_use]
pub fn scan(root: &Path) -> Vec<Folder> {
    scan_with(root, &Known::new(), &[])
}

/// Like [`scan`], leaving out `excluded` directories and all inside them.
#[must_use]
pub fn scan_with(root: &Path, known: &Known, excluded: &[PathBuf]) -> Vec<Folder> {
    let mut folders = Vec::new();
    walk(root, known, excluded, &mut folders);
    folders.sort_by(|a, b| a.path.cmp(&b.path));
    folders
}

fn walk(dir: &Path, known: &Known, excluded: &[PathBuf], out: &mut Vec<Folder>) {
    if excluded.iter().any(|e| e == dir) {
        return;
    }
    let (folder, children) = scan_dir(dir, known.get(dir));
    out.extend(folder);
    for child in children {
        walk(&child, known, excluded, out);
    }
}

/// One directory, without those inside it, which are returned for the
/// caller to visit. `None` if it holds no photos.
#[must_use]
pub fn scan_dir(dir: &Path, known: Option<&Folder>) -> (Option<Folder>, Vec<PathBuf>) {
    // Before anything is read: a save cut short may have left the folder
    // without the photo, or with edits listed that are already in it.
    let _ = crate::save::recover(dir);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (None, Vec::new());
    };
    let mut photos = Vec::new();
    let mut children = Vec::new();

    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if !file_name.starts_with('.') {
                children.push(entry.path());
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
        let stamp = Stamp::of(&meta);
        photos.push(Photo {
            path,
            file_name,
            modified: stamp.modified,
            size: stamp.size,
            original: None,
            embedded: None,
        });
    }
    children.sort();

    if photos.is_empty() {
        return (None, children);
    }
    sort_photos(&mut photos);
    let originals = originals(dir);
    let before: HashMap<&str, &Photo> = known.map_or_default(|folder| {
        let photos = folder.photos.iter();
        photos.map(|p| (&*p.file_name, p)).collect()
    });
    for photo in &mut photos {
        photo.original = originals.get(&photo.file_name.to_lowercase()).cloned();
        if let Some(old) = before.get(&*photo.file_name)
            && (old.modified, old.size) == (photo.modified, photo.size)
        {
            photo.embedded.clone_from(&old.embedded);
        }
    }
    let (meta, ini) = load_meta(dir, known);
    let folder = Folder {
        path: dir.to_owned(),
        meta,
        ini,
        photos,
    };
    (Some(folder), children)
}

fn load_meta(dir: &Path, known: Option<&Folder>) -> (Option<FolderMeta>, Option<Stamp>) {
    let stamp = INI_NAMES
        .iter()
        .find_map(|name| std::fs::metadata(dir.join(name)).ok())
        .map(|meta| Stamp::of(&meta));
    if let Some(known) = known
        && stamp.is_some()
        && known.ini == stamp
        && known.meta.is_some()
    {
        return (known.meta.clone(), stamp);
    }
    (FolderMeta::load(dir).ok().flatten(), stamp)
}

/// Reads what the photos say about themselves, several at a time: one
/// answer for each path, in their order. `None` for a photo that could not
/// be looked at, which is not the same as one that says nothing: its
/// caption must not be taken for absent and written over.
/// Blocking, and slow on a large list.
#[must_use]
pub fn read_embedded(paths: &[PathBuf]) -> Vec<Option<Metadata>> {
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().min(8));
    let chunk = paths.len().div_ceil(workers).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = paths
            .chunks(chunk)
            .map(|chunk| {
                let reading = scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|path| metadata::read(path).ok())
                        .collect::<Vec<_>>()
                });
                (chunk.len(), reading)
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|(count, reading)| reading.join().unwrap_or_else(|_| vec![None; count]))
            .collect()
    })
}

/// Whether a file is listed in the library: a picture in one of the
/// formats read here, a camera's RAW file, or a video.
#[must_use]
pub fn is_photo(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PHOTO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        || crate::raw::is_raw(path)
        || crate::video::is_video(path)
}

fn originals(dir: &Path) -> HashMap<String, PathBuf> {
    let mut found = HashMap::new();
    // Only the hidden directory: a visible `Originals` folder (which very
    // old versions used) is scanned as a folder of its own, so its photos
    // are still reachable.
    let Ok(entries) = std::fs::read_dir(dir.join(ORIGINALS_DIRS[0])) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_photo(&path) {
            found.insert(entry.file_name().to_string_lossy().to_lowercase(), path);
        }
    }
    found
}
