//! What the app remembers between runs, besides the index: which folders
//! it shows, how the library is laid out, the albums and the people.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use mosaic_library::export::{Quality, Size};
use mosaic_library::likeness::{self, Thresholds};
use mosaic_library::print::{Fit, Label, Layout, Paper};
use mosaic_library::{collage, movie, poster, web};
use picasa_format::{Album, FolderMeta, IniDocument, Rect64};

use crate::model::{FolderSort, FolderView, Ignored, PhotoSort, Refusal, View};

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

/// What the Export dialog was last set to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExportSettings {
    /// The folder the exported folders are made in.
    pub location: Option<PathBuf>,
    pub size: Size,
    pub quality: Quality,
    pub watermark: String,
    /// The text is kept for the next time even when it is not used.
    pub watermark_on: bool,
}

/// What the Print dialog was last set to. The number of copies is not
/// remembered: a second set is asked for seldom, and printed by mistake
/// expensively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintSettings {
    pub paper: Paper,
    pub layout: Layout,
    pub fit: Fit,
    pub label: Label,
    /// `None` opens the pages in the system's PDF viewer.
    pub printer: Option<String>,
}

impl Default for PrintSettings {
    fn default() -> Self {
        PrintSettings {
            paper: local_paper(),
            layout: Layout::default(),
            fit: Fit::default(),
            label: Label::default(),
            printer: None,
        }
    }
}

/// Letter where it is the paper sold (North America, mostly), else A4.
fn local_paper() -> Paper {
    let locale = sys_locale::get_locale().unwrap_or_default();
    let region = locale.split(['-', '_', '.']).nth(1).unwrap_or_default();
    let letter = ["US", "CA", "MX", "PH", "CL", "CO", "VE", "PR"];
    if letter.contains(&region.to_ascii_uppercase().as_str()) {
        Paper::Letter
    } else {
        Paper::A4
    }
}

/// What Export as HTML Page was last set to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSettings {
    /// The folder the exported folders are made in.
    pub location: Option<PathBuf>,
    pub size: Size,
    pub template: web::Template,
}

impl Default for WebSettings {
    fn default() -> Self {
        let options = web::Options::default();
        WebSettings {
            location: None,
            size: options.size,
            template: options.template,
        }
    }
}

/// What the dialogs and screens of the Create menu were last set to. Of
/// a collage, not a photo used as its background; of a movie, not its
/// audio track: those are about the photos and the film in hand.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CreateSettings {
    pub poster: poster::Options,
    pub web: WebSettings,
    pub collage: collage::Settings,
    pub movie: movie::Settings,
}

const STYLES: [(collage::Style, &str); 6] = [
    (collage::Style::PicturePile, "pile"),
    (collage::Style::Mosaic, "mosaic"),
    (collage::Style::FrameMosaic, "frame"),
    (collage::Style::Grid, "grid"),
    (collage::Style::ContactSheet, "contact"),
    (collage::Style::MultipleExposure, "exposure"),
];

const BORDERS: [(collage::Border, &str); 3] = [
    (collage::Border::None, "none"),
    (collage::Border::White, "white"),
    (collage::Border::Polaroid, "polaroid"),
];

/// The screen's own shape is kept without its size, which is asked of
/// the screen each time.
const FORMATS: [(collage::Format, &str); 10] = [
    (collage::Format::Display(0, 0), "display"),
    (collage::Format::Square, "square"),
    (collage::Format::FourBySix, "4x6"),
    (collage::Format::FiveBySeven, "5x7"),
    (collage::Format::EightByTen, "8x10"),
    (collage::Format::Standard, "4:3"),
    (collage::Format::Widescreen, "16:10"),
    (collage::Format::Hd, "16:9"),
    (collage::Format::A4, "a4"),
    (collage::Format::Letter, "letter"),
];

const TEMPLATES: [(web::Template, &str); 6] = [
    (web::Template::TwoPageGrey, "two-grey"),
    (web::Template::TwoPageBlack, "two-black"),
    (web::Template::OnePageGrey, "one-grey"),
    (web::Template::OnePageBlack, "one-black"),
    (web::Template::OnePageWhite, "one-white"),
    (web::Template::Xml, "xml"),
];

const TRANSITIONS: [(movie::Transition, &str); 6] = [
    (movie::Transition::Cut, "cut"),
    (movie::Transition::Dissolve, "dissolve"),
    (movie::Transition::PanAndZoom, "pan-zoom"),
    (movie::Transition::Wipe, "wipe"),
    (movie::Transition::Circle, "circle"),
    (movie::Transition::Rectangle, "rectangle"),
];

