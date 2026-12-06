//! What the app remembers between runs, besides the index: which folders
//! it shows, how the library is laid out, and the albums.

use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use picasa_format::{Album, FolderMeta, IniDocument};

use crate::model::{FolderSort, FolderView, PhotoSort, View};

/// The three things Picasa's Folder Manager can say about a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Scanned now and watched for changes from then on.
    Always,
    /// Scanned when added, and again only when asked.
    Once,
    /// Left out, though it is inside a folder that is shown.
    Excluded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    pub path: PathBuf,
    pub mode: Mode,
}

/// The folders with one of the modes.
pub fn with_mode(roots: &[Root], mode: Mode) -> Vec<PathBuf> {
    let roots = roots.iter().filter(|root| root.mode == mode);
    roots.map(|root| root.path.clone()).collect()
}

/// What the Folder Manager shows for a folder: its own mode, or failing
/// that the one it has from the nearest folder above it.
pub fn mode_of(roots: &[Root], path: &Path) -> Option<Mode> {
    roots
        .iter()
        .filter(|root| path.starts_with(&root.path))
        .max_by_key(|root| root.path.as_os_str().len())
        .map(|root| root.mode)
}

/// Gives `path` a mode (`None`: takes it out of the library). As in
/// Picasa, the choice goes for everything inside the folder too.
pub fn set_mode(roots: &mut Vec<Root>, path: &Path, mode: Option<Mode>) {
    roots.retain(|root| !root.path.starts_with(path));
    let above = mode_of(roots, path).filter(|above| *above != Mode::Excluded);
    let wanted = match (mode, above) {
        // Inside a shown folder, leaving out is an exclusion.
        (None | Some(Mode::Excluded), Some(_)) => Some(Mode::Excluded),
        (None | Some(Mode::Excluded), None) => None,
        (mode, _) => mode,
    };
    if let Some(mode) = wanted
        && mode_of(roots, path) != Some(mode)
    {
        roots.push(Root {
            path: path.to_owned(),
            mode,
        });
    }
}

/// In one step, so a crash cannot leave half of what was remembered.
fn write_whole(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(".tmp");
    let temporary = file.with_file_name(name);
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(temporary, file)
}

const ONCE: &str = "once\t";
const EXCLUDED: &str = "exclude\t";

/// One folder per line; a watched one is just its path, which is also all
/// that earlier versions wrote.
pub fn load_roots(file: &Path) -> Vec<Root> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines()
        .filter(|l| !l.is_empty())
        .map(|line| {
            let (mode, path) = if let Some(path) = line.strip_prefix(ONCE) {
                (Mode::Once, path)
            } else if let Some(path) = line.strip_prefix(EXCLUDED) {
                (Mode::Excluded, path)
            } else {
                (Mode::Always, line)
            };
            Root {
                path: PathBuf::from(path),
                mode,
            }
        })
        .collect()
}

pub fn save_roots(file: &Path, roots: &[Root]) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = String::new();
    for root in roots {
        text.push_str(match root.mode {
            Mode::Always => "",
            Mode::Once => ONCE,
            Mode::Excluded => EXCLUDED,
        });
        text.push_str(&root.path.to_string_lossy());
        text.push('\n');
    }
    write_whole(file, text.as_bytes())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub view: View,
    pub tags_panel: bool,
    /// How long the slideshow stays on each photo.
    pub slideshow_seconds: u8,
}

/// The display times Picasa's slideshow offered.
pub const SLIDESHOW_SECONDS: std::ops::RangeInclusive<u8> = 1..=20;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            view: View::default(),
            tags_panel: false,
            slideshow_seconds: 3,
        }
    }
}

const VIEW: &str = "View";
const SLIDESHOW: &str = "Slideshow";

impl Settings {
    pub fn load(file: &Path) -> Self {
        let doc = IniDocument::parse(&std::fs::read(file).unwrap_or_default());
        let get = |key: &str| doc.section(VIEW).and_then(|section| section.get(key));
        let on = |key: &str| get(key) == Some("yes");
        Settings {
            view: View {
                folders: get("folders")
                    .and_then(FolderView::from_id)
                    .unwrap_or_default(),
                folder_sort: get("folder_sort")
                    .and_then(FolderSort::from_id)
                    .unwrap_or_default(),
                reverse: on("reverse"),
                photo_sort: get("photo_sort")
                    .and_then(PhotoSort::from_id)
                    .unwrap_or_default(),
                show_hidden: on("hidden"),
            },
            tags_panel: on("tags"),
            slideshow_seconds: doc
                .section(SLIDESHOW)
                .and_then(|section| section.get("seconds")?.parse().ok())
                .filter(|seconds| SLIDESHOW_SECONDS.contains(seconds))
                .unwrap_or(Settings::default().slideshow_seconds),
        }
    }

