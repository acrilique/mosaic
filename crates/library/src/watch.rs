//! Tells when something changes inside the watched folders, so the library
//! can follow without being asked to refresh.

use std::path::{Path, PathBuf};

use notify::{EventKind, RecursiveMode, Watcher as _};

/// Watching goes on for as long as this is kept.
pub struct Watcher {
    _inner: notify::RecommendedWatcher,
}

/// Calls `changed` (on a thread of its own) with each directory whose
/// contents may no longer be what a scan found. The same directory is
/// often reported many times over.
pub fn watch(
    roots: &[PathBuf],
    changed: impl Fn(PathBuf) + Send + 'static,
) -> notify::Result<Watcher> {
    let watched = roots.to_vec();
    let mut inner = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else {
            return;
        };
        // Reading a photo is not a change to it.
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        for path in &event.paths {
            if let Some(dir) = affected(path, &watched) {
                changed(dir);
            }
        }
    })?;
    for root in roots {
        // A root that cannot be watched (unplugged, say) must not keep
        // the others from being watched.
        let _ = inner.watch(root, RecursiveMode::Recursive);
    }
    Ok(Watcher { _inner: inner })
}

/// The photo folder a changed path belongs to. What happens inside a
/// hidden directory (the originals Picasa set aside) concerns the folder
/// that holds it, unless it is itself a folder the user asked to watch.
fn affected(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    let mut dir = path.parent()?;
    while dir
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        && !roots.iter().any(|root| root == dir)
    {
        dir = dir.parent()?;
    }
    Some(dir.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_reported_for_the_folder_they_concern() {
        let roots = [PathBuf::from("/p"), PathBuf::from("/q/.fotos")];
        let dir = |path: &str| affected(Path::new(path), &roots);
        assert_eq!(dir("/p/estiu/a.jpg"), Some("/p/estiu".into()));
        assert_eq!(dir("/p/estiu/.picasa.ini"), Some("/p/estiu".into()));
        assert_eq!(
            dir("/p/estiu/.picasaoriginals/a.jpg"),
            Some("/p/estiu".into())
        );
        // A folder that appeared or went is a change to the one above.
        assert_eq!(dir("/p/estiu"), Some("/p".into()));
        assert_eq!(dir("/q/.fotos/a.jpg"), Some("/q/.fotos".into()));
        assert_eq!(
            dir("/q/.fotos/.picasaoriginals/a.jpg"),
            Some("/q/.fotos".into())
        );
    }
}