fn by_id<T: Copy>(table: &[(T, &str)], id: Option<&str>) -> Option<T> {
    let found = table.iter().find(|(_, known)| Some(*known) == id);
    found.map(|(value, _)| *value)
}

fn id_of<T: PartialEq>(table: &[(T, &'static str)], value: &T) -> &'static str {
    let found = table.iter().find(|(known, _)| known == value);
    found.map_or("", |(_, id)| id)
}

fn hex_colour(text: &str) -> Option<[u8; 3]> {
    let value = u32::from_str_radix(text, 16)
        .ok()
        .filter(|_| text.len() == 6)?;
    let [_, red, green, blue] = value.to_be_bytes();
    Some([red, green, blue])
}

const POSTER: &str = "Poster";
const WEB: &str = "Web";
const COLLAGE: &str = "Collage";
const MOVIE: &str = "Movie";

impl CreateSettings {
    fn load(doc: &IniDocument) -> Self {
        let said = |section: &str, key: &str| doc.section(section).and_then(|s| s.get(key));
        let yes = |section: &str, key: &str, otherwise: bool| {
            said(section, key).map_or(otherwise, |value| value == "yes")
        };
        let part = |section: &str, key: &str, otherwise: f32| {
            let number = said(section, key).and_then(|value| value.parse::<f32>().ok());
            number
                .filter(|n| (0.0..=1.0).contains(n))
                .unwrap_or(otherwise)
        };
        let defaults = CreateSettings::default();
        let (poster, collage, movie) = (defaults.poster, defaults.collage, defaults.movie);
        let frame = said(MOVIE, "size").and_then(|size| {
            let (width, height) = size.split_once('x')?;
            let size = (width.parse().ok()?, height.parse().ok()?);
            movie::DIMENSIONS.contains(&size).then_some(size)
        });
        CreateSettings {
            poster: poster::Options {
                percent: said(POSTER, "size")
                    .and_then(|size| size.parse().ok())
                    .filter(|size| poster::SIZES.contains(size))
                    .unwrap_or(poster.percent),
                paper: match said(POSTER, "paper") {
                    Some("4x6") => poster::Paper::FourBySix,
                    Some("letter") => poster::Paper::Letter,
                    _ => poster.paper,
                },
                overlap: yes(POSTER, "overlap", poster.overlap),
            },
            web: WebSettings {
                location: said(WEB, "location")
                    .filter(|location| !location.is_empty())
                    .map(PathBuf::from),
                size: match said(WEB, "size") {
                    Some("original") => Size::Original,
                    Some(size) => size
                        .parse()
                        .ok()
                        .filter(|size| web::SIZES.contains(size))
                        .map_or(defaults.web.size, Size::LongestSide),
                    None => defaults.web.size,
                },
                template: by_id(&TEMPLATES, said(WEB, "template")).unwrap_or_default(),
            },
            collage: collage::Settings {
                style: by_id(&STYLES, said(COLLAGE, "style")).unwrap_or(collage.style),
                border: by_id(&BORDERS, said(COLLAGE, "border")).unwrap_or(collage.border),
                background: said(COLLAGE, "background")
                    .and_then(hex_colour)
                    .map_or(collage.background, collage::Background::Colour),
                format: by_id(&FORMATS, said(COLLAGE, "format")).unwrap_or(collage.format),
                orientation: if said(COLLAGE, "orientation") == Some("portrait") {
                    collage::Orientation::Portrait
                } else {
                    collage::Orientation::Landscape
                },
                shadows: yes(COLLAGE, "shadows", collage.shadows),
                captions: yes(COLLAGE, "captions", collage.captions),
                spacing: part(COLLAGE, "spacing", collage.spacing),
            },
            movie: movie::Settings {
                transition: by_id(&TRANSITIONS, said(MOVIE, "transition"))
                    .unwrap_or(movie.transition),
                seconds: said(MOVIE, "seconds")
                    .and_then(|seconds| seconds.parse().ok())
                    .filter(|seconds| movie::SECONDS.contains(seconds))
                    .unwrap_or(movie.seconds),
                overlap: part(MOVIE, "overlap", movie.overlap),
                size: frame.unwrap_or(movie.size),
                captions: yes(MOVIE, "captions", movie.captions),
                full_frame: yes(MOVIE, "full_frame", movie.full_frame),
                audio: None,
                sync: movie.sync,
            },
        }
    }

    fn save(&self, doc: &mut IniDocument) {
        let yes_no = |on: bool| if on { "yes" } else { "no" };
        let section = doc.section_or_insert(POSTER);
        section.set("size", &self.poster.percent.to_string());
        section.set(
            "paper",
            match self.poster.paper {
                poster::Paper::FourBySix => "4x6",
                poster::Paper::Letter => "letter",
            },
        );
        section.set("overlap", yes_no(self.poster.overlap));

        let section = doc.section_or_insert(WEB);
        let location = self.web.location.as_ref();
        section.set(
            "location",
            &location.map_or_default(|l| l.to_string_lossy().into_owned()),
        );
        section.set(
            "size",
            &match self.web.size {
                Size::Original => "original".to_owned(),
                Size::LongestSide(longest) => longest.to_string(),
            },
        );
        section.set("template", id_of(&TEMPLATES, &self.web.template));

        let collage = &self.collage;
        let section = doc.section_or_insert(COLLAGE);
        section.set("style", id_of(&STYLES, &collage.style));
        section.set("border", id_of(&BORDERS, &collage.border));
        if let collage::Background::Colour([red, green, blue]) = collage.background {
            section.set("background", &format!("{red:02x}{green:02x}{blue:02x}"));
        }
        let format = match collage.format {
            collage::Format::Display(..) => collage::Format::Display(0, 0),
            format => format,
        };
        section.set("format", id_of(&FORMATS, &format));
        section.set(
            "orientation",
            match collage.orientation {
                collage::Orientation::Landscape => "landscape",
                collage::Orientation::Portrait => "portrait",
            },
        );
        section.set("shadows", yes_no(collage.shadows));
        section.set("captions", yes_no(collage.captions));
        section.set("spacing", &format!("{:.2}", collage.spacing));

        let movie = &self.movie;
        let section = doc.section_or_insert(MOVIE);
        section.set("transition", id_of(&TRANSITIONS, &movie.transition));
        section.set("seconds", &format!("{:.1}", movie.seconds));
        section.set("overlap", &format!("{:.2}", movie.overlap));
        section.set("size", &format!("{}x{}", movie.size.0, movie.size.1));
        section.set("captions", yes_no(movie.captions));
        section.set("full_frame", yes_no(movie.full_frame));
    }
}

const LAYOUTS: [(Layout, &str); 7] = [
    (Layout::Wallet, "wallet"),
    (Layout::ThreeByFive, "3.5x5"),
    (Layout::FourBySix, "4x6"),
    (Layout::FiveBySeven, "5x7"),
    (Layout::EightByTen, "8x10"),
    (Layout::FullPage, "page"),
    (Layout::ContactSheet, "contact"),
];

#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own in the settings file"
)]
pub struct Settings {
    pub view: View,
    pub tags_panel: bool,
    /// Picasa's People panel, which has the place of the Tags panel.
    pub people_panel: bool,
    /// Picasa's Properties panel, in the same place.
    pub properties_panel: bool,
    /// Picasa's "Histogram & Camera Information", under the edit panel.
    pub histogram: bool,
    /// Whether the faces of the open photo are framed on it.
    pub face_boxes: bool,
    /// Whether the photos are looked through for faces.
    pub face_detection: bool,
    /// Picasa's two sliders: how alike faces must be to be shown as one
    /// group, and to be asked about for a person.
    pub alike: Thresholds,
    /// How long the slideshow stays on each photo.
    pub slideshow_seconds: u8,
    pub export: ExportSettings,
    pub print: PrintSettings,
    pub create: CreateSettings,
    /// It was said once that this computer has nothing to show videos
    /// with, and is not said again.
    pub told_of_ffmpeg: bool,
    /// Whether the app asks, when it starts, if a newer version is out.
    pub check_updates: bool,
}

/// The display times Picasa's slideshow offered.
pub const SLIDESHOW_SECONDS: std::ops::RangeInclusive<u8> = 1..=20;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            view: View::default(),
            tags_panel: false,
            people_panel: false,
            properties_panel: false,
            histogram: false,
            face_boxes: true,
            face_detection: true,
            alike: Thresholds::default(),
            slideshow_seconds: 3,
            export: ExportSettings::default(),
            print: PrintSettings::default(),
            create: CreateSettings::default(),
            told_of_ffmpeg: false,
            check_updates: true,
        }
    }
}

