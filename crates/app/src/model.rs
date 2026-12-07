use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime};
use mosaic_library::detect::Scanned;
use mosaic_library::faces::same_face;
use mosaic_library::scan::{Known, Stamp};
use mosaic_library::{Edits, FaceCache, Folder, Metadata, Photo};
use picasa_format::folder::UNKNOWN_CONTACT;
use picasa_format::{Album, Face, FolderMeta, Rect64};
use rust_i18n::t;

use crate::i18n;

/// A photo, addressed by position in [`Library::folders`]. Positions shift
/// whenever folders or photos come and go; what must outlive that is kept
/// as a path and looked up again with [`Library::id_of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PhotoId {
    pub folder: usize,
    pub photo: usize,
}

/// The three groups of Picasa's left-hand list, in the order it shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Album,
    Person,
    Folder,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Album, Kind::Person, Kind::Folder];

    pub fn label(self) -> String {
        match self {
            Kind::Album => t!("group.albums"),
            Kind::Person => t!("group.people"),
            Kind::Folder => t!("group.folders"),
        }
        .into_owned()
    }
}

/// Identifies a collection across rebuilds, when positions can shift.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Starred,
    Album(String),
    Person(String),
    /// The photos with a face nobody has named, as in Picasa's list.
    Unnamed,
    Folder(PathBuf),
}

#[derive(Debug, Clone)]
pub struct Collection {
    pub key: Key,
    pub kind: Kind,
    pub title: String,
    pub date: Option<NaiveDate>,
    pub description: String,
    pub photos: Vec<PhotoId>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub starred: bool,
    pub faces: bool,
    pub query: String,
    /// Only photos from this day on.
    pub since: Option<NaiveDate>,
}

/// A choice the settings file remembers by a short name.
macro_rules! choice {
    ($(#[$doc:meta])* $name:ident { $($variant:ident = $id:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub enum $name {
            #[default]
            $($variant),+
        }

        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),+];

            pub fn id(self) -> &'static str {
                match self {
                    $($name::$variant => $id),+
                }
            }

            pub fn from_id(id: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|choice| choice.id() == id)
            }
        }
    };
}

choice!(
    /// How the folders are listed.
    FolderView {
        Flat = "flat",
        Tree = "tree",
    }
);

choice!(
    /// The order of the flat folder list, as in Picasa's View > Folder View.
    FolderSort {
        Created = "created",
        Changed = "changed",
        Size = "size",
        Name = "name",
    }
);

choice!(
    /// The order of the photos inside each folder or album.
    PhotoSort {
        Name = "name",
        Date = "date",
        Size = "size",
    }
);

/// How the library is laid out, as opposed to what is left out of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct View {
    pub folders: FolderView,
    pub folder_sort: FolderSort,
    pub reverse: bool,
    pub photo_sort: PhotoSort,
    pub show_hidden: bool,
}

/// A face of a photo, in the form the ini has for one, with the name of
/// whose it is.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceInfo {
    pub face: Face,
    /// `None` for a face nobody has named, or whose contact has no name
    /// anywhere.
    pub name: Option<String>,
    /// Whether the ini has it. One that was only found by looking at the
    /// photo is not written there until it has a name.
    pub in_ini: bool,
}

/// A part of a photo the user said is no face, or none to be named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ignored {
    /// Relative to the photo as the file stores it, like the ini's.
    pub rect: Rect64,
    /// Whether the ini had it, as a face of nobody, and lost it to this:
    /// brought back, it is written there again, since nothing else may
    /// know of it.
    pub from_ini: bool,
}

/// What is known of faces apart from the ini files: what looking at the
/// photos found, and what of that is to be left out.
#[derive(Debug, Default)]
pub struct Found {
    pub cache: FaceCache,
    pub ignored: HashMap<PathBuf, Vec<Ignored>>,
}

/// Per-photo facts pulled out of the folder's ini and the photo itself
/// once, so filtering and drawing never have to search them.
#[derive(Debug, Clone, Default)]
pub struct PhotoInfo {
    pub starred: bool,
    pub hidden: bool,
    pub has_faces: bool,
    /// Those of the ini, then those only found by looking, without the
    /// ignored ones.
    pub faces: Vec<FaceInfo>,
    pub ignored: Vec<Ignored>,
    pub people: Vec<String>,
    pub albums: Vec<String>,
    pub caption: Option<String>,
    pub tags: Vec<String>,
    /// When it was taken, or failing that when the file last changed.
    pub date: NaiveDateTime,
    pub edits: Edits,
    /// Edits taken back with Undo, the last one first in line for Redo.
    pub redo: Vec<picasa_format::Filter>,
    /// What Picasa called each recorded edit, with whether we render it.
    pub edit_names: Vec<(String, bool)>,
    lower_name: String,
    /// Everything a search looks through, in lower case.
    haystack: String,
}

/// A folder whose ini could not be written, and why.
pub type FolderError = (PathBuf, io::Error);

#[derive(Default)]
pub struct Library {
    /// Sorted by path.
    pub folders: Vec<Folder>,
    by_path: HashMap<PathBuf, usize>,
    /// The folders the user added, under which the tree view hangs the rest.
    roots: Vec<PathBuf>,
    /// Picasa's central contact list.
    central: BTreeMap<String, String>,
    /// The people named or renamed here.
    own: BTreeMap<String, String>,
    /// Contact id to name: what the folders' ini files say, overridden by
    /// Picasa's central contact list where that knows the id, and that by
    /// the app's own list, where a change made here goes first.
    names: HashMap<String, String>,
    /// Every person there is, by name: those in the photos and those of
    /// the app's own list.
    people: Vec<String>,
    found: Found,
    infos: Vec<Vec<PhotoInfo>>,
    filter: Filter,
    view: View,
    /// Albums known apart from the folders' ini files, which only list
    /// the albums that have photos.
    albums: Vec<Album>,
    pub collections: Vec<Collection>,
    /// Goes up whenever what the index holds changes.
    revision: u64,
    /// The folders changed from here since [`Library::take_written`]: a
    /// scan that was running meanwhile may have seen them as they were.
    written: HashSet<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Header(usize),
    Thumbs {
        collection: usize,
        start: usize,
        end: usize,
    },
}