    pub fn save(self, file: &Path) -> io::Result<()> {
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // Read first: a newer version may keep things here this one does
        // not know.
        let mut doc = IniDocument::parse(&std::fs::read(file).unwrap_or_default());
        let section = doc.section_or_insert(VIEW);
        let yes_no = |on: bool| if on { "yes" } else { "no" };
        section.set("folders", self.view.folders.id());
        section.set("folder_sort", self.view.folder_sort.id());
        section.set("reverse", yes_no(self.view.reverse));
        section.set("photo_sort", self.view.photo_sort.id());
        section.set("hidden", yes_no(self.view.show_hidden));
        section.set("tags", yes_no(self.tags_panel));
        doc.section_or_insert(SLIDESHOW)
            .set("seconds", &self.slideshow_seconds.to_string());
        write_whole(file, &doc.to_bytes())
    }
}

/// The albums made or changed here. The folders' ini files define an album
/// only where one of its photos is, so an album with no photos, or one
/// whose folders cannot be written to, would otherwise be forgotten.
#[derive(Debug, Default)]
pub struct AlbumStore {
    file: Option<PathBuf>,
    meta: FolderMeta,
}

impl AlbumStore {
    pub fn load(file: Option<PathBuf>) -> Self {
        let bytes = file.as_ref().and_then(|file| std::fs::read(file).ok());
        AlbumStore {
            file,
            meta: FolderMeta::parse(&bytes.unwrap_or_default()),
        }
    }

    pub fn albums(&self) -> Vec<Album> {
        self.meta.albums()
    }

    pub fn set(&mut self, album: &Album) -> io::Result<()> {
        self.meta.set_album(album);
        self.save()
    }

    pub fn remove(&mut self, token: &str) -> io::Result<()> {
        self.meta.remove_album(token);
        self.save()
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        write_whole(file, &self.meta.doc.to_bytes())
    }
}

/// An album id in the form of Picasa's: 32 hexadecimal digits.
pub fn new_token() -> String {
    let random = || {
        let mut hasher = std::hash::RandomState::new().build_hasher();
        hasher.write_u32(std::process::id());
        hasher.finish()
    };
    format!("{:016x}{:016x}", random(), random())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::temp_dir;

    fn root(path: &str, mode: Mode) -> Root {
        Root {
            path: PathBuf::from(path),
            mode,
        }
    }

    #[test]
    fn roots_file_round_trips() {
        let dir = temp_dir("roots");
        let file = dir.join("nested/folders.txt");
        assert_eq!(load_roots(&file), []);
        let roots = vec![
            root("/photos/a b", Mode::Always),
            root("/more", Mode::Once),
            root("/photos/a b/private", Mode::Excluded),
        ];
        save_roots(&file, &roots).unwrap();
        assert_eq!(load_roots(&file), roots);
        // The file of a version that only knew watched folders.
        std::fs::write(&file, "/old/one\n/old/two\n").unwrap();
        assert_eq!(
            load_roots(&file),
            [
                root("/old/one", Mode::Always),
                root("/old/two", Mode::Always)
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folder_manager_modes() {
        let mut roots = Vec::new();
        let path = Path::new;
        set_mode(&mut roots, path("/p"), Some(Mode::Always));
        set_mode(&mut roots, path("/p/sub"), Some(Mode::Always));
        assert_eq!(roots, [root("/p", Mode::Always)]);
        assert_eq!(mode_of(&roots, path("/p/sub/deep")), Some(Mode::Always));
        assert_eq!(mode_of(&roots, path("/q")), None);

        // Removing a folder inside a shown one leaves it out.
        set_mode(&mut roots, path("/p/sub"), None);
        assert_eq!(
            roots,
            [root("/p", Mode::Always), root("/p/sub", Mode::Excluded)]
        );
        assert_eq!(mode_of(&roots, path("/p/sub/deep")), Some(Mode::Excluded));
        set_mode(&mut roots, path("/p/sub/deep"), Some(Mode::Once));
        assert_eq!(mode_of(&roots, path("/p/sub/deep")), Some(Mode::Once));

        // The choice for a folder is the choice for all inside it.
        set_mode(&mut roots, path("/p"), None);
        assert_eq!(roots, []);
        set_mode(&mut roots, path("/q"), None);
        assert_eq!(roots, []);
    }

    #[test]
    fn settings_and_albums_are_remembered() {
        let dir = temp_dir("settings");
        let file = dir.join("settings.ini");
        assert_eq!(Settings::load(&file), Settings::default());
        let settings = Settings {
            view: View {
                folders: FolderView::Tree,
                folder_sort: FolderSort::Size,
                reverse: true,
                photo_sort: PhotoSort::Date,
                show_hidden: true,
            },
            tags_panel: true,
            slideshow_seconds: 7,
        };
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file), settings);

        let file = dir.join("albums.ini");
        let mut store = AlbumStore::load(Some(file.clone()));
        let token = new_token();
        assert_eq!(token.len(), 32);
        assert_ne!(token, new_token());
        let album = Album {
            token,
            name: Some("Viatges".into()),
            date: None,
            description: None,
        };
        store.set(&album).unwrap();
        let saved = AlbumStore::load(Some(file.clone())).albums();
        assert_eq!(saved, std::slice::from_ref(&album));
        store.remove(&album.token).unwrap();
        assert_eq!(AlbumStore::load(Some(file)).albums(), []);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