const VIEW: &str = "View";
const FACES: &str = "Faces";
const SLIDESHOW: &str = "Slideshow";
const EXPORT: &str = "Export";
const PRINT: &str = "Print";
const UPDATES: &str = "Updates";

impl Settings {
    pub fn load(file: &Path) -> Self {
        let doc = IniDocument::parse(&std::fs::read(file).unwrap_or_default());
        let get = |key: &str| doc.section(VIEW).and_then(|section| section.get(key));
        let on = |key: &str| get(key) == Some("yes");
        let export = |key: &str| doc.section(EXPORT).and_then(|section| section.get(key));
        let print = |key: &str| doc.section(PRINT).and_then(|section| section.get(key));
        let defaults = Settings::default();
        let alike = |key: &str, otherwise: f32| {
            let said = doc.section(FACES).and_then(|section| section.get(key));
            said.and_then(|said| said.parse::<f32>().ok())
                .filter(|level| (likeness::LEAST..=likeness::MOST).contains(level))
                .unwrap_or(otherwise)
        };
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
            people_panel: on("people") && !on("tags"),
            properties_panel: on("properties") && !on("people") && !on("tags"),
            histogram: on("histogram"),
            face_boxes: get("faces").map_or(defaults.face_boxes, |faces| faces == "yes"),
            face_detection: doc
                .section(FACES)
                .and_then(|section| section.get("detect"))
                .map_or(defaults.face_detection, |detect| detect == "yes"),
            alike: Thresholds {
                group: alike("group", defaults.alike.group),
                suggest: alike("suggest", defaults.alike.suggest),
            },
            slideshow_seconds: doc
                .section(SLIDESHOW)
                .and_then(|section| section.get("seconds")?.parse().ok())
                .filter(|seconds| SLIDESHOW_SECONDS.contains(seconds))
                .unwrap_or(defaults.slideshow_seconds),
            export: ExportSettings {
                location: export("location")
                    .filter(|location| !location.is_empty())
                    .map(PathBuf::from),
                size: export("size")
                    .and_then(|size| size.parse().ok())
                    .map_or(Size::Original, Size::LongestSide),
                quality: match export("quality") {
                    Some("normal") => Quality::Normal,
                    Some("maximum") => Quality::Maximum,
                    Some("minimum") => Quality::Minimum,
                    Some(level) => level.parse().map_or(Quality::Automatic, |level: u8| {
                        Quality::Custom(level.clamp(1, 100))
                    }),
                    None => Quality::Automatic,
                },
                watermark: export("watermark").unwrap_or_default().to_owned(),
                watermark_on: export("watermark_on") == Some("yes"),
            },
            print: PrintSettings {
                paper: match print("paper") {
                    Some("a4") => Paper::A4,
                    Some("letter") => Paper::Letter,
                    _ => defaults.print.paper,
                },
                layout: LAYOUTS
                    .iter()
                    .find(|(_, id)| print("layout") == Some(id))
                    .map_or(defaults.print.layout, |(layout, _)| *layout),
                fit: if print("fit") == Some("crop") {
                    Fit::Crop
                } else {
                    Fit::Shrink
                },
                label: match print("label") {
                    Some("caption") => Label::Caption,
                    Some("name") => Label::FileName,
                    _ => Label::None,
                },
                printer: print("printer")
                    .filter(|printer| !printer.is_empty())
                    .map(str::to_owned),
            },
            create: CreateSettings::load(&doc),
            told_of_ffmpeg: on("told_of_ffmpeg"),
            check_updates: doc
                .section(UPDATES)
                .and_then(|section| section.get("check"))
                .map_or(defaults.check_updates, |check| check == "yes"),
        }
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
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
        section.set("people", yes_no(self.people_panel));
        section.set("properties", yes_no(self.properties_panel));
        section.set("histogram", yes_no(self.histogram));
        section.set("faces", yes_no(self.face_boxes));
        section.set("told_of_ffmpeg", yes_no(self.told_of_ffmpeg));
        let section = doc.section_or_insert(FACES);
        section.set("detect", yes_no(self.face_detection));
        section.set("group", &format!("{:.2}", self.alike.group));
        section.set("suggest", &format!("{:.2}", self.alike.suggest));
        doc.section_or_insert(SLIDESHOW)
            .set("seconds", &self.slideshow_seconds.to_string());
        doc.section_or_insert(UPDATES)
            .set("check", yes_no(self.check_updates));

