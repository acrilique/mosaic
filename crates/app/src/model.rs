use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Days, Local, NaiveDate};
use mosaic_library::{Edits, Folder, Photo};
use picasa_format::FolderMeta;
use picasa_format::folder::UNKNOWN_CONTACT;
use rust_i18n::t;

use crate::i18n;

/// A photo, addressed by position in [`Library::folders`].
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
    Folder(usize),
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
}

/// Per-photo facts pulled out of the folder's ini once, so filtering and
/// drawing never have to search it.
#[derive(Debug, Clone, Default)]
pub struct PhotoInfo {
    pub starred: bool,
    pub has_faces: bool,
    pub people: Vec<String>,
    pub albums: Vec<String>,
    pub caption: Option<String>,
    pub edits: Edits,
    /// Edits taken back with Undo, the last one first in line for Redo.
    pub redo: Vec<picasa_format::Filter>,
    /// What Picasa called each recorded edit, with whether we render it.
    pub edit_names: Vec<(String, bool)>,
    lower_name: String,
}

#[derive(Default)]
pub struct Library {
    pub folders: Vec<Folder>,
    /// Contact id to name: what the folders' ini files say, overridden by
    /// Picasa's central contact list where that knows the id.
    names: HashMap<String, String>,
    infos: Vec<Vec<PhotoInfo>>,
    filter: Filter,
    pub collections: Vec<Collection>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarRow {
    Group(Kind, usize),
    Year(i32),
    Item(usize),
}

/// Blocking: run off the UI thread.
pub fn load(roots: &[PathBuf], picasa_dirs: &[PathBuf]) -> Library {
    let mut seen = HashSet::new();
    let mut folders = Vec::new();
    for root in roots {
        for folder in mosaic_library::scan(root) {
            // Roots may overlap; show each folder once.
            if seen.insert(folder.path.clone()) {
                folders.push(folder);
            }
        }
    }
    let mut central = BTreeMap::new();
    for dir in picasa_dirs {
        if let Ok(xml) = std::fs::read_to_string(dir.join("contacts/contacts.xml")) {
            central.extend(picasa_format::contacts::parse(&xml));
        }
    }
    Library::new(folders, central)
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
        let mut names: HashMap<String, String> = HashMap::new();
        for meta in folders.iter().filter_map(|f| f.meta.as_ref()) {
            names.extend(meta.contacts());
        }
        // The central list is current; a folder's copy can predate a rename.
        names.extend(central);
        let infos = folders.iter().map(|f| folder_infos(f, &names)).collect();
        let mut library = Library {
            folders,
            names,
            infos,
            filter: Filter::default(),
            collections: Vec::new(),
        };
        library.rebuild();
        library
    }

    pub fn photo(&self, id: PhotoId) -> &Photo {
        &self.folders[id.folder].photos[id.photo]
    }