impl Row {
    pub fn collection(self) -> usize {
        match self {
            Row::Header(collection) | Row::Thumbs { collection, .. } => collection,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarRow {
    Group(Kind, usize),
    Year(i32),
    Item {
        collection: usize,
        depth: usize,
        /// In the tree view, for a folder with folders inside it: whether
        /// those are shown.
        open: Option<bool>,
    },
    /// A directory of the tree view that holds folders but no photos.
    Dir {
        path: PathBuf,
        depth: usize,
        open: bool,
    },
}

impl SidebarRow {
    pub fn collection(&self) -> Option<usize> {
        match self {
            SidebarRow::Item { collection, .. } => Some(*collection),
            _ => None,
        }
    }
}

/// Blocking: run off the UI thread. Folders are scanned afresh, except
/// those of `once` that `known` already has, which are taken from it
/// whatever has happened in them since.
pub fn scan_roots(
    always: &[PathBuf],
    once: &[PathBuf],
    excluded: &[PathBuf],
    known: Vec<Folder>,
) -> Vec<Folder> {
    let mut folders = Vec::new();
    let mut scan_once = Vec::new();
    // What a scan of the folders around them must not look into.
    let mut settled = excluded.to_vec();
    for root in once {
        let kept: Vec<&Folder> = known
            .iter()
            .filter(|f| f.path.starts_with(root))
            .filter(|f| !excluded.iter().any(|e| f.path.starts_with(e)))
            .collect();
        if kept.is_empty() {
            scan_once.push(root);
        } else {
            settled.push(root.clone());
        }
        folders.extend(kept.into_iter().cloned());
    }
    let known: Known = known.into_iter().map(|f| (f.path.clone(), f)).collect();
    for root in always {
        folders.extend(mosaic_library::scan::scan_with(root, &known, &settled));
    }
    for root in scan_once {
        folders.extend(mosaic_library::scan::scan_with(root, &known, excluded));
    }
    // Roots may overlap; show each folder once.
    folders.sort_by(|a, b| a.path.cmp(&b.path));
    folders.dedup_by(|a, b| a.path == b.path);
    folders
}

/// Blocking. What became of the directories `dirs` since they were scanned:
/// each with the folder it now is, or `None` if it holds no photos any more.
/// `existing` are the paths of all the folders of the library.
pub fn rescan(
    dirs: &[PathBuf],
    known: &Known,
    existing: &[PathBuf],
    excluded: &[PathBuf],
) -> Vec<(PathBuf, Option<Folder>)> {
    let mut out = Vec::new();
    for dir in dirs {
        if excluded.iter().any(|e| dir.starts_with(e)) {
            continue;
        }
        let (folder, children) = mosaic_library::scan::scan_dir(dir, known.get(dir));
        out.push((dir.clone(), folder));
        // A directory that is new here was not being watched while it
        // filled up, so all of it is looked at.
        for child in children {
            if !existing.iter().any(|e| e.starts_with(&child)) {
                let found = mosaic_library::scan::scan_with(&child, known, excluded);
                out.extend(found.into_iter().map(|f| (f.path.clone(), Some(f))));
            }
        }
        for gone in existing {
            if gone != dir && gone.starts_with(dir) && !gone.is_dir() {
                out.push((gone.clone(), None));
            }
        }
    }
    out
}

pub fn central_names(picasa_dirs: &[PathBuf]) -> BTreeMap<String, String> {
    let mut central = BTreeMap::new();
    for dir in picasa_dirs {
        if let Ok(xml) = std::fs::read_to_string(dir.join("contacts/contacts.xml")) {
            central.extend(picasa_format::contacts::parse(&xml));
        }
    }
    central
}

/// Blocking: scans `roots` and reads Picasa's contact list.
#[cfg(test)]
pub fn load(roots: &[PathBuf], picasa_dirs: &[PathBuf]) -> Library {
    let folders = scan_roots(roots, &[], &[], Vec::new());
    let mut library = Library::new(folders, central_names(picasa_dirs));
    library.set_roots(roots.to_vec());
    library
}

/// Where Picasa keeps its data on this machine, if it was ever installed:
/// its usual place on Windows, or inside a Wine prefix elsewhere.
/// `MOSAIC_PICASA_DIR` names another place.
pub fn find_picasa_dirs() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = std::env::var_os("MOSAIC_PICASA_DIR")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    if let Some(local) = dirs::data_local_dir() {
        candidates.push(local.join("Google/Picasa2"));
    }
    let prefixes = std::env::var_os("WINEPREFIX")
        .map(PathBuf::from)
        .into_iter()
        .chain(dirs::home_dir().map(|home| home.join(".wine")));
    for prefix in prefixes {
        let Ok(users) = std::fs::read_dir(prefix.join("drive_c/users")) else {
            continue;
        };
        for user in users.flatten() {
            for layout in [
                "AppData/Local/Google/Picasa2",
                "Local Settings/Application Data/Google/Picasa2",
            ] {
                candidates.push(user.path().join(layout));
            }
        }
    }
    candidates.retain(|dir| dir.join("contacts/contacts.xml").is_file());
    candidates.dedup();
    candidates
}

impl Library {
    pub fn new(folders: Vec<Folder>, central: BTreeMap<String, String>) -> Self {
        let mut library = Library {
            central,
            ..Library::default()
        };
        library.set_folders(folders);
        library
    }

    /// Replaces everything a scan found, keeping the filter and the view.
    pub fn set_folders(&mut self, mut folders: Vec<Folder>) {
        folders.sort_by(|a, b| a.path.cmp(&b.path));
        self.folders = folders;
        self.resolve_names();
        self.read_infos();
        self.revision += 1;
        self.index_paths();
        self.rebuild();
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn note_written(&mut self, folder: &Path) {
        self.revision += 1;
        self.written.insert(folder.to_owned());
    }

    pub fn take_written(&mut self) -> Vec<PathBuf> {
        self.written.drain().collect()
    }

    /// Works out the name of every contact again. Says whether any changed,
    /// in which case the photos of every folder may show other people.
    fn resolve_names(&mut self) -> bool {
        let mut names = HashMap::new();
        for meta in self.folders.iter().filter_map(|f| f.meta.as_ref()) {
            names.extend(meta.contacts());
        }
        // The central list is current; a folder's copy can predate a rename.
        names.extend(self.central.clone());
        names.extend(self.own.clone());
        let changed = names != self.names;
        self.names = names;
        changed
    }

    fn read_infos(&mut self) {
        self.infos = self
            .folders
            .iter()
            .map(|f| folder_infos(f, &self.names, &self.found))
            .collect();
    }

    fn index_paths(&mut self) {
        self.by_path = self
            .folders
            .iter()
            .enumerate()
            .map(|(index, f)| (f.path.clone(), index))
            .collect();
    }

    /// Puts each folder in the place of the one with its path, or takes
    /// that one out. Every [`PhotoId`] handed out before is void after.
    pub fn apply(&mut self, changes: Vec<(PathBuf, Option<Folder>)>) {
        for (path, folder) in changes {
            let at = self.folders.binary_search_by(|f| f.path.cmp(&path));
            match (at, folder) {
                (Ok(index), Some(folder)) => {
                    self.infos[index] = folder_infos(&folder, &self.names, &self.found);
                    self.folders[index] = folder;
                }
                (Ok(index), None) => {
                    self.folders.remove(index);
                    self.infos.remove(index);
                }
                (Err(index), Some(folder)) => {
                    self.infos
                        .insert(index, folder_infos(&folder, &self.names, &self.found));
                    self.folders.insert(index, folder);
                }
                (Err(_), None) => {}
            }
        }
        if self.resolve_names() {
            self.read_infos();
        }
        self.revision += 1;
        self.index_paths();
        self.rebuild();
    }

    pub fn set_roots(&mut self, roots: Vec<PathBuf>) {
        self.roots = roots;
    }

    pub fn set_albums(&mut self, albums: Vec<Album>) {
        self.albums = albums;
        self.rebuild();
    }

    /// Takes the app's own list of people, contact id to name.
    pub fn set_people(&mut self, own: BTreeMap<String, String>) {
        self.own = own;
        if self.resolve_names() {
            self.read_infos();
            self.revision += 1;
        }
        self.rebuild();
    }

    /// The names that can be offered for a face.
    pub fn people(&self) -> &[String] {
        &self.people
    }

    /// The person a typed name means, if there is one: capitals aside.
    pub fn person(&self, typed: &str) -> Option<&str> {
        let typed = typed.to_lowercase();
        let found = self.people.iter().find(|name| name.to_lowercase() == typed);
        found.map(String::as_str)
    }

    /// Every contact id a person goes by: Picasa gave out a new one
    /// whenever its database was rebuilt.
    pub fn contacts_of(&self, name: &str) -> Vec<String> {
        let mut ids: Vec<String> = self
            .names
            .iter()
            .filter(|(_, known)| *known == name)
            .map(|(id, _)| id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// The contact id to write for a person's face in a photo of `folder`:
    /// one that folder already uses for them, else the app's own, else any.
    pub fn contact_for(&self, name: &str, folder: Option<usize>) -> Option<String> {
        let ids = self.contacts_of(name);
        let here = folder
            .and_then(|index| self.folders[index].meta.as_ref())
            .and_then(|meta| ids.iter().find(|id| meta.mentions_contact(id)));
        let own = ids.iter().find(|id| self.own.contains_key(*id));
        here.or(own).or(ids.first()).cloned()
    }

    /// Whether anything known uses the id, with a name or without.
    pub fn knows_contact(&self, id: &str) -> bool {
        self.names.contains_key(id)
            || self
                .folders
                .iter()
                .filter_map(|f| f.meta.as_ref())
                .any(|meta| meta.mentions_contact(id))
    }

    /// The folders whose ini has a face or a name of one of the contacts.
    pub fn folders_mentioning(&self, ids: &[String]) -> Vec<usize> {
        let mentions = |f: &Folder| {
            let meta = f.meta.as_ref();
            meta.is_some_and(|meta| ids.iter().any(|id| meta.mentions_contact(id)))
        };
        (0..self.folders.len())
            .filter(|&index| mentions(&self.folders[index]))
            .collect()
    }

    pub fn photo(&self, id: PhotoId) -> &Photo {
        &self.folders[id.folder].photos[id.photo]
    }

    pub fn info(&self, id: PhotoId) -> &PhotoInfo {
        &self.infos[id.folder][id.photo]
    }

    pub fn folder_index(&self, path: &Path) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    /// The photo at `path`, wherever it is now.
    pub fn id_of(&self, path: &Path) -> Option<PhotoId> {
        let folder = self.folder_index(path.parent()?)?;
        let name = path.file_name()?.to_string_lossy();
        let photo = self.folders[folder]
            .photos
            .binary_search_by(|p| mosaic_library::scan::compare_names(&p.file_name, &name))
            .ok()?;
        Some(PhotoId { folder, photo })
    }

    pub fn photo_count(&self) -> usize {
        self.folders.iter().map(|f| f.photos.len()).sum()
    }

    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    pub fn set_filter(&mut self, filter: Filter) {
        if self.filter != filter {
            self.filter = filter;
            self.rebuild();
        }
    }

    pub fn set_view(&mut self, view: View) {
        if self.view != view {
            self.view = view;
            self.rebuild();
        }
    }

    pub fn position(&self, key: &Key) -> Option<usize> {
        self.collections.iter().position(|c| &c.key == key)
    }

    /// The days of the oldest and the newest photo.
    pub fn date_span(&self) -> Option<(NaiveDate, NaiveDate)> {
        let mut dates = self.infos.iter().flatten().map(|info| info.date.date());
        let first = dates.next()?;
        Some(dates.fold((first, first), |(low, high), date| {
            (low.min(date), high.max(date))
        }))
    }

    /// Every album there is, with its definition, by name.
    pub fn album_list(&self) -> Vec<Album> {
        let mut albums: Vec<Album> = self.album_definitions().into_values().collect();
        albums.sort_by_key(|a| {
            (
                a.name.as_deref().unwrap_or_default().to_lowercase(),
                a.token.clone(),
            )
        });
        albums
    }

    pub fn album(&self, token: &str) -> Option<Album> {
        self.album_definitions().remove(token)
    }

    /// The app's own list wins: it is where a change made here goes first.
    fn album_definitions(&self) -> HashMap<String, Album> {
        let mut found: HashMap<String, Album> = HashMap::new();
        for album in &self.albums {
            found.insert(album.token.clone(), album.clone());
        }
        for meta in self.folders.iter().filter_map(|f| f.meta.as_ref()) {
            for album in meta.albums() {
                if album.name.is_some() {
                    found.entry(album.token.clone()).or_insert(album);
                }
            }
        }
        found
    }

    /// The ini is re-read from disk first, so nothing written by another
    /// program since the scan is lost, and a file that cannot be read is
    /// never replaced by an empty one.
    pub fn update_meta(
        &mut self,
        id: PhotoId,
        change: impl FnOnce(&mut FolderMeta, &str),
    ) -> io::Result<()> {
        let name = self.photo(id).file_name.clone();
        let result = self.write_folder(id.folder, |meta, _, _| change(meta, &name));
        self.rebuild();
        result
    }

    /// One read and one write of the ini for each folder, however many of
    /// its photos change.
    pub fn update_photos(
        &mut self,
        ids: &[PhotoId],
        change: impl Fn(&mut FolderMeta, &str, &PhotoInfo),
    ) -> Result<(), FolderError> {
        let mut by_folder: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for id in ids {
            by_folder.entry(id.folder).or_default().push(id.photo);
        }
        let mut result = Ok(());
        for (folder, photos) in by_folder {
            let written = self.write_folder(folder, |meta, folder, infos| {
                for &photo in &photos {
                    change(meta, &folder.photos[photo].file_name, &infos[photo]);
                }
            });
            if let Err(e) = written {
                result = Err((self.folders[folder].path.clone(), e));
                break;
            }
        }
        self.rebuild();
        result
    }

    /// Like [`Library::update_photos`], for what an ini says of the folder
    /// itself or of its albums.
    pub fn update_folders(
        &mut self,
        folders: &[usize],
        change: impl Fn(&mut FolderMeta),
    ) -> Result<(), FolderError> {
        let mut result = Ok(());
        for &folder in folders {
            if let Err(e) = self.write_folder(folder, |meta, _, _| change(meta)) {
                result = Err((self.folders[folder].path.clone(), e));
                break;
            }
        }
        self.rebuild();
        result
    }

    /// The folders whose ini defines this album.
    pub fn folders_of_album(&self, token: &str) -> Vec<usize> {
        let defines = |f: &Folder| {
            let albums = f.meta.as_ref().map_or_default(FolderMeta::albums);
            albums.iter().any(|album| album.token == token)
        };
        (0..self.folders.len())
            .filter(|&index| defines(&self.folders[index]))
            .collect()
    }

    /// For after a photo's own metadata was rewritten: takes the file as
    /// it now is for the one that says `embedded`.
    pub fn photo_rewritten(&mut self, path: &Path, embedded: Metadata) {
        let Some(id) = self.id_of(path) else {
            return;
        };
        let photo = &mut self.folders[id.folder].photos[id.photo];
        let found = self.found.cache.get(photo).cloned();
        if let Ok(file) = std::fs::metadata(&photo.path) {
            photo.modified = file.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            photo.size = file.len();
        }
        photo.embedded = Some(embedded);
        // The picture is the one it was: only what the file says of
        // itself was written, so it need not be looked at again.
        if let Some(found) = found {
            self.found
                .cache
                .insert(photo.path.clone(), stamp(photo), found);
        }
        self.infos[id.folder] = folder_infos(&self.folders[id.folder], &self.names, &self.found);
        let folder = self.folders[id.folder].path.clone();
        self.note_written(&folder);
        self.rebuild();
    }

    fn write_folder(
        &mut self,
        index: usize,
        change: impl FnOnce(&mut FolderMeta, &Folder, &[PhotoInfo]),
    ) -> io::Result<()> {
        let folder = &mut self.folders[index];
        let mut meta = FolderMeta::load(&folder.path)?.unwrap_or_default();
        change(&mut meta, folder, &self.infos[index]);
        meta.save(&folder.path)?;
        folder.meta = Some(meta);
        // So that the next scan sees the file as the one already read.
        folder.ini = meta_stamp(folder);
        self.revision += 1;
        self.written.insert(folder.path.clone());
        if self.resolve_names() {
            self.read_infos();
        } else {
            self.infos[index] = folder_infos(&self.folders[index], &self.names, &self.found);
        }
        Ok(())
    }

    /// For after the photos of a folder or its ini were rewritten on disk
    /// (Save and Revert): reads both again.
    pub fn refresh_folder(&mut self, index: usize) -> io::Result<()> {
        let folder = &mut self.folders[index];
        let loaded = FolderMeta::load(&folder.path);
        for photo in &mut folder.photos {
            if let Ok(meta) = std::fs::metadata(&photo.path) {
                photo.modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                photo.size = meta.len();
            }
            photo.original = mosaic_library::save::original_of(&folder.path, &photo.file_name);
        }
        if let Ok(meta) = &loaded {
            folder.meta.clone_from(meta);
            folder.ini = meta_stamp(folder);
        }
        self.infos[index] = folder_infos(folder, &self.names, &self.found);
        let path = folder.path.clone();
        self.note_written(&path);
        self.rebuild();
        loaded.map(|_| ())
    }

    /// The photos nobody has read yet, with what tells them from a later
    /// version of the same file.
    pub fn unread(&self) -> Vec<(PathBuf, Stamp)> {
        let photos = self.folders.iter().flat_map(|f| &f.photos);
        photos
            .filter(|p| p.embedded.is_none())
            .map(|p| (p.path.clone(), stamp(p)))
            .collect()
    }

    /// Takes in what was read from the photos, unless a photo has changed
    /// since. Positions stay as they are.
    pub fn set_embedded(&mut self, read: Vec<(PathBuf, Stamp, Metadata)>) {
        let mut touched = HashSet::new();
        for (path, read_at, embedded) in read {
            if let Some(id) = self.id_of(&path) {
                let photo = &mut self.folders[id.folder].photos[id.photo];
                if stamp(photo) == read_at {
                    photo.embedded = Some(embedded);
                    touched.insert(id.folder);
                }
            }
        }
        for index in touched {
            self.infos[index] = folder_infos(&self.folders[index], &self.names, &self.found);
            self.revision += 1;
        }
        self.rebuild();
    }

    /// Takes the cache of what was found in the photos before.
    pub fn set_face_cache(&mut self, cache: FaceCache) {
        self.found.cache = cache;
        self.read_infos();
        self.rebuild();
    }

    /// Takes the list of what is to be left out of what was found.
    pub fn set_ignored(&mut self, ignored: HashMap<PathBuf, Vec<Ignored>>) {
        self.found.ignored = ignored;
        self.read_infos();
        self.rebuild();
    }

    /// The photos nobody has looked for faces in, as they are now.
    pub fn unscanned(&self) -> Vec<(PathBuf, Stamp)> {
        let photos = self.folders.iter().flat_map(|f| &f.photos);
        photos
            .filter(|p| self.found.cache.get(p).is_none())
            .map(|p| (p.path.clone(), stamp(p)))
            .collect()
    }

    /// Takes in what was found in the photos, unless a photo has changed
    /// since. Says whether any photo shows other faces for it: most do
    /// not, and then nothing that is drawn has changed.
    pub fn set_found(&mut self, scanned: Vec<(PathBuf, Stamp, Scanned)>) -> bool {
        let mut touched = HashSet::new();
        for (path, looked_at, scanned) in scanned {
            if let Some(id) = self.id_of(&path)
                && stamp(self.photo(id)) == looked_at
            {
                // An empty answer says as much of the faces as none.
                if !scanned.faces.is_empty() {
                    touched.insert(id.folder);
                }
                self.found.cache.insert(path, looked_at, scanned);
            }
        }
        let mut changed = false;
        for index in touched {
            let infos = folder_infos(&self.folders[index], &self.names, &self.found);
            let faces = |infos: &[PhotoInfo]| -> Vec<Vec<FaceInfo>> {
                infos.iter().map(|info| info.faces.clone()).collect()
            };
            changed |= faces(&infos) != faces(&self.infos[index]);
            self.infos[index] = infos;
        }
        if changed {
            self.rebuild();
        }
        changed
    }

    /// Lets go of what was found in photos that are no longer in the
    /// library. `roots` are the folders the library is made of and
    /// `reachable` those of them that could be looked into just now. What
    /// was found under one that could not (a disk that is not plugged in)
    /// is kept: its photos are not gone, and looking at them all again
    /// takes long.
    pub fn forget_found(&mut self, roots: &[PathBuf], reachable: &[PathBuf]) -> usize {
        let under = |roots: &[PathBuf], path: &Path| roots.iter().any(|r| path.starts_with(r));
        let gone: Vec<PathBuf> = self
            .found
            .cache
            .paths()
            .filter(|path| self.id_of(path).is_none())
            .filter(|path| under(reachable, path) || !under(roots, path))
            .map(Path::to_owned)
            .collect();
        self.found.cache.forget(&gone);
        gone.len()
    }

    /// Writes to the cache's file what was found since the last time.
    pub fn save_found(&mut self) -> io::Result<()> {
        self.found.cache.flush()
    }

    /// For a photo the app itself renamed or moved: what was found in it
    /// goes along, so it is not looked at again.
    pub fn found_moved(&mut self, from: &Path, to: &Path) {
        self.found.cache.moved(from, to);
    }

    fn passes(&self, id: PhotoId, title_matches: bool, query: &str) -> bool {
        let info = self.info(id);
        if (self.filter.starred && !info.starred)
            || (self.filter.faces && !info.has_faces)
            || (info.hidden && !self.view.show_hidden)
            || self.filter.since.is_some_and(|day| info.date.date() < day)
        {
            return false;
        }
        query.is_empty() || title_matches || info.haystack.contains(query)
    }

    fn rebuild(&mut self) {
        let query = self.filter.query.trim().to_lowercase();
        let unfiltered = self.filter == Filter::default();
        let mut candidates = self.albums_and_people();
        let mut people: Vec<String> = candidates
            .iter()
            .filter(|c| matches!(c.key, Key::Person(_)))
            .map(|c| c.title.clone())
            .chain(self.own.values().cloned())
            .collect();
        people.sort_by_key(|name| (name.to_lowercase(), name.clone()));
        people.dedup();
        self.people = people;
        candidates.extend(self.folder_collections());
        self.collections = candidates
            .into_iter()
            .filter_map(|mut c| {
                let title_matches = !query.is_empty() && c.title.to_lowercase().contains(&query);
                c.photos
                    .retain(|&id| self.passes(id, title_matches, &query));
                match self.view.photo_sort {
                    PhotoSort::Name => {}
                    PhotoSort::Date => c.photos.sort_by_key(|&id| self.info(id).date),
                    PhotoSort::Size => c.photos.sort_by_key(|&id| self.photo(id).size),
                }
                // An album is still there when nothing is in it.
                let empty_album = unfiltered && matches!(c.key, Key::Album(_));
                (!c.photos.is_empty() || empty_album).then_some(c)
            })
            .collect();
    }

    fn albums_and_people(&self) -> Vec<Collection> {
        let all = self.folders.iter().enumerate().flat_map(|(folder, f)| {
            (0..f.photos.len()).map(move |photo| PhotoId { folder, photo })
        });
        let definitions = self.album_definitions();
        let mut starred = Vec::new();
        let mut albums: HashMap<&str, Vec<PhotoId>> = HashMap::new();
        let mut people: HashMap<&str, Vec<PhotoId>> = HashMap::new();
        let mut unnamed = Vec::new();
        for token in definitions.keys() {
            albums.entry(token).or_default();
        }
        for id in all {
            let info = self.info(id);
            if info.starred {
                starred.push(id);
            }
            if info.faces.iter().any(|face| face.name.is_none()) {
                unnamed.push(id);
            }
            for token in &info.albums {
                albums.entry(token).or_default().push(id);
            }
            for name in &info.people {
                let photos = people.entry(name).or_default();
                if photos.last() != Some(&id) {
                    photos.push(id);
                }
            }
        }

        let collection = |key, kind, title, date, description, photos| Collection {
            key,
            kind,
            title,
            date,
            description,
            photos,
        };
        let mut out = vec![collection(
            Key::Starred,
            Kind::Album,
            t!("collection.starred").into_owned(),
            None,
            String::new(),
            starred,
        )];

        let untitled = t!("collection.untitled_album");
        let mut sorted: BTreeMap<(String, &str), Vec<PhotoId>> = BTreeMap::new();
        for (token, photos) in albums {
            // An album whose definition is missing is still worth showing.
            let name = definitions
                .get(token)
                .and_then(|album| album.name.as_deref())
                .unwrap_or(&untitled);
            sorted.insert((name.to_lowercase(), token), photos);
        }
        for ((_, token), photos) in sorted {
            let album = definitions.get(token);
            let name = album.and_then(|a| a.name.clone());
            let date = album
                .and_then(|a| a.date.as_deref())
                .and_then(|d| d.get(..10)?.parse::<NaiveDate>().ok());
            out.push(collection(
                Key::Album(token.to_owned()),
                Kind::Album,
                name.unwrap_or_else(|| untitled.to_string()),
                date,
                album
                    .and_then(|a| a.description.clone())
                    .unwrap_or_default(),
                photos,
            ));
        }

        // One entry per name: Picasa gave the same person a new id whenever
        // its database was rebuilt, so ids alone would split people up.
        let mut sorted: Vec<(&str, Vec<PhotoId>)> = people.into_iter().collect();
        sorted.sort_by_key(|(name, _)| (name.to_lowercase(), *name));
        for (name, photos) in sorted {
            let key = Key::Person(name.to_owned());
            out.push(collection(
                key,
                Kind::Person,
                name.to_owned(),
                None,
                String::new(),
                photos,
            ));
        }
        // Last, where Picasa had it.
        out.push(collection(
            Key::Unnamed,
            Kind::Person,
            t!("collection.unnamed").into_owned(),
            None,
            String::new(),
            unnamed,
        ));
        out
    }

    /// In the order the view asks for; by creation date, newest first, is
    /// how Picasa lists them unless told otherwise.
    fn folder_collections(&self) -> Vec<Collection> {
        let mut order: Vec<usize> = (0..self.folders.len()).collect();
        let dates: Vec<Option<NaiveDate>> = (0..self.folders.len())
            .map(|index| self.folder_date(index))
            .collect();
        // The tree lists a directory's folders under it, so by path.
        if self.view.folders == FolderView::Flat {
            match self.view.folder_sort {
                FolderSort::Created => order.sort_by(|&a, &b| dates[b].cmp(&dates[a])),
                FolderSort::Changed => {
                    let changed =
                        |i: usize| self.folders[i].photos.iter().map(|p| p.modified).max();
                    order.sort_by_key(|&i| std::cmp::Reverse(changed(i)));
                }
                FolderSort::Size => {
                    let bytes =
                        |i: usize| self.folders[i].photos.iter().map(|p| p.size).sum::<u64>();
                    order.sort_by_key(|&i| std::cmp::Reverse(bytes(i)));
                }
                FolderSort::Name => {
                    order.sort_by_key(|&i| self.folders[i].display_name().to_lowercase());
                }
            }
            if self.view.reverse {
                order.reverse();
            }
        }
        order
            .into_iter()
            .map(|index| {
                let folder = &self.folders[index];
                Collection {
                    key: Key::Folder(folder.path.clone()),
                    kind: Kind::Folder,
                    title: folder.display_name(),
                    date: dates[index],
                    description: folder
                        .meta
                        .as_ref()
                        .and_then(|m| m.description())
                        .unwrap_or_default()
                        .to_owned(),
                    photos: (0..folder.photos.len())
                        .map(|photo| PhotoId {
                            folder: index,
                            photo,
                        })
                        .collect(),
                }
            })
            .collect()
    }

    fn folder_date(&self, index: usize) -> Option<NaiveDate> {
        let recorded = self.folders[index]
            .meta
            .as_ref()
            .and_then(|m| m.doc.section("Picasa")?.get("date"))
            .and_then(|d| d.trim().parse::<f64>().ok())
            .and_then(ole_date);
        // Else its oldest photo: editing a photo makes it look newer than
        // the event, never older.
        recorded.or_else(|| {
            let oldest = self.infos[index].iter().map(|info| info.date).min()?;
            Some(oldest.date())
        })
    }

    /// `collapsed` is indexed like [`Kind::ALL`]; `closed` are the
    /// directories of the tree view whose contents are not shown.
    pub fn sidebar_rows(&self, collapsed: [bool; 3], closed: &HashSet<PathBuf>) -> Vec<SidebarRow> {
        let mut rows = Vec::new();
        for (group, kind) in Kind::ALL.into_iter().enumerate() {
            let members: Vec<usize> = (0..self.collections.len())
                .filter(|&i| self.collections[i].kind == kind)
                .collect();
            if members.is_empty() {
                continue;
            }
            // "Unnamed" is listed with the people without being one.
            let counted = members.iter();
            let counted = counted.filter(|&&i| self.collections[i].key != Key::Unnamed);
            rows.push(SidebarRow::Group(kind, counted.count()));
            if collapsed[group] {
                continue;
            }
            if kind == Kind::Folder && self.view.folders == FolderView::Tree {
                self.tree_rows(&members, closed, &mut rows);
                continue;
            }
            let by_year = kind == Kind::Folder && self.view.folder_sort == FolderSort::Created;
            let mut year = None;
            for collection in members {
                let this_year = self.collections[collection].date.map(|d| d.year());
                if by_year && this_year != year {
                    year = this_year;
                    if let Some(year) = year {
                        rows.push(SidebarRow::Year(year));
                    }
                }
                rows.push(SidebarRow::Item {
                    collection,
                    depth: 0,
                    open: None,
                });
            }
        }
        rows
    }

    /// The folders (which come sorted by path) under the directories that
    /// lead to them from the folder the user added.
    fn tree_rows(&self, members: &[usize], closed: &HashSet<PathBuf>, rows: &mut Vec<SidebarRow>) {
        let path_of = |collection: usize| match &self.collections[collection].key {
            Key::Folder(path) => path.as_path(),
            _ => Path::new(""),
        };
        // The directories on the way to the row being added.
        let mut trail: Vec<&Path> = Vec::new();
        for (at, &collection) in members.iter().enumerate() {
            let path = path_of(collection);
            let root = self
                .roots
                .iter()
                .filter(|root| path.starts_with(root))
                .max_by_key(|root| root.as_os_str().len())
                .map_or(path, PathBuf::as_path);
            let mut chain: Vec<&Path> = path
                .ancestors()
                .take_while(|a| a.starts_with(root))
                .collect();
            chain.reverse();
            let shared = trail.iter().zip(&chain).take_while(|(a, b)| a == b).count();
            trail.truncate(shared);
            for step in &chain[shared..] {
                let depth = trail.len();
                let shown = !trail.iter().any(|dir| closed.contains(*dir));
                trail.push(step);
                if !shown {
                    continue;
                }
                let open = !closed.contains(*step);
                if *step == path {
                    let parent = members
                        .get(at + 1)
                        .is_some_and(|&next| path_of(next).starts_with(path));
                    rows.push(SidebarRow::Item {
                        collection,
                        depth,
                        open: parent.then_some(open),
                    });
                } else {
                    rows.push(SidebarRow::Dir {
                        path: step.to_path_buf(),
                        depth,
                        open,
                    });
                }
            }
        }
    }

    pub fn lightbox_rows(&self, columns: usize) -> Vec<Row> {
        let columns = columns.max(1);
        let mut rows = Vec::new();
        for (collection, c) in self.collections.iter().enumerate() {
            rows.push(Row::Header(collection));
            let mut start = 0;
            while start < c.photos.len() {
                let end = (start + columns).min(c.photos.len());
                rows.push(Row::Thumbs {
                    collection,
                    start,
                    end,
                });
                start = end;
            }
        }
        rows
    }
}

fn stamp(photo: &Photo) -> Stamp {
    Stamp {
        modified: photo.modified,
        size: photo.size,
    }
}

fn meta_stamp(folder: &Folder) -> Option<Stamp> {
    let file = std::fs::metadata(folder.meta.as_ref()?.path.as_ref()?).ok()?;
    Some(Stamp {
        modified: file.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        size: file.len(),
    })
}

fn folder_infos(folder: &Folder, names: &HashMap<String, String>, found: &Found) -> Vec<PhotoInfo> {
    // Picasa ran on case-insensitive file systems: match names that way.
    let by_name: HashMap<String, _> = folder.meta.as_ref().map_or_default(|meta| {
        meta.images()
            .map(|image| (image.file_name().to_lowercase(), image))
            .collect()
    });
    folder
        .photos
        .iter()
        .map(|photo| {
            let lower_name = photo.file_name.to_lowercase();
            let embedded = photo.embedded.as_ref();
            let mut info = PhotoInfo {
                caption: embedded.and_then(|e| e.caption.clone()),
                tags: embedded.map_or_default(|e| e.tags.clone()),
                date: embedded
                    .and_then(|e| e.taken)
                    .unwrap_or_else(|| DateTime::<Local>::from(photo.modified).naive_local()),
                ..PhotoInfo::default()
            };
            if let Some(image) = by_name.get(&lower_name) {
                read_record(&mut info, *image, names);
            }
            add_found(&mut info, photo, found);
            let mut haystack = lower_name.clone();
            let texts = info.caption.iter().chain(&info.tags).chain(&info.people);
            for text in texts {
                haystack.push('\n');
                haystack.push_str(&text.to_lowercase());
            }
            info.lower_name = lower_name;
            info.haystack = haystack;
            info
        })
        .collect()
}

/// What the folder's ini says about one photo.
fn read_record(
    info: &mut PhotoInfo,
    image: picasa_format::ImageMeta<'_>,
    names: &HashMap<String, String>,
) {
    let faces = image.faces();
    if image.rotation() != 0 {
        info.edit_names.push((t!("edit.rotate").into_owned(), true));
    }
    for filter in image.filters() {
        // An edit we have no name for is shown as Picasa stored it.
        let name =
            i18n::lookup(&format!("edit.{}", filter.name)).unwrap_or_else(|| filter.name.clone());
        info.edit_names
            .push((name, mosaic_library::render::draws(&filter.name)));
    }
    if image.has_text() {
        info.edit_names
            .push((t!("edit.text").into_owned(), !image.text().is_empty()));
    }
    // A face whose contact has no name anywhere is left out, like the
    // ones Picasa detected but nobody named.
    for face in faces {
        let name = names
            .get(&face.contact_id)
            .filter(|_| face.contact_id != UNKNOWN_CONTACT);
        if let Some(name) = name
            && !info.people.contains(name)
        {
            info.people.push(name.clone());
        }
        info.faces.push(FaceInfo {
            name: name.cloned(),
            face,
            in_ini: true,
        });
    }
    info.starred = image.starred();
    info.hidden = image.hidden();
    info.albums = image
        .album_tokens()
        .into_iter()
        .map(str::to_owned)
        .collect();
    // Only files that cannot hold a caption have it here.
    if info.caption.is_none() {
        info.caption = image.caption().filter(|c| !c.is_empty()).map(str::to_owned);
    }
    info.edits = Edits::from_meta(&image);
    info.redo = image.redo();
}

/// Joins what looking at the photo found to what the ini says of it. A
/// found face the ini already has, named or not, is that face and is not
/// listed twice; one the user ignored is left out, and so is a face of
/// nobody in the ini that was ignored but could not be taken out of it.
fn add_found(info: &mut PhotoInfo, photo: &Photo, found: &Found) {
    info.ignored = found.ignored.get(&photo.path).cloned().unwrap_or_default();
    let ignored = |rect: Rect64| info.ignored.iter().any(|i| same_face(i.rect, rect));
    let in_ini: Vec<Rect64> = info.faces.iter().map(|f| f.face.rect).collect();
    info.faces
        .retain(|f| f.name.is_some() || !ignored(f.face.rect));
    if let Some(scanned) = found.cache.get(photo) {
        let mut rects: Vec<Rect64> = scanned
            .faces
            .iter()
            .map(|face| face.stored_rect(scanned.orientation))
            .filter(|&rect| !ignored(rect) && !in_ini.iter().any(|&known| same_face(known, rect)))
            .collect();
        // In a fixed order, whatever the detector was surest of.
        rects.sort_by_key(|rect| (rect.left, rect.top));
        info.faces.extend(rects.into_iter().map(|rect| FaceInfo {
            face: Face {
                rect,
                contact_id: UNKNOWN_CONTACT.to_owned(),
            },
            name: None,
            in_ini: false,
        }));
    }
    info.has_faces = !info.faces.is_empty();
}

/// Picasa stores dates as days since 30 December 1899 (the OLE convention).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the range is checked first, and the time of day is meant to be dropped"
)]
fn ole_date(days: f64) -> Option<NaiveDate> {
    if !(1.0..200_000.0).contains(&days) {
        return None;
    }
    NaiveDate::from_ymd_opt(1899, 12, 30)?.checked_add_days(Days::new(days as u64))
}

pub fn format_date(date: NaiveDate) -> String {
    let month = i18n::lookup(&format!("date.month.{}", date.month())).unwrap_or_default();
    t!(
        "date.long",
        day = date.day(),
        month = month,
        year = date.year()
    )
    .into_owned()
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the result is rounded for display"
)]
pub fn format_size(bytes: u64) -> String {
    match bytes {
        0..1024 => i18n::plural("count.bytes", bytes),
        1024..1_048_576 => t!("size.kb", n = format!("{:.0}", bytes as f64 / 1024.0)).into_owned(),
        _ => {
            let n = format!("{:.1}", bytes as f64 / 1_048_576.0);
            t!("size.mb", n = n.replace('.', &t!("number.decimal"))).into_owned()
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample_library(root: &Path) -> Library {
        let estiu = root.join("estiu");
        let altres = root.join("altres");
        std::fs::create_dir_all(&estiu).unwrap();
        std::fs::create_dir_all(&altres).unwrap();
        for (dir, name, shade) in [
            (&estiu, "IMG_0001.JPG", 40u8),
            (&estiu, "IMG_0002.JPG", 120),
            (&estiu, "platja.jpg", 200),
            (&altres, "gat.jpg", 90),
        ] {
            image::RgbImage::from_pixel(64, 48, image::Rgb([shade, 110, 160]))
                .save(dir.join(name))
                .unwrap();
        }
        std::fs::write(
            estiu.join(".picasa.ini"),
            "[Picasa]\r\nname=Estiu 2011\r\ndate=40725.000000\r\n\
             [Contacts2]\r\n8e62398ebda8c1a5=Maria;;\r\n\
             [.album:abc]\r\nname=Millors fotos\r\ntoken=abc\r\n\
             [img_0001.jpg]\r\nstar=yes\r\nalbums=abc\r\n\
             faces=rect64(3f845bcb59418507),8e62398ebda8c1a5\r\n\
             [platja.jpg]\r\ncaption=A la platja\r\nfilters=enhance=1;\r\n",
        )
        .unwrap();
        load(&[root.to_owned()], &[])
    }

    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mosaic-app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn titles(library: &Library) -> Vec<(&str, usize)> {
        library
            .collections
            .iter()
            .map(|c| (c.title.as_str(), c.photos.len()))
            .collect()
    }

    #[test]
    fn collections_filters_and_rows() {
        let dir = temp_dir("model");
        let mut library = sample_library(&dir);

        assert_eq!(
            titles(&library),
            [
                ("Starred Photos", 1),
                ("Millors fotos", 1),
                ("Maria", 1),
                ("altres", 1),
                ("Estiu 2011", 3)
            ]
        );
        let estiu = library.collections.last().unwrap();
        assert_eq!(estiu.date, NaiveDate::from_ymd_opt(2011, 7, 1));

        assert_eq!(
            library.lightbox_rows(2)[8..],
            [
                Row::Header(4),
                Row::Thumbs {
                    collection: 4,
                    start: 0,
                    end: 2
                },
                Row::Thumbs {
                    collection: 4,
                    start: 2,
                    end: 3
                }
            ]
        );
        let sidebar = library.sidebar_rows([false, true, false], &HashSet::new());
        assert_eq!(sidebar[0], SidebarRow::Group(Kind::Album, 2));
        assert_eq!(sidebar[3], SidebarRow::Group(Kind::Person, 1));
        assert_eq!(sidebar[4], SidebarRow::Group(Kind::Folder, 2));
        assert!(matches!(sidebar[5], SidebarRow::Year(_)));

        library.set_filter(Filter {
            query: "PLATJA".into(),
            ..Filter::default()
        });
        assert_eq!(titles(&library), [("Estiu 2011", 1)]);
        library.set_filter(Filter {
            query: "estiu".into(),
            ..Filter::default()
        });
        assert_eq!(titles(&library), [("Estiu 2011", 3)]);
        library.set_filter(Filter {
            starred: true,
            ..Filter::default()
        });
        assert_eq!(library.collections.last().unwrap().photos.len(), 1);
        library.set_filter(Filter::default());

        let gat = library.collections[3].photos[0];
        library
            .update_meta(gat, |meta, name| meta.set_starred(name, true))
            .unwrap();
        assert!(library.info(gat).starred);
        assert_eq!(titles(&library)[0], ("Starred Photos", 2));
        let ini = std::fs::read_to_string(dir.join("altres/.picasa.ini")).unwrap();
        assert_eq!(ini, "[gat.jpg]\r\nstar=yes\r\n");

        // Rotating a photo Picasa knows under another case updates that entry.
        let first = library.collections.last().unwrap().photos[0];
        library
            .update_meta(first, |meta, name| meta.set_rotation(name, 1))
            .unwrap();
        assert_eq!(library.info(first).edits.rotation, 1);
        let ini = std::fs::read_to_string(dir.join("estiu/.picasa.ini")).unwrap();
        assert!(ini.contains("[img_0001.jpg]\r\nstar=yes\r\nalbums=abc\r\n"));
        assert!(!ini.contains("[IMG_0001.JPG]"));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn people_are_merged_by_name_and_renamed_centrally() {
        let dir = temp_dir("people");
        for folder in ["one", "two", "three"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            image::RgbImage::new(8, 8)
                .save(dir.join(folder).join("p.jpg"))
                .unwrap();
        }
        // The same person under two ids, and one under a name since changed.
        let ini = |id: &str, name: &str| {
            format!(
                "[Contacts2]\r\n{id}={name};;\r\n[p.jpg]\r\nfaces=rect64(1),{id};rect64(2),ffffffffffffffff;rect64(3),dead\r\n"
            )
        };
        std::fs::write(dir.join("one/.picasa.ini"), ini("aa", "Anna")).unwrap();
        std::fs::write(dir.join("two/.picasa.ini"), ini("bb", "Anna")).unwrap();
        std::fs::write(dir.join("three/.picasa.ini"), ini("cc", "Old name")).unwrap();
        let picasa = dir.join("Picasa2");
        std::fs::create_dir_all(picasa.join("contacts")).unwrap();
        std::fs::write(
            picasa.join("contacts/contacts.xml"),
            r#"<contacts><contact id="cc" name="New name"/></contacts>"#,
        )
        .unwrap();

        let library = load(std::slice::from_ref(&dir), &[picasa]);
        let people: Vec<_> = library
            .collections
            .iter()
            .filter(|c| c.kind == Kind::Person)
            .map(|c| (c.title.as_str(), c.photos.len()))
            .collect();
        // After the people, the photos with a face of nobody: each has
        // one in the ini, and one of a contact without a name anywhere.
        assert_eq!(people, [("Anna", 2), ("New name", 1), ("Unnamed", 3)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Loads a real library and reports its size and how long it took. Needs
    /// `MOSAIC_SAMPLES_TREE` (a photo tree) and optionally `MOSAIC_PICASA_DIR`.
    #[test]
    fn real_library_loads() {
        let Some(tree) = std::env::var_os("MOSAIC_SAMPLES_TREE").map(PathBuf::from) else {
            return;
        };
        let start = std::time::Instant::now();
        let mut library = load(&[tree], &find_picasa_dirs());
        let loaded = start.elapsed();
        let start = std::time::Instant::now();
        let unread = library.unread();
        let paths: Vec<PathBuf> = unread.iter().map(|(path, _)| path.clone()).collect();
        let read = mosaic_library::scan::read_embedded(&paths);
        library.set_embedded(
            unread
                .into_iter()
                .zip(read)
                .filter_map(|((path, stamp), embedded)| Some((path, stamp, embedded?)))
                .collect(),
        );
        eprintln!("photos read in {:.2?}", start.elapsed());
        let index = std::env::temp_dir().join(format!("mosaic-index-{}", std::process::id()));
        let start = std::time::Instant::now();
        mosaic_library::index::save(&index, &library.folders).unwrap();
        let saved = start.elapsed();
        let start = std::time::Instant::now();
        let folders = mosaic_library::index::load(&index);
        let read = start.elapsed();
        let start = std::time::Instant::now();
        let again = Library::new(folders, BTreeMap::new());
        eprintln!(
            "index: saved in {saved:.2?}, read in {read:.2?}, library built in {:.2?}",
            start.elapsed()
        );
        assert_eq!(again.photo_count(), library.photo_count());
        std::fs::remove_file(index).unwrap();
        let count = |kind| {
            library
                .collections
                .iter()
                .filter(|c| c.kind == kind)
                .count()
        };
        eprintln!(
            "{} photos, {} folders, {} albums, {} people; loaded in {loaded:.2?}",
            library.photo_count(),
            count(Kind::Folder),
            count(Kind::Album),
            count(Kind::Person),
        );
        let start = std::time::Instant::now();
        library.set_filter(Filter {
            query: "a".into(),
            ..Filter::default()
        });
        eprintln!("filtered in {:.2?}", start.elapsed());
        let rows = library.lightbox_rows(6).len();
        let sidebar = library.sidebar_rows([false; 3], &HashSet::new()).len();
        eprintln!("{rows} thumbnail rows, {sidebar} list rows");
    }

    fn folder_titles(library: &Library) -> Vec<&str> {
        library
            .collections
            .iter()
            .filter(|c| c.kind == Kind::Folder)
            .map(|c| c.title.as_str())
            .collect()
    }

    fn file_names(library: &Library, collection: &Collection) -> Vec<String> {
        collection
            .photos
            .iter()
            .map(|&id| library.photo(id).file_name.clone())
            .collect()
    }

    #[test]
    fn sort_orders_and_the_tree() {
        let dir = temp_dir("sort");
        let mut library = sample_library(&dir);
        // More in one photo, and a folder two levels down with nothing between.
        image::RgbImage::from_fn(64, 48, |x, y| {
            let shade = |n: u32| u8::try_from(n).unwrap_or(255);
            image::Rgb([shade(x * 4), shade(y * 5), 9])
        })
        .save(dir.join("altres/gat.jpg"))
        .unwrap();
        for name in ["zebra.jpg", "abella.jpg"] {
            image::RgbImage::new(8, 8)
                .save_with_format(dir.join("estiu").join(name), image::ImageFormat::Jpeg)
                .unwrap();
        }
        std::fs::create_dir_all(dir.join("estiu/dies/primer")).unwrap();
        image::RgbImage::new(8, 8)
            .save(dir.join("estiu/dies/primer/p.jpg"))
            .unwrap();
        library.set_folders(scan_roots(std::slice::from_ref(&dir), &[], &[], Vec::new()));
        library.set_roots(vec![dir.clone()]);
        assert_eq!(library.photo_count(), 7);

        let view = |change: fn(&mut View)| {
            let mut view = View::default();
            change(&mut view);
            view
        };
        // Newest first: the two without a recorded date are from today.
        assert_eq!(folder_titles(&library), ["altres", "primer", "Estiu 2011"]);
        library.set_view(view(|v| v.folder_sort = FolderSort::Name));
        assert_eq!(folder_titles(&library), ["altres", "Estiu 2011", "primer"]);
        library.set_view(view(|v| {
            v.folder_sort = FolderSort::Name;
            v.reverse = true;
        }));
        assert_eq!(folder_titles(&library), ["primer", "Estiu 2011", "altres"]);
        library.set_view(view(|v| v.folder_sort = FolderSort::Size));
        assert_eq!(folder_titles(&library)[0], "Estiu 2011");

        library.set_view(view(|v| v.photo_sort = PhotoSort::Size));
        let estiu = library.collections.last().unwrap();
        let names = file_names(&library, estiu);
        assert!(names[..2].contains(&"abella.jpg".to_owned()), "{names:?}");
        assert!(names[2..].contains(&"platja.jpg".to_owned()), "{names:?}");

        library.set_view(view(|v| v.folders = FolderView::Tree));
        assert_eq!(folder_titles(&library), ["altres", "Estiu 2011", "primer"]);
        let rows = |library: &Library, closed: &[PathBuf]| {
            let closed = closed.iter().cloned().collect();
            let rows = library.sidebar_rows([true, true, false], &closed);
            let start = rows
                .iter()
                .position(|row| matches!(row, SidebarRow::Group(Kind::Folder, _)))
                .unwrap();
            rows[start + 1..].to_vec()
        };
        let first_folder = library.position(&Key::Folder(dir.join("altres"))).unwrap();
        let item = |collection: usize, depth: usize, open: Option<bool>| SidebarRow::Item {
            collection,
            depth,
            open,
        };
        let dir_row =
            |path: PathBuf, depth: usize, open: bool| SidebarRow::Dir { path, depth, open };
        assert_eq!(
            rows(&library, &[]),
            [
                dir_row(dir.clone(), 0, true),
                item(first_folder, 1, None),
                item(first_folder + 1, 1, Some(true)),
                dir_row(dir.join("estiu/dies"), 2, true),
                item(first_folder + 2, 3, None),
            ]
        );
        assert_eq!(
            rows(&library, &[dir.join("estiu")]),
            [
                dir_row(dir.clone(), 0, true),
                item(first_folder, 1, None),
                item(first_folder + 1, 1, Some(false)),
            ]
        );
        assert_eq!(
            rows(&library, std::slice::from_ref(&dir)),
            [dir_row(dir.clone(), 0, false)]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tags_people_dates_and_hidden_photos() {
        let dir = temp_dir("search");
        let mut library = sample_library(&dir);
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let read: Vec<_> = [
            ("estiu/IMG_0001.JPG", day(2011, 7, 1), vec!["Montgó"]),
            ("estiu/IMG_0002.JPG", day(2011, 7, 9), vec![]),
            ("estiu/platja.jpg", day(2012, 1, 5), vec!["mar", "sorra"]),
        ]
        .into_iter()
        .map(|(file, taken, tags)| {
            let id = library.id_of(&dir.join(file)).unwrap();
            let embedded = Metadata {
                taken: taken.and_hms_opt(12, 0, 0),
                caption: None,
                tags: tags.into_iter().map(str::to_owned).collect(),
            };
            (dir.join(file), stamp(library.photo(id)), embedded)
        })
        .collect();
        assert_eq!(library.unread().len(), 4);
        library.set_embedded(read);
        assert_eq!(library.unread().len(), 1);
        assert_eq!(library.date_span().unwrap().0, day(2011, 7, 1));

        let search = |library: &mut Library, query: &str| {
            library.set_filter(Filter {
                query: query.into(),
                ..Filter::default()
            });
            let folders = library
                .collections
                .iter()
                .filter(|c| c.kind == Kind::Folder);
            folders
                .flat_map(|c| file_names(library, c))
                .collect::<Vec<_>>()
        };
        assert_eq!(search(&mut library, "montgó"), ["IMG_0001.JPG"]);
        assert_eq!(search(&mut library, "sorra"), ["platja.jpg"]);
        assert_eq!(search(&mut library, "maria"), ["IMG_0001.JPG"]);
        assert_eq!(search(&mut library, "a la platja"), ["platja.jpg"]);

        library.set_filter(Filter {
            since: Some(day(2011, 7, 5)),
            ..Filter::default()
        });
        let estiu = library.position(&Key::Folder(dir.join("estiu"))).unwrap();
        assert_eq!(
            file_names(&library, &library.collections[estiu]),
            ["IMG_0002.JPG", "platja.jpg"]
        );
        library.set_filter(Filter::default());

        library.set_view(View {
            photo_sort: PhotoSort::Date,
            ..View::default()
        });
        let platja = library.id_of(&dir.join("estiu/platja.jpg")).unwrap();
        library
            .update_photos(&[platja], |meta, name, _| meta.set_hidden(name, true))
            .unwrap();
        assert!(library.info(platja).hidden);
        let estiu = library.position(&Key::Folder(dir.join("estiu"))).unwrap();
        assert_eq!(library.collections[estiu].photos.len(), 2);
        library.set_view(View {
            show_hidden: true,
            ..View::default()
        });
        assert_eq!(library.collections[estiu].photos.len(), 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folders_come_and_go_and_albums_may_be_empty() {
        let dir = temp_dir("apply");
        let mut library = sample_library(&dir);
        library.set_albums(vec![Album {
            token: "buit".into(),
            name: Some("Album buit".into()),
            date: Some("2020-02-03T10:00:00+01:00".into()),
            description: Some("Res encara".into()),
        }]);
        let albums: Vec<_> = library
            .collections
            .iter()
            .filter(|c| c.kind == Kind::Album)
            .map(|c| (c.title.as_str(), c.photos.len()))
            .collect();
        assert_eq!(
            albums,
            [
                ("Starred Photos", 1),
                ("Album buit", 0),
                ("Millors fotos", 1)
            ]
        );
        let empty = &library.collections[1];
        assert_eq!(empty.date, NaiveDate::from_ymd_opt(2020, 2, 3));
        assert_eq!(empty.description, "Res encara");
        assert_eq!(library.album_list().len(), 2);
        // Nothing in it matches a search.
        library.set_filter(Filter {
            starred: true,
            ..Filter::default()
        });
        assert!(library.position(&Key::Album("buit".into())).is_none());
        library.set_filter(Filter::default());

        // A photo appears in one folder, another folder goes, a third comes.
        image::RgbImage::new(8, 8)
            .save(dir.join("estiu/nova.jpg"))
            .unwrap();
        std::fs::remove_dir_all(dir.join("altres")).unwrap();
        std::fs::create_dir_all(dir.join("hivern/neu")).unwrap();
        image::RgbImage::new(8, 8)
            .save(dir.join("hivern/neu/n.jpg"))
            .unwrap();
        let known: Known = library
            .folders
            .iter()
            .map(|f| (f.path.clone(), f.clone()))
            .collect();
        let existing: Vec<PathBuf> = library.folders.iter().map(|f| f.path.clone()).collect();
        let changes = rescan(&[dir.join("estiu"), dir.clone()], &known, &existing, &[]);
        library.apply(changes);
        let paths: Vec<_> = library.folders.iter().map(|f| f.path.clone()).collect();
        assert_eq!(paths, [dir.join("estiu"), dir.join("hivern/neu")]);
        let nova = library.id_of(&dir.join("estiu/nova.jpg")).unwrap();
        assert_eq!(library.photo(nova).file_name, "nova.jpg");
        assert!(
            library
                .info(library.id_of(&dir.join("estiu/IMG_0001.JPG")).unwrap())
                .starred
        );
        assert_eq!(library.id_of(&dir.join("altres/gat.jpg")), None);
        assert_eq!(library.photo_count(), 5);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dates_and_sizes() {
        assert_eq!(ole_date(40725.0), NaiveDate::from_ymd_opt(2011, 7, 1));
        assert_eq!(ole_date(-3.0), None);
        assert_eq!(
            format_date(NaiveDate::from_ymd_opt(2011, 7, 1).unwrap()),
            "1 July 2011"
        );
        assert_eq!(format_size(900), "900 bytes");
        assert_eq!(format_size(2_621_440), "2.5 MB");
    }
}