        let section = doc.section_or_insert(EXPORT);
        let location = self.export.location.as_ref();
        section.set(
            "location",
            &location.map_or_default(|l| l.to_string_lossy().into_owned()),
        );
        section.set(
            "size",
            &match self.export.size {
                Size::Original => "original".to_owned(),
                Size::LongestSide(longest) => longest.to_string(),
            },
        );
        section.set(
            "quality",
            &match self.export.quality {
                Quality::Automatic => "automatic".to_owned(),
                Quality::Normal => "normal".to_owned(),
                Quality::Maximum => "maximum".to_owned(),
                Quality::Minimum => "minimum".to_owned(),
                Quality::Custom(level) => level.to_string(),
            },
        );
        section.set("watermark", &self.export.watermark);
        section.set("watermark_on", yes_no(self.export.watermark_on));

        let section = doc.section_or_insert(PRINT);
        section.set(
            "paper",
            match self.print.paper {
                Paper::A4 => "a4",
                Paper::Letter => "letter",
            },
        );
        let layout = LAYOUTS
            .iter()
            .find(|(layout, _)| *layout == self.print.layout);
        section.set("layout", layout.map_or("4x6", |(_, id)| id));
        section.set(
            "fit",
            match self.print.fit {
                Fit::Shrink => "shrink",
                Fit::Crop => "crop",
            },
        );
        section.set(
            "label",
            match self.print.label {
                Label::None => "none",
                Label::Caption => "caption",
                Label::FileName => "name",
            },
        );
        section.set("printer", self.print.printer.as_deref().unwrap_or_default());
        self.create.save(&mut doc);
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

/// The people named or renamed here, each id with its name as a folder's
/// ini has them. The folders only know the people in their own photos,
/// and Picasa's contact list is not written to, so this is where a person
/// is whatever becomes of the photos, and where a name given here is kept
/// when a folder cannot be written to.
#[derive(Debug, Default)]
pub struct PeopleStore {
    file: Option<PathBuf>,
    meta: FolderMeta,
}

impl PeopleStore {
    pub fn load(file: Option<PathBuf>) -> Self {
        let bytes = file.as_ref().and_then(|file| std::fs::read(file).ok());
        PeopleStore {
            file,
            meta: FolderMeta::parse(&bytes.unwrap_or_default()),
        }
    }