    pub fn info(&self, id: PhotoId) -> &PhotoInfo {
        &self.infos[id.folder][id.photo]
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

    pub fn position(&self, key: &Key) -> Option<usize> {
        self.collections.iter().position(|c| &c.key == key)
    }

    /// The ini is re-read from disk first, so nothing written by another
    /// program since the scan is lost, and a file that cannot be read is
    /// never replaced by an empty one.
    pub fn update_meta(
        &mut self,
        id: PhotoId,
        change: impl FnOnce(&mut FolderMeta, &str),
    ) -> io::Result<()> {
        let folder = &mut self.folders[id.folder];
        let mut meta = FolderMeta::load(&folder.path)?.unwrap_or_default();
        change(&mut meta, &folder.photos[id.photo].file_name);
        meta.save(&folder.path)?;
        folder.meta = Some(meta);
        self.names.extend(
            meta_names(folder)
                .into_iter()
                .filter(|(id, _)| !self.names.contains_key(id))
                .collect::<Vec<_>>(),
        );
        self.infos[id.folder] = folder_infos(folder, &self.names);
        self.rebuild();
        Ok(())
    }

    /// For after the photos of a folder or its ini were rewritten on disk
    /// (Save and Revert): reads both again.
    pub fn refresh_folder(&mut self, index: usize) -> io::Result<()> {
        let folder = &mut self.folders[index];
        let loaded = FolderMeta::load(&folder.path);
        for photo in &mut folder.photos {
            if let Ok(meta) = std::fs::metadata(&photo.path) {
                photo.modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                photo.size = meta.len();
            }
            photo.original = mosaic_library::save::original_of(&folder.path, &photo.file_name);
        }
        if let Ok(meta) = &loaded {
            folder.meta.clone_from(meta);
        }
        self.infos[index] = folder_infos(folder, &self.names);
        self.rebuild();
        loaded.map(|_| ())
    }

    fn passes(&self, id: PhotoId, title_matches: bool, query: &str) -> bool {
        let info = self.info(id);
        if (self.filter.starred && !info.starred) || (self.filter.faces && !info.has_faces) {
            return false;
        }
        query.is_empty()
            || title_matches
            || info.lower_name.contains(query)
            || info
                .caption
                .as_ref()
                .is_some_and(|c| c.to_lowercase().contains(query))
    }

    fn rebuild(&mut self) {
        let query = self.filter.query.trim().to_lowercase();
        let mut candidates = self.albums_and_people();
        candidates.extend(self.folder_collections());
        self.collections = candidates
            .into_iter()
            .filter_map(|mut c| {
                let title_matches = !query.is_empty() && c.title.to_lowercase().contains(&query);
                c.photos
                    .retain(|&id| self.passes(id, title_matches, &query));
                (!c.photos.is_empty()).then_some(c)
            })
            .collect();
    }

    fn albums_and_people(&self) -> Vec<Collection> {
        let all = self.folders.iter().enumerate().flat_map(|(folder, f)| {
            (0..f.photos.len()).map(move |photo| PhotoId { folder, photo })
        });
        let mut starred = Vec::new();
        let mut albums: HashMap<&str, Vec<PhotoId>> = HashMap::new();
        let mut people: HashMap<&str, Vec<PhotoId>> = HashMap::new();
        for id in all {
            let info = self.info(id);
            if info.starred {
                starred.push(id);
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

        let mut album_meta: HashMap<String, (String, Option<NaiveDate>)> = HashMap::new();
        for meta in self.folders.iter().filter_map(|f| f.meta.as_ref()) {
            for album in meta.albums() {
                let date = album
                    .date
                    .as_deref()
                    .and_then(|d| d.get(..10)?.parse::<NaiveDate>().ok());
                if let Some(name) = album.name {
                    album_meta.entry(album.token).or_insert((name, date));
                }
            }
        }

        let collection = |key, kind, title, date, photos| Collection {
            key,
            kind,
            title,
            date,
            description: String::new(),
            photos,
        };
        let mut out = vec![collection(
            Key::Starred,
            Kind::Album,
            t!("collection.starred").into_owned(),
            None,
            starred,
        )];

        let untitled = t!("collection.untitled_album");
        let mut sorted: BTreeMap<(String, &str), Vec<PhotoId>> = BTreeMap::new();
        for (token, photos) in albums {
            // An album whose definition is missing is still worth showing.
            let name = album_meta
                .get(token)
                .map_or(&*untitled, |(n, _)| n.as_str());
            sorted.insert((name.to_lowercase(), token), photos);
        }
        for ((_, token), photos) in sorted {
            let (name, date) = album_meta
                .get(token)
                .cloned()
                .unwrap_or_else(|| (untitled.to_string(), None));
            let key = Key::Album(token.to_owned());
            out.push(collection(key, Kind::Album, name, date, photos));
        }

        // One entry per name: Picasa gave the same person a new id whenever
        // its database was rebuilt, so ids alone would split people up.
        let mut sorted: Vec<(&str, Vec<PhotoId>)> = people.into_iter().collect();
        sorted.sort_by_key(|(name, _)| (name.to_lowercase(), *name));
        for (name, photos) in sorted {
            let key = Key::Person(name.to_owned());
            out.push(collection(key, Kind::Person, name.to_owned(), None, photos));
        }
        out
    }

    /// Newest first, as Picasa lists them.
    fn folder_collections(&self) -> Vec<Collection> {
        let mut order: Vec<(usize, Option<NaiveDate>)> = self
            .folders
            .iter()
            .enumerate()
            .map(|(i, f)| (i, folder_date(f)))
            .collect();
        order.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| self.folders[a.0].path.cmp(&self.folders[b.0].path))
        });
        order
            .into_iter()
            .map(|(index, date)| {
                let folder = &self.folders[index];
                Collection {
                    key: Key::Folder(index),
                    kind: Kind::Folder,
                    title: folder.display_name(),
                    date,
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

    /// `collapsed` is indexed like [`Kind::ALL`].
    pub fn sidebar_rows(&self, collapsed: [bool; 3]) -> Vec<SidebarRow> {
        let mut rows = Vec::new();
        for (group, kind) in Kind::ALL.into_iter().enumerate() {
            let members: Vec<usize> = (0..self.collections.len())
                .filter(|&i| self.collections[i].kind == kind)
                .collect();
            if members.is_empty() {
                continue;
            }
            rows.push(SidebarRow::Group(kind, members.len()));
            if collapsed[group] {
                continue;
            }
            let mut year = None;
            for index in members {
                let this_year = self.collections[index].date.map(|d| d.year());
                if kind == Kind::Folder && this_year != year {
                    year = this_year;
                    if let Some(year) = year {
                        rows.push(SidebarRow::Year(year));
                    }
                }
                rows.push(SidebarRow::Item(index));
            }
        }
        rows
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

fn meta_names(folder: &Folder) -> BTreeMap<String, String> {
    folder.meta.as_ref().map_or_default(FolderMeta::contacts)
}

fn folder_infos(folder: &Folder, names: &HashMap<String, String>) -> Vec<PhotoInfo> {
    let Some(meta) = &folder.meta else {
        return folder
            .photos
            .iter()
            .map(|p| PhotoInfo {
                lower_name: p.file_name.to_lowercase(),
                ..PhotoInfo::default()
            })
            .collect();
    };
    // Picasa ran on case-insensitive file systems: match names that way.
    let by_name: HashMap<String, _> = meta
        .images()
        .map(|image| (image.file_name().to_lowercase(), image))
        .collect();
    folder
        .photos
        .iter()
        .map(|photo| {
            let lower_name = photo.file_name.to_lowercase();
            let Some(image) = by_name.get(&lower_name) else {
                return PhotoInfo {
                    lower_name,
                    ..PhotoInfo::default()
                };
            };
            let faces = image.faces();
            let mut edit_names = Vec::new();
            if image.rotation() != 0 {
                edit_names.push((t!("edit.rotate").into_owned(), true));
            }
            for filter in image.filters() {
                // An edit we have no name for is shown as Picasa stored it.
                let name = i18n::lookup(&format!("edit.{}", filter.name))
                    .unwrap_or_else(|| filter.name.clone());
                edit_names.push((name, mosaic_library::render::draws(&filter.name)));
            }
            if image.has_text() {
                edit_names.push((t!("edit.text").into_owned(), !image.text().is_empty()));
            }
            // A face whose contact has no name anywhere is left out, like the
            // ones Picasa detected but nobody named.
            let mut people: Vec<String> = Vec::new();
            for face in &faces {
                if face.contact_id != UNKNOWN_CONTACT
                    && let Some(name) = names.get(&face.contact_id)
                    && !people.contains(name)
                {
                    people.push(name.clone());
                }
            }
            PhotoInfo {
                starred: image.starred(),
                has_faces: !faces.is_empty(),
                people,
                albums: image
                    .album_tokens()
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                caption: image.caption().filter(|c| !c.is_empty()).map(str::to_owned),
                edits: Edits::from_meta(image),
                redo: image.redo(),
                edit_names,
                lower_name,
            }
        })
        .collect()
}

fn folder_date(folder: &Folder) -> Option<NaiveDate> {
    let recorded = folder
        .meta
        .as_ref()
        .and_then(|m| m.doc.section("Picasa")?.get("date"))
        .and_then(|d| d.trim().parse::<f64>().ok())
        .and_then(ole_date);
    recorded
        .or_else(|| {
            let first = folder.photos.first()?;
            let taken = mosaic_library::metadata::read(&first.path).ok()?.taken?;
            Some(taken.date())
        })
        // Else the oldest file: editing a photo makes it look newer than
        // the event, never older.
        .or_else(|| {
            let oldest = folder.photos.iter().map(|p| p.modified).min()?;
            Some(DateTime::<Local>::from(oldest).date_naive())
        })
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

/// Where the app remembers which folders it shows, one path per line.
pub fn load_roots(file: &Path) -> Vec<PathBuf> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines()
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect()
}

pub fn save_roots(file: &Path, roots: &[PathBuf]) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = String::new();
    for root in roots {
        text.push_str(&root.to_string_lossy());
        text.push('\n');
    }
    std::fs::write(file, text)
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
        let sidebar = library.sidebar_rows([false, true, false]);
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
        assert_eq!(people, [("Anna", 2), ("New name", 1)]);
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
        let sidebar = library.sidebar_rows([false; 3]).len();
        eprintln!("{rows} thumbnail rows, {sidebar} list rows");
    }

    #[test]
    fn roots_file_round_trips() {
        let dir = temp_dir("roots");
        let file = dir.join("nested/folders.txt");
        assert_eq!(load_roots(&file), Vec::<PathBuf>::new());
        let roots = vec![PathBuf::from("/photos/a b"), PathBuf::from("/more")];
        save_roots(&file, &roots).unwrap();
        assert_eq!(load_roots(&file), roots);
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
