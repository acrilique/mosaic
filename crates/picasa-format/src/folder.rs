//! Typed view of one folder's `.picasa.ini`.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::filters::{self, Filter};
use crate::ini::{IniDocument, Section};
use crate::rect::Rect64;

/// File names Picasa has used, newest first.
pub const INI_NAMES: [&str; 2] = [".picasa.ini", "Picasa.ini"];

/// Folder where Picasa keeps untouched originals after saving an edit.
pub const ORIGINALS_DIRS: [&str; 2] = [".picasaoriginals", "Originals"];

/// Contact id Picasa gives a detected face nobody has named.
pub const UNKNOWN_CONTACT: &str = "ffffffffffffffff";

const ALBUM_PREFIX: &str = ".album:";

/// Sections that describe the folder itself, not an image in it.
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub rect: Rect64,
    /// Key into [`FolderMeta::contacts`], or [`UNKNOWN_CONTACT`].
    pub contact_id: String,
}

/// The metadata Picasa stored for one photo folder.
#[derive(Debug, Clone, Default)]
pub struct FolderMeta {
    /// The underlying document. Everything, including keys this crate does
    /// not understand, is reachable (and preserved) through it.
    pub doc: IniDocument,
    /// Where it was loaded from, if it was.
    pub path: Option<PathBuf>,
}

impl FolderMeta {
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        FolderMeta {
            doc: IniDocument::parse(bytes),
            path: None,
        }
    }

    /// Loads the folder's ini file. `Ok(None)` if the folder has none.
    ///
    /// # Errors
    ///
    /// If an ini file exists but cannot be read.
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

    /// Writes to `dir`, reusing the file name it was loaded from if any.
    /// Goes through a temporary file so a crash cannot leave a half-written ini.
    ///
    /// # Errors
    ///
    /// If the file cannot be written; the existing one is then left as it was.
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

    /// The folder's display name in Picasa, if it was renamed there.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.doc.section("Picasa")?.get("name")
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.doc.section("Picasa")?.get("description")
    }

    /// Every file that has metadata. Files without any are simply absent.
    pub fn images(&self) -> impl Iterator<Item = ImageMeta<'_>> {
        self.doc
            .sections()
            .filter(|s| is_image_section(s.name()))
            .map(|section| ImageMeta { section })
    }

    /// Looks a file up by name. Picasa ran on case-insensitive file systems,
    /// so a differently-cased match is accepted when there is no exact one.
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

    /// Albums that have at least one image in this folder.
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
                })
            })
            .collect()
    }

    /// Contact id to display name, for the people tagged in this folder.
    #[must_use]
    pub fn contacts(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for section in ["Contacts", "Contacts2"] {
            let Some(section) = self.doc.section(section) else {
                continue;
            };
            for (id, value) in section.iter() {
                // Value is `Name;;` (further fields are unused in practice).
                let name = value.split(';').next().unwrap_or("");
                out.insert(id.to_owned(), name.to_owned());
            }
        }
        out
    }

    pub fn set_starred(&mut self, file_name: &str, starred: bool) {
        self.set_key(file_name, "star", starred.then_some("yes"));
    }

    /// Sets the rotation in clockwise quarter turns; 0 removes it.
    pub fn set_rotation(&mut self, file_name: &str, quarter_turns: u8) {
        let value = format!("rotate({})", quarter_turns % 4);
        self.set_key(
            file_name,
            "rotate",
            (!quarter_turns.is_multiple_of(4)).then_some(value.as_str()),
        );
    }

    /// Sets or (with `None`) removes one key of an image. An image left with
    /// no keys loses its section, as in files Picasa writes.
    fn set_key(&mut self, file_name: &str, key: &str, value: Option<&str>) {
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

/// Metadata of a single file, borrowed from its folder.
#[derive(Debug, Clone, Copy)]
pub struct ImageMeta<'a> {
    section: &'a Section,
}

impl<'a> ImageMeta<'a> {
    #[must_use]
    pub fn file_name(&self) -> &'a str {
        self.section.name()
    }

    /// Raw access, for keys without a typed accessor.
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

    /// Clockwise quarter turns (0 to 3), from `rotate=rotate(N)`.
    #[must_use]
    pub fn rotation(&self) -> u8 {
        self.section
            .get("rotate")
            .and_then(|v| {
                v.strip_prefix("rotate(")?
                    .strip_suffix(')')?
                    .parse::<u8>()
                    .ok()
            })
            .map_or(0, |n| n % 4)
    }

    #[must_use]
    pub fn crop(&self) -> Option<Rect64> {
        Rect64::parse(self.section.get("crop")?)
    }

    /// Edits in the order they are applied. Empty if the image is unedited.
    pub fn filters(&self) -> Vec<Filter> {
        self.section.get("filters").map_or_default(filters::parse)
    }

    /// Face regions, from `faces=rect64(..),contactid;rect64(..),contactid`.
    #[must_use]
    pub fn faces(&self) -> Vec<Face> {
        let Some(value) = self.section.get("faces") else {
            return Vec::new();
        };
        value
            .split(';')
            .filter_map(|part| {
                let (rect, contact_id) = part.rsplit_once(',')?;
                Some(Face {
                    rect: Rect64::parse(rect)?,
                    contact_id: contact_id.to_owned(),
                })
            })
            .collect()
    }

    /// Tokens of the albums this image belongs to.
    #[must_use]
    pub fn album_tokens(&self) -> Vec<&'a str> {
        self.section
            .get("albums")
            .map_or_default(|v| v.split(',').filter(|t| !t.is_empty()).collect())
    }
}