    /// Contact id to name.
    pub fn names(&self) -> BTreeMap<String, String> {
        self.meta.contacts()
    }

    pub fn set(&mut self, ids: &[String], name: &str) -> io::Result<()> {
        for id in ids {
            self.meta.set_contact(id, name);
        }
        self.save()
    }

    pub fn remove(&mut self, ids: &[String]) -> io::Result<()> {
        for id in ids {
            self.meta.forget_contact(id);
        }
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

/// The parts of photos the user said are no faces, or none to be named.
/// Kept with the settings and not with what was found in the photos:
/// that can be found again, and this is the user's own doing.
///
/// A photo is known by its path alone, so that what was ignored stays so
/// when the file changes (a caption, a save) and is looked at again; the
/// part by its rectangle, relative to the file as stored like the ini's,
/// which a face found again is compared with.
///
/// One photo to a line: the rectangles as the ini writes them, without
/// the `rect64()`, then a tab and the path. `+ini` after a rectangle says
/// that the ini had it.
#[derive(Debug, Default)]
pub struct IgnoredFaces {
    file: Option<PathBuf>,
    by_photo: BTreeMap<PathBuf, Vec<Ignored>>,
}

const FROM_INI: &str = "+ini";

impl IgnoredFaces {
    pub fn load(file: Option<PathBuf>) -> Self {
        let text = file
            .as_ref()
            .and_then(|file| std::fs::read_to_string(file).ok());
        let mut by_photo = BTreeMap::new();
        for line in text.unwrap_or_default().lines() {
            let Some((rects, path)) = line.split_once('\t') else {
                continue;
            };
            let ignored: Vec<Ignored> = rects
                .split(',')
                .filter_map(|entry| {
                    let (hex, from_ini) = match entry.strip_suffix(FROM_INI) {
                        Some(hex) => (hex, true),
                        None => (entry, false),
                    };
                    let rect = Rect64::parse(hex)?;
                    Some(Ignored { rect, from_ini })
                })
                .collect();
            if !ignored.is_empty() && !path.is_empty() {
                by_photo.insert(PathBuf::from(path), ignored);
            }
        }
        IgnoredFaces { file, by_photo }
    }

    pub fn all(&self) -> HashMap<PathBuf, Vec<Ignored>> {
        let photos = self.by_photo.iter();
        photos
            .map(|(path, list)| (path.clone(), list.clone()))
            .collect()
    }

    pub fn add(&mut self, faces: &[(PathBuf, Ignored)]) -> io::Result<()> {
        for (photo, ignored) in faces {
            let list = self.by_photo.entry(photo.clone()).or_default();
            if !list.iter().any(|known| known.rect == ignored.rect) {
                list.push(*ignored);
            }
        }
        self.save()
    }

    pub fn remove(&mut self, photo: &Path, rect: Rect64) -> io::Result<()> {
        if let Some(list) = self.by_photo.get_mut(photo) {
            list.retain(|known| known.rect != rect);
            if list.is_empty() {
                self.by_photo.remove(photo);
            }
        }
        self.save()
    }

    /// For photos the app itself renamed or moved, each from one path to
    /// another.
    pub fn moved(&mut self, moves: &[(PathBuf, PathBuf)]) -> io::Result<()> {
        let mut any = false;
        for (from, to) in moves {
            if let Some(list) = self.by_photo.remove(from) {
                self.by_photo.insert(to.clone(), list);
                any = true;
            }
        }
        if any { self.save() } else { Ok(()) }
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut text = String::new();
        for (path, list) in &self.by_photo {
            // A line is a photo: one whose name has a line break in it
            // cannot be written down, and is only ignored until the app
            // is closed.
            let path = path.to_string_lossy();
            if path.contains(['\n', '\r']) {
                continue;
            }
            let rects: Vec<String> = list
                .iter()
                .map(|i| {
                    format!(
                        "{}{}",
                        i.rect.to_hex(),
                        if i.from_ini { FROM_INI } else { "" }
                    )
                })
                .collect();
            text.push_str(&rects.join(","));
            text.push('\t');
            text.push_str(&path);
            text.push('\n');
        }
        write_whole(file, text.as_bytes())
    }
}

/// What the user said of faces nobody named: that one is not a person's,
/// or not one of the faces it was shown with. Kept with the settings,
/// like what was ignored and for the same reasons, and by the photo's
/// path and the face's rectangle like it.
///
/// A person is known by name, as everywhere here; the lines of somebody
/// renamed follow them, and those of somebody removed go.
///
/// One answer to a line: the rectangle, a tab, the person's name (none
/// for a face that is to stay on its own), a tab, the path.
#[derive(Debug, Default)]
pub struct RefusedFaces {
    file: Option<PathBuf>,
    by_photo: BTreeMap<PathBuf, Vec<Refusal>>,
}

impl RefusedFaces {
    pub fn load(file: Option<PathBuf>) -> Self {
        let text = file
            .as_ref()
            .and_then(|file| std::fs::read_to_string(file).ok());
        let mut by_photo: BTreeMap<PathBuf, Vec<Refusal>> = BTreeMap::new();
        for line in text.unwrap_or_default().lines() {
            let mut parts = line.splitn(3, '\t');
            let (Some(rect), Some(person), Some(path)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Some(rect) = Rect64::parse(rect).filter(|_| !path.is_empty()) else {
                continue;
            };
            let person = Some(person.to_owned()).filter(|person| !person.is_empty());
            let list = by_photo.entry(PathBuf::from(path)).or_default();
            list.push(Refusal { rect, person });
        }
        RefusedFaces { file, by_photo }
    }

    pub fn all(&self) -> HashMap<PathBuf, Vec<Refusal>> {
        let photos = self.by_photo.iter();
        photos
            .map(|(path, list)| (path.clone(), list.clone()))
            .collect()
    }

    pub fn add(&mut self, photo: &Path, refusal: Refusal) -> io::Result<()> {
        let list = self.by_photo.entry(photo.to_owned()).or_default();
        if list.contains(&refusal) {
            return Ok(());
        }
        list.push(refusal);
        self.save()
    }

    /// Takes back that a face is not a person's: somebody just said it is.
    pub fn allow(&mut self, photo: &Path, rect: Rect64, person: &str) -> io::Result<()> {
        let Some(list) = self.by_photo.get_mut(photo) else {
            return Ok(());
        };
        let before = list.len();
        list.retain(|known| known.rect != rect || known.person.as_deref() != Some(person));
        if list.len() == before {
            return Ok(());
        }
        if list.is_empty() {
            self.by_photo.remove(photo);
        }
        self.save()
    }

    /// For a person who got another name, or was found to be somebody
    /// else there is: what was not theirs is not theirs under that name.
    pub fn renamed(&mut self, from: &str, to: &str) -> io::Result<()> {
        let mut any = false;
        for list in self.by_photo.values_mut() {
            for refusal in list.iter_mut() {
                if refusal.person.as_deref() == Some(from) {
                    refusal.person = Some(to.to_owned());
                    any = true;
                }
            }
            let mut kept: Vec<Refusal> = Vec::with_capacity(list.len());
            for refusal in list.drain(..) {
                if !kept.contains(&refusal) {
                    kept.push(refusal);
                }
            }
            *list = kept;
        }
        if any { self.save() } else { Ok(()) }
    }

    /// For a person who was removed: a new one of that name is nobody
    /// anything was said of.
    pub fn forget(&mut self, person: &str) -> io::Result<()> {
        let before: usize = self.by_photo.values().map(Vec::len).sum();
        for list in self.by_photo.values_mut() {
            list.retain(|refusal| refusal.person.as_deref() != Some(person));
        }
        self.by_photo.retain(|_, list| !list.is_empty());
        if before == self.by_photo.values().map(Vec::len).sum::<usize>() {
            return Ok(());
        }
        self.save()
    }

    /// For photos the app itself renamed or moved, each from one path to
    /// another.
    pub fn moved(&mut self, moves: &[(PathBuf, PathBuf)]) -> io::Result<()> {
        let mut any = false;
        for (from, to) in moves {
            if let Some(list) = self.by_photo.remove(from) {
                self.by_photo.insert(to.clone(), list);
                any = true;
            }
        }
        if any { self.save() } else { Ok(()) }
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut text = String::new();
        for (path, list) in &self.by_photo {
            // As for what is ignored: a line is one answer.
            let path = path.to_string_lossy();
            if path.contains(['\n', '\r']) {
                continue;
            }
            for refusal in list {
                let person = refusal.person.as_deref().unwrap_or_default();
                let _ = writeln!(text, "{}\t{person}\t{path}", refusal.rect.to_hex());
            }
        }
        write_whole(file, text.as_bytes())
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
    fn one_panel_on_the_right_is_remembered_and_the_histogram() {
        let dir = temp_dir("settings-panels");
        let file = dir.join("settings.ini");
        let settings = Settings {
            properties_panel: true,
            histogram: true,
            ..Settings::default()
        };
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file), settings);
        // They share a place: a file that says several shows one.
        std::fs::write(&file, "[View]\nproperties=yes\npeople=yes\n").unwrap();
        let loaded = Settings::load(&file);
        assert!(loaded.people_panel && !loaded.properties_panel && !loaded.histogram);
        std::fs::remove_dir_all(&dir).unwrap();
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
            face_boxes: false,
            face_detection: false,
            alike: Thresholds {
                group: 0.55,
                suggest: 0.35,
            },
            slideshow_seconds: 7,
            export: ExportSettings {
                location: Some(PathBuf::from("/media/usb stick/Per enviar")),
                size: Size::LongestSide(1600),
                quality: Quality::Custom(72),
                watermark: "© Família Simó".to_owned(),
                watermark_on: true,
            },
            print: PrintSettings {
                paper: Paper::Letter,
                layout: Layout::ContactSheet,
                fit: Fit::Crop,
                label: Label::FileName,
                printer: Some("Office_Laser".to_owned()),
            },
            create: CreateSettings {
                poster: poster::Options {
                    percent: 500,
                    paper: poster::Paper::FourBySix,
                    overlap: true,
                },
                web: WebSettings {
                    location: Some(PathBuf::from("/srv/web")),
                    size: Size::Original,
                    template: web::Template::Xml,
                },
                collage: collage::Settings {
                    style: collage::Style::FrameMosaic,
                    border: collage::Border::Polaroid,
                    background: collage::Background::Colour([16, 32, 255]),
                    format: collage::Format::Display(0, 0),
                    orientation: collage::Orientation::Portrait,
                    shadows: false,
                    captions: true,
                    spacing: 0.75,
                },
                movie: movie::Settings {
                    transition: movie::Transition::Wipe,
                    seconds: 6.5,
                    overlap: 0.25,
                    size: (1280, 720),
                    captions: true,
                    full_frame: true,
                    ..movie::Settings::default()
                },
            },
            told_of_ffmpeg: true,
            ..Settings::default()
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

        let file = dir.join("people.ini");
        let mut people = PeopleStore::load(Some(file.clone()));
        let ids = ["8e62398ebda8c1a5".to_owned(), "505fe59cabad947".to_owned()];
        people.set(&ids, "Maria Simó").unwrap();
        people.set(&ids[1..], "Glòria").unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "[Contacts2]\n8e62398ebda8c1a5=Maria Simó;;\n505fe59cabad947=Glòria;;\n"
        );
        let saved = PeopleStore::load(Some(file.clone())).names();
        assert_eq!(saved[&ids[0]], "Maria Simó");
        assert_eq!(saved[&ids[1]], "Glòria");
        people.remove(&ids).unwrap();
        assert!(PeopleStore::load(Some(file)).names().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ignored_faces_are_remembered_by_photo() {
        let dir = temp_dir("ignored");
        let file = dir.join("nested/ignored-faces.txt");
        let mut ignored = IgnoredFaces::load(Some(file.clone()));
        assert!(ignored.all().is_empty());
        let rect = |hex: &str| Rect64::parse(hex).unwrap();
        let found = Ignored {
            rect: rect("3f845bcb59418507"),
            from_ini: false,
        };
        let known = Ignored {
            rect: rect("a3d70a3d70a3"),
            from_ini: true,
        };
        // A name with all a line of the file could trip over, but a break.
        let odd = Path::new("/fotos/2011, estiu/a\tb = [c].jpg");
        let other = PathBuf::from("/fotos/z.jpg");
        ignored.add(&[(odd.to_owned(), found)]).unwrap();
        ignored
            .add(&[
                (odd.to_owned(), known),
                (odd.to_owned(), found),
                (other, known),
            ])
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "3f845bcb59418507,a3d70a3d70a3+ini\t/fotos/2011, estiu/a\tb = [c].jpg\n\
             a3d70a3d70a3+ini\t/fotos/z.jpg\n"
        );
        let mut ignored = IgnoredFaces::load(Some(file.clone()));
        assert_eq!(ignored.all()[odd], [found, known]);

        let moves = [(odd.to_owned(), PathBuf::from("/altres/d.jpg"))];
        ignored.moved(&moves).unwrap();
        ignored
            .remove(Path::new("/fotos/z.jpg"), known.rect)
            .unwrap();
        ignored
            .remove(Path::new("/altres/d.jpg"), found.rect)
            .unwrap();
        let ignored = IgnoredFaces::load(Some(file.clone()));
        assert_eq!(ignored.all().len(), 1);
        assert_eq!(ignored.all()[Path::new("/altres/d.jpg")], [known]);

        // Lines that say nothing are passed over.
        std::fs::write(
            &file,
            "no tab\n\t/p/a.jpg\nxyz\t/p/b.jpg\n1\t\n2\t/p/c.jpg\n",
        )
        .unwrap();
        let ignored = IgnoredFaces::load(Some(file));
        assert_eq!(ignored.all().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_a_face_is_not_is_remembered_by_photo_and_person() {
        let dir = temp_dir("refused");
        let file = dir.join("nested/refused-faces.txt");
        let mut refused = RefusedFaces::load(Some(file.clone()));
        assert!(refused.all().is_empty());
        let rect = |hex: &str| Rect64::parse(hex).unwrap();
        let not = |hex: &str, person: Option<&str>| Refusal {
            rect: rect(hex),
            person: person.map(str::to_owned),
        };
        let odd = Path::new("/fotos/2011, estiu/a\tb = [c].jpg");
        refused
            .add(odd, not("3f845bcb59418507", Some("Maria Simó")))
            .unwrap();
        refused
            .add(odd, not("3f845bcb59418507", Some("Pere")))
            .unwrap();
        refused
            .add(odd, not("3f845bcb59418507", Some("Pere")))
            .unwrap();
        refused.add(odd, not("a3d70a3d70a3", None)).unwrap();
        refused
            .add(Path::new("/fotos/z.jpg"), not("1", Some("Pere")))
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "3f845bcb59418507\tMaria Simó\t/fotos/2011, estiu/a\tb = [c].jpg\n\
             3f845bcb59418507\tPere\t/fotos/2011, estiu/a\tb = [c].jpg\n\
             a3d70a3d70a3\t\t/fotos/2011, estiu/a\tb = [c].jpg\n\
             1\tPere\t/fotos/z.jpg\n"
        );
        let mut refused = RefusedFaces::load(Some(file.clone()));
        assert_eq!(refused.all()[odd].len(), 3);

        // Pere turns out to be Maria; then Maria is removed.
        refused.renamed("Pere", "Maria Simó").unwrap();
        let all = refused.all();
        assert_eq!(
            all[odd],
            [
                not("3f845bcb59418507", Some("Maria Simó")),
                not("a3d70a3d70a3", None)
            ]
        );
        refused
            .moved(&[(odd.to_owned(), PathBuf::from("/altres/d.jpg"))])
            .unwrap();
        refused
            .allow(Path::new("/fotos/z.jpg"), rect("1"), "Maria Simó")
            .unwrap();
        refused.forget("Maria Simó").unwrap();
        let refused = RefusedFaces::load(Some(file.clone()));
        let all = refused.all();
        assert_eq!(all.len(), 1);
        assert_eq!(all[Path::new("/altres/d.jpg")], [not("a3d70a3d70a3", None)]);

        // Lines that say nothing are passed over.
        std::fs::write(
            &file,
            "no tab\n1\tPere\n\tPere\t/p/a.jpg\nxyz\t\t/p/b.jpg\n2\t\t/p/c.jpg\n",
        )
        .unwrap();
        assert_eq!(RefusedFaces::load(Some(file)).all().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
