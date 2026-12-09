//! Renaming, moving and deleting photos on disk. Whatever the folder's ini
//! records about a photo goes with it, and so does the original Picasa set
//! aside when the photo was saved, with its own record.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use picasa_format::FolderMeta;
use picasa_format::folder::INI_NAMES;

use crate::save::{original_of, originals_dir, store_kept};

fn exists_error(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("{} already exists", path.display()),
    )
}

/// Whether `to` is only found because the disk takes it for `from`, as
/// where the case of letters does not tell names apart: the folder then
/// lists no file under the new name as it is written.
fn same_file_renamed(from: &Path, to: &Path) -> bool {
    let (Some(old), Some(new)) = (from.file_name(), to.file_name()) else {
        return false;
    };
    if from.parent() != to.parent()
        || old == new
        || old.to_string_lossy().to_lowercase() != new.to_string_lossy().to_lowercase()
    {
        return false;
    }
    let Some(Ok(entries)) = to.parent().map(std::fs::read_dir) else {
        return false;
    };
    !entries.flatten().any(|entry| entry.file_name() == new)
}

/// A plain rename where that is possible; a copy where the destination is
/// on another disk.
fn relocate(from: &Path, to: &Path) -> io::Result<()> {
    // Checked first because a rename silently replaces what is there.
    if to.symlink_metadata().is_ok() && !same_file_renamed(from, to) {
        return Err(exists_error(to));
    }
    match std::fs::rename(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            std::fs::copy(from, to)?;
            std::fs::remove_file(from)
        }
        other => other,
    }
}

/// Moves a photo's record from one ini to another (which may be the same
/// one, for a rename).
fn carry_record(from: &Path, name: &str, to: &Path, new_name: &str) -> io::Result<()> {
    let Some(mut source) = FolderMeta::load(from)? else {
        return Ok(());
    };
    let Some(record) = source.take_image(name) else {
        return Ok(());
    };
    if from == to {
        let definitions = source.clone();
        source.put_image(new_name, record, &definitions);
        return source.save(from);
    }
    let mut target = FolderMeta::load(to)?.unwrap_or_default();
    target.put_image(new_name, record, &source);
    target.save(to)?;
    store(&source, from)
}

/// An ini with nothing left in it is removed rather than left empty.
fn store(meta: &FolderMeta, dir: &Path) -> io::Result<()> {
    if meta.doc.sections().next().is_some() {
        return meta.save(dir);
    }
    let path = meta.path.clone().unwrap_or_else(|| dir.join(INI_NAMES[0]));
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The file in `dir` whose name is `name` but for the case of its letters.
fn same_name(dir: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let wanted = name.to_lowercase();
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_string_lossy().to_lowercase() == wanted {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

/// Moves `dir/name` to `to/new_name`. Nothing is replaced: the move is
/// refused if there is already a file of that name.
pub fn relocate_photo(dir: &Path, name: &str, to: &Path, new_name: &str) -> io::Result<()> {
    if dir == to && name == new_name {
        return Ok(());
    }
    // The ini and the originals know a photo by its name whatever the case
    // of its letters, so beside one that differs only in that, the two
    // would share a record and an original. Checked before anything moves,
    // the original's place too: found taken afterwards, the photo would
    // have gone on without it.
    let itself = dir == to && name.to_lowercase() == new_name.to_lowercase();
    if !itself {
        if let Some(taken) = same_name(to, new_name)? {
            return Err(exists_error(&taken));
        }
        if let Some(taken) = original_of(to, new_name) {
            return Err(exists_error(&taken));
        }
    }
    let original = original_of(dir, name);
    relocate(&dir.join(name), &to.join(new_name))?;
    carry_record(dir, name, to, new_name)?;

    let Some(original) = original else {
        return Ok(());
    };
    let (kept_from, kept_to) = (originals_dir(dir), originals_dir(to));
    std::fs::create_dir_all(&kept_to)?;
    relocate(&original, &kept_to.join(new_name))?;
    let Some(mut source) = FolderMeta::load(&kept_from)? else {
        return Ok(());
    };
    if let Some(record) = source.take_image(name) {
        if kept_from == kept_to {
            let definitions = source.clone();
            source.put_image(new_name, record, &definitions);
        } else {
            let mut target = FolderMeta::load(&kept_to)?.unwrap_or_default();
            target.put_image(new_name, record, &source);
            target.save(&kept_to)?;
        }
    }
    store_kept(&source, &kept_from)
}

pub fn rename(dir: &Path, name: &str, new_name: &str) -> io::Result<()> {
    relocate_photo(dir, name, dir, new_name)
}

pub fn move_to(dir: &Path, name: &str, to: &Path) -> io::Result<()> {
    std::fs::create_dir_all(to)?;
    relocate_photo(dir, name, to, name)
}

/// Sends the photo to the system's trash, and its original with it, so
/// that both pictures can be had back. What the ini recorded of the photo
/// is not kept.
pub fn delete(dir: &Path, name: &str) -> io::Result<()> {
    let to_trash = |path: PathBuf| trash::delete(path).map_err(io::Error::other);
    to_trash(dir.join(name))?;
    if let Some(mut meta) = FolderMeta::load(dir)?
        && meta.take_image(name).is_some()
    {
        store(&meta, dir)?;
    }
    let Some(original) = original_of(dir, name) else {
        return Ok(());
    };
    to_trash(original)?;
    let kept_dir = originals_dir(dir);
    if let Some(mut kept) = FolderMeta::load(&kept_dir)? {
        kept.take_image(name);
        store_kept(&kept, &kept_dir)?;
    } else {
        let _ = std::fs::remove_dir(kept_dir);
    }
    Ok(())
}

/// The name of the photo at `index` among those renamed together: the
/// first takes the name as typed, the rest a number after it, as in
/// Picasa. `extras` (the date, the size in pixels) come in between.
#[must_use]
pub fn batch_name(base: &str, extras: &[String], index: usize, extension: &str) -> String {
    let mut name = base.to_owned();
    for extra in extras {
        name.push('_');
        name.push_str(extra);
    }
    if index > 0 {
        let _ = write!(name, "-{index}");
    }
    if !extension.is_empty() {
        name.push('.');
        name.push_str(extension);
    }
    name
}
