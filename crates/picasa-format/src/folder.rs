use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::filters::{self, Filter};
use crate::ini::{IniDocument, Section};
use crate::rect::Rect64;
use crate::text::{self, TextBlock};

/// File names Picasa has used, newest first.
pub const INI_NAMES: [&str; 2] = [".picasa.ini", "Picasa.ini"];

/// Folder where Picasa keeps untouched originals after saving an edit.
pub const ORIGINALS_DIRS: [&str; 2] = [".picasaoriginals", "Originals"];

/// Contact id Picasa gives a detected face nobody has named.
pub const UNKNOWN_CONTACT: &str = "ffffffffffffffff";

const ALBUM_PREFIX: &str = ".album:";
const CONTACTS: &str = "Contacts2";

fn face_entry(rect: &str, contact_id: &str) -> String {
    format!("{rect},{contact_id}")
}

fn parse_face(entry: &str) -> Option<Face> {
    let (rect, contact_id) = entry.rsplit_once(',')?;
    Some(Face {
        rect: Rect64::parse(rect)?,
        contact_id: contact_id.to_owned(),
    })
}

/// A name as it can stand in a `[Contacts2]` line, whose fields end at a
/// semicolon and which is one line.
#[must_use]
pub fn contact_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if matches!(c, ';' | '\r' | '\n') {
                ' '
            } else {
                c
            }
        })
        .collect();
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_image_section(name: &str) -> bool {
    !(name.starts_with(ALBUM_PREFIX)
        || matches!(name, "Picasa" | "Contacts" | "Contacts2" | "encoding"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    /// Stable id, referenced from each image's `albums=` list.
    pub token: String,
    pub name: Option<String>,
    /// As written by Picasa, e.g. `2011-08-02T18:21:07+02:00`.
    pub date: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub rect: Rect64,
    /// Key into [`FolderMeta::contacts`], or [`UNKNOWN_CONTACT`].
    pub contact_id: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FolderMeta {
    /// The underlying document. Everything, including keys this crate does
    /// not understand, is reachable (and preserved) through it.
    pub doc: IniDocument,
    pub path: Option<PathBuf>,
}

/// The crop a filter list asks for: its last one that is switched on.
fn in_force(list: &[Filter]) -> Option<Rect64> {
    list.iter()
        .rev()
        .filter(|f| f.enabled())
        .find_map(Filter::crop)
}

impl FolderMeta {
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        FolderMeta {
            doc: IniDocument::parse(bytes),
            path: None,
        }
    }

    pub fn load(dir: &Path) -> io::Result<Option<Self>> {
        for name in INI_NAMES {
            let path = dir.join(name);
            match std::fs::read(&path) {
                Ok(bytes) => {
                    return Ok(Some(FolderMeta {
                        doc: IniDocument::parse(&bytes),
                        path: Some(path),
                    }));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    /// Goes through a temporary file so a crash cannot leave a half-written ini.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let name = self
            .path
            .as_deref()
            .and_then(Path::file_name)
            .unwrap_or(INI_NAMES[0].as_ref());
        let tmp = dir.join(".picasa.ini.tmp");
        std::fs::write(&tmp, self.doc.to_bytes())?;
        std::fs::rename(&tmp, dir.join(name))
    }

    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.doc.section("Picasa")?.get("name")
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.doc.section("Picasa")?.get("description")
    }

    pub fn images(&self) -> impl Iterator<Item = ImageMeta<'_>> {
        self.doc
            .sections()
            .filter(|s| is_image_section(s.name()))
            .map(|section| ImageMeta { section })
    }

    /// Picasa ran on case-insensitive file systems, so a differently-cased
    /// match is accepted when there is no exact one.
    #[must_use]
    pub fn image(&self, file_name: &str) -> Option<ImageMeta<'_>> {
        if !is_image_section(file_name) {
            return None;
        }
        let section = self.doc.section(file_name).or_else(|| {
            let wanted = file_name.to_lowercase();
            self.doc
                .sections()
                .find(|s| is_image_section(s.name()) && s.name().to_lowercase() == wanted)
        })?;
        Some(ImageMeta { section })
    }

    #[must_use]
    pub fn albums(&self) -> Vec<Album> {
        self.doc
            .sections()
            .filter_map(|s| {
                let token = s.name().strip_prefix(ALBUM_PREFIX)?;
                Some(Album {
                    token: token.to_owned(),
                    name: s.get("name").map(str::to_owned),
                    date: s.get("date").map(str::to_owned),
                    description: s.get("description").map(str::to_owned),
                })
            })
            .collect()
    }

    /// These are the names at the time Picasa last wrote the file; a later
    /// rename only reaches `contacts.xml` (see [`crate::contacts`]), which
    /// should win when both know an id.
    #[must_use]
    pub fn contacts(&self) -> BTreeMap<String, String> {
        // Only `[Contacts2]` holds names (`id=Name;;`). The older
        // `[Contacts]` section maps ids to an online account and has none.
        let Some(section) = self.doc.section(CONTACTS) else {
            return BTreeMap::new();
        };
        section
            .iter()
            .filter_map(|(id, value)| {
                let name = value.split(';').next().unwrap_or("").trim();
                (!name.is_empty()).then(|| (id.to_owned(), name.to_owned()))
            })
            .collect()
    }

    /// Writes the album's definition, which Picasa repeats in every folder
    /// holding one of its photos.
    pub fn set_album(&mut self, album: &Album) {
        let section = self
            .doc
            .section_or_insert(&format!("{ALBUM_PREFIX}{}", album.token));
        section.set("token", &album.token);
        for (key, value) in [
            ("name", &album.name),
            ("date", &album.date),
            ("description", &album.description),
        ] {
            match value.as_deref().filter(|v| !v.is_empty()) {
                Some(value) => section.set(key, value),
                None => drop(section.remove(key)),
            }
        }
    }

    /// Takes the album's definition out, and every photo out of the album.
    pub fn remove_album(&mut self, token: &str) {
        self.doc.remove_section(&format!("{ALBUM_PREFIX}{token}"));
        let members: Vec<String> = self
            .images()
            .filter(|image| image.album_tokens().contains(&token))
            .map(|image| image.file_name().to_owned())
            .collect();
        for name in members {
            self.set_in_album(&name, token, false);
        }
    }

    /// The definition goes once the album's last photo here has left it.
    pub fn set_in_album(&mut self, file_name: &str, token: &str, member: bool) {
        let mut tokens: Vec<String> = self.image(file_name).map_or_default(|image| {
            image
                .album_tokens()
                .into_iter()
                .map(str::to_owned)
                .collect()
        });
        tokens.retain(|t| t != token);
        if member {
            tokens.push(token.to_owned());
        }
        let value = tokens.join(",");
        self.set_key(file_name, "albums", (!tokens.is_empty()).then_some(&*value));
        if !member && !self.images().any(|i| i.album_tokens().contains(&token)) {
            self.doc.remove_section(&format!("{ALBUM_PREFIX}{token}"));
        }
    }

    pub fn set_hidden(&mut self, file_name: &str, hidden: bool) {
        self.set_key(file_name, "hidden", hidden.then_some("yes"));
    }

    /// For files that cannot carry a caption inside them.
    pub fn set_caption(&mut self, file_name: &str, caption: Option<&str>) {
        self.set_key(file_name, "caption", caption.filter(|c| !c.is_empty()));
    }

    /// Everything recorded about a photo, taken out of this folder so it can
    /// follow the photo elsewhere.
    pub fn take_image(&mut self, file_name: &str) -> Option<Section> {
        let name = self.image(file_name)?.file_name().to_owned();
        self.doc.take_section(&name)
    }

    /// Along with the record come the definitions it refers to: its albums
    /// and the names of the people in it, as `from` has them.
    pub fn put_image(&mut self, file_name: &str, record: Section, from: &FolderMeta) {
        if let Some(stale) = self.image(file_name).map(|i| i.file_name().to_owned()) {
            self.doc.remove_section(&stale);
        }
        let image = ImageMeta { section: &record };
        for token in image.album_tokens() {
            let name = format!("{ALBUM_PREFIX}{token}");
            if self.doc.section(&name).is_none()
                && let Some(album) = from.doc.section(&name)
            {
                self.doc.put_section(album.clone());
            }
        }
        for face in image.faces() {
            for contacts in ["Contacts", "Contacts2"] {
                if let Some(value) = from
                    .doc
                    .section(contacts)
                    .and_then(|s| s.get(&face.contact_id))
                    && self
                        .doc
                        .section(contacts)
                        .is_none_or(|s| s.get(&face.contact_id).is_none())
                {
                    self.doc
                        .section_or_insert(contacts)
                        .set(&face.contact_id, value);
                }
            }
        }
        self.doc.put_section(record.renamed(file_name));
    }

    /// Adds a face to the end of the photo's list.
    pub fn add_face(&mut self, file_name: &str, face: &Face) {
        let mut entries = self.face_entries(file_name);
        // A list may end in a separator, which the new entry then follows.
        if entries.last().is_some_and(String::is_empty) {
            entries.pop();
        }
        entries.push(face_entry(&face.rect.to_string(), &face.contact_id));
        self.set_face_entries(file_name, &entries);
    }

    /// Puts `new` in the place of the entry that reads as `old`. A rectangle
    /// that stays the same keeps the text Picasa wrote for it.
    pub fn replace_face(&mut self, file_name: &str, old: &Face, new: &Face) -> bool {
        let mut entries = self.face_entries(file_name);
        let Some(at) = entries
            .iter()
            .position(|e| parse_face(e).as_ref() == Some(old))
        else {
            return false;
        };
        let written = entries[at].rsplit_once(',').map_or("", |(rect, _)| rect);
        entries[at] = if new.rect == old.rect {
            face_entry(written, &new.contact_id)
        } else {
            face_entry(&new.rect.to_string(), &new.contact_id)
        };
        self.set_face_entries(file_name, &entries);
        true
    }

    pub fn remove_face(&mut self, file_name: &str, face: &Face) -> bool {
        let mut entries = self.face_entries(file_name);
        let Some(at) = entries
            .iter()
            .position(|e| parse_face(e).as_ref() == Some(face))
        else {
            return false;
        };
        entries.remove(at);
        self.set_face_entries(file_name, &entries);
        true
    }

    /// Takes the name off a face, which stays in the list as Picasa has a
    /// face nobody named, under [`UNKNOWN_CONTACT`]: the rectangle may be
    /// one Picasa found, which nothing here could find again.
    pub fn unname_face(&mut self, file_name: &str, face: &Face) -> bool {
        if face.contact_id == UNKNOWN_CONTACT {
            return false;
        }
        let unnamed = Face {
            rect: face.rect,
            contact_id: UNKNOWN_CONTACT.to_owned(),
        };
        self.replace_face(file_name, face, &unnamed)
    }

    /// The entries of `faces=` as written, including any this crate cannot
    /// read, so that changing one leaves the others as they are.
    fn face_entries(&self, file_name: &str) -> Vec<String> {
        self.image(file_name)
            .and_then(|image| image.section.get("faces"))
            .map_or_default(|value| value.split(';').map(str::to_owned).collect())
    }

    fn set_face_entries(&mut self, file_name: &str, entries: &[String]) {
        let value = entries.join(";");
        let any = entries.iter().any(|entry| !entry.is_empty());
        self.set_key(file_name, "faces", any.then_some(&*value));
    }

    /// Whether a face of a photo here belongs to this contact.
    #[must_use]
    pub fn uses_contact(&self, id: &str) -> bool {
        self.images()
            .any(|image| image.faces().iter().any(|face| face.contact_id == id))
    }

    /// Whether this folder says anything of the contact: a face, or a name.
    #[must_use]
    pub fn mentions_contact(&self, id: &str) -> bool {
        self.uses_contact(id)
            || self
                .doc
                .section(CONTACTS)
                .is_some_and(|section| section.get(id).is_some())
    }

    /// Writes the contact's name as Picasa does, `id=Name;;`, keeping what
    /// a line already there has after the name.
    pub fn set_contact(&mut self, id: &str, name: &str) {
        let name = contact_name(name);
        let section = self.doc.section_or_insert(CONTACTS);
        let rest = section
            .get(id)
            .and_then(|value| value.split_once(';'))
            .map_or(";", |(_, rest)| rest);
        section.set(id, &format!("{name};{rest}"));
    }

    /// Takes the contact's name out, unless a face here still needs it.
    pub fn forget_contact(&mut self, id: &str) -> bool {
        if self.uses_contact(id) {
            return false;
        }
        let Some(section) = self.doc.section_mut(CONTACTS) else {
            return false;
        };
        let removed = section.remove(id);
        if section.is_empty() {
            self.doc.remove_section(CONTACTS);
        }
        removed
    }

    /// Gives a person, known here under any of `ids`, another name.
    pub fn rename_contacts(&mut self, ids: &[String], name: &str) -> bool {
        let mut changed = false;
        for id in ids {
            if self.mentions_contact(id) {
                self.set_contact(id, name);
                changed = true;
            }
        }
        changed
    }

    /// Makes every face of the contacts `from` one of `into`, whose name is
    /// written here if a face came to it.
    pub fn merge_contacts(&mut self, from: &[String], into: &str, name: &str) -> bool {
        let mut changed = false;
        for (file_name, face) in self.faces_of(from) {
            let merged = Face {
                rect: face.rect,
                contact_id: into.to_owned(),
            };
            changed |= self.replace_face(&file_name, &face, &merged);
        }
        for id in from.iter().filter(|id| *id != into) {
            changed |= self.forget_contact(id);
        }
        if self.uses_contact(into) {
            self.set_contact(into, name);
        }
        changed
    }

    /// Takes a person out of this folder: the faces lose their name but
    /// stay, and the name loses its line.
    pub fn remove_contacts(&mut self, ids: &[String]) -> bool {
        let mut changed = false;
        for (file_name, face) in self.faces_of(ids) {
            changed |= self.unname_face(&file_name, &face);
        }
        for id in ids {
            changed |= self.forget_contact(id);
        }
        changed
    }

    fn faces_of(&self, ids: &[String]) -> Vec<(String, Face)> {
        self.images()
            .flat_map(|image| {
                let faces = image.faces().into_iter();
                faces.map(move |face| (image.file_name().to_owned(), face))
            })
            .filter(|(_, face)| ids.contains(&face.contact_id))
            .collect()
    }

    pub fn set_starred(&mut self, file_name: &str, starred: bool) {
        self.set_key(file_name, "star", starred.then_some("yes"));
    }

    pub fn set_rotation(&mut self, file_name: &str, quarter_turns: u8) {
        let value = format!("rotate({})", quarter_turns % 4);
        self.set_key(
            file_name,
            "rotate",
            (!quarter_turns.is_multiple_of(4)).then_some(value.as_str()),
        );
    }

    /// Also keeps the `crop=` key in step: Picasa writes the crop in force
    /// (the last one in the list) there as well.
    pub fn set_filters(&mut self, file_name: &str, list: &[Filter]) {
        let had_crop = self
            .image(file_name)
            .is_some_and(|image| in_force(&image.filters()).is_some());
        let value = filters::format(list);
        self.set_key(file_name, "filters", (!list.is_empty()).then_some(&*value));
        let crop = in_force(list);
        // The key is only taken away along with a crop that was in the
        // list: some files have their crop nowhere but in the key, and the
        // old pixel `crop` filter has its own form of it.
        if crop.is_some() || (had_crop && !list.iter().any(|f| f.name == "crop")) {
            let value = crop.map(|rect| rect.to_string());
            self.set_key(file_name, "crop", value.as_deref());
        }
    }

    /// The edits taken back with Undo, which Redo applies again.
    pub fn set_redo(&mut self, file_name: &str, list: &[Filter]) {
        let value = filters::format(list);
        self.set_key(file_name, "redo", (!list.is_empty()).then_some(&*value));
    }

    pub fn set_text(&mut self, file_name: &str, blocks: &[TextBlock]) {
        if blocks.is_empty() {
            self.set_key(file_name, "text", None);
            self.set_key(file_name, "textactive", None);
        } else {
            self.set_key(file_name, "text", Some(&text::format(blocks)));
            self.set_key(file_name, "textactive", Some("1"));
        }
    }

    /// An image left with no keys loses its section, as in files Picasa writes.
    pub fn set_key(&mut self, file_name: &str, key: &str, value: Option<&str>) {
        // Reuse the section Picasa already has, even if its case differs.
        let name = match self.image(file_name) {
            Some(image) => image.file_name().to_owned(),
            None => file_name.to_owned(),
        };
        match value {
            Some(value) => self.doc.section_or_insert(&name).set(key, value),
            None => {
                if let Some(section) = self.doc.section_mut(&name) {
                    section.remove(key);
                    if section.is_empty() {
                        self.doc.remove_section(&name);
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ImageMeta<'a> {
    section: &'a Section,
}

impl<'a> ImageMeta<'a> {
    #[must_use]
    pub fn file_name(&self) -> &'a str {
        self.section.name()
    }

    #[must_use]
    pub fn section(&self) -> &'a Section {
        self.section
    }

    #[must_use]
    pub fn starred(&self) -> bool {
        self.section.get("star") == Some("yes")
    }

    #[must_use]
    pub fn hidden(&self) -> bool {
        self.section.get("hidden") == Some("yes")
    }

    /// Only set for files that cannot carry an embedded caption; JPEG
    /// captions live in the file's own IPTC metadata.
    #[must_use]
    pub fn caption(&self) -> Option<&'a str> {
        self.section.get("caption")
    }

    /// Clockwise quarter turns (0 to 3), from `rotate=rotate(N)`. Picasa
    /// also writes negative counts: `rotate(-1)` is one turn anticlockwise.
    #[must_use]
    pub fn rotation(&self) -> u8 {
        let turns = self
            .section
            .get("rotate")
            .and_then(|v| {
                v.strip_prefix("rotate(")?
                    .strip_suffix(')')?
                    .parse::<i32>()
                    .ok()
            })
            .unwrap_or(0);
        u8::try_from(turns.rem_euclid(4)).unwrap_or(0)
    }

    /// Whether Picasa drew text on the picture (its Text tool).
    #[must_use]
    pub fn has_text(&self) -> bool {
        self.section.get("textactive") == Some("1") && self.section.get("text").is_some()
    }

    #[must_use]
    pub fn crop(&self) -> Option<Rect64> {
        Rect64::parse(self.section.get("crop")?)
    }

    pub fn filters(&self) -> Vec<Filter> {
        self.section.get("filters").map_or_default(filters::parse)
    }

    pub fn redo(&self) -> Vec<Filter> {
        self.section.get("redo").map_or_default(filters::parse)
    }

    /// The captions drawn on the picture; empty when they are switched off
    /// or stored in a form this crate does not read.
    #[must_use]
    pub fn text(&self) -> Vec<TextBlock> {
        if self.section.get("textactive") != Some("1") {
            return Vec::new();
        }
        self.section
            .get("text")
            .and_then(text::parse)
            .unwrap_or_default()
    }

    /// Face regions, from `faces=rect64(..),contactid;rect64(..),contactid`.
    #[must_use]
    pub fn faces(&self) -> Vec<Face> {
        let Some(value) = self.section.get("faces") else {
            return Vec::new();
        };
        value.split(';').filter_map(parse_face).collect()
    }

    #[must_use]
    pub fn album_tokens(&self) -> Vec<&'a str> {
        self.section
            .get("albums")
            .map_or_default(|v| v.split(',').filter(|t| !t.is_empty()).collect())
    }
}
