//! Picasa's Export as HTML Page: a folder with a page that shows the
//! photos, small pictures of them to click on, and the photos themselves
//! at the size asked for. Nothing on the pages comes from anywhere else.
//!
//! Every picture is one a browser shows, under a name that says what it
//! is: a JPEG, PNG, GIF or WebP that nothing changes is copied as it is,
//! and anything else is written as a JPEG, as all of Picasa's were.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use image::ImageFormat;
use image::codecs::jpeg::JpegEncoder;

use crate::export::{self, Drawn, Failure, Quality, Size, in_own_folder};
use crate::print::Photo;
use crate::render::decode_oriented;

/// The picture sizes Picasa's dialog offered, in pixels.
pub const SIZES: [u32; 4] = [320, 640, 800, 1024];
/// The longer side of the small pictures.
const THUMBNAIL: u32 = 160;
const THUMBNAIL_QUALITY: u8 = 85;
const IMAGES: &str = "images";
const THUMBNAILS: &str = "thumbnails";

/// Picasa's list of templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Template {
    /// The small pictures on one page, each photo on a page of its own.
    #[default]
    TwoPageGrey,
    TwoPageBlack,
    /// The small pictures and the photos on the same page.
    OnePageGrey,
    OnePageBlack,
    OnePageWhite,
    /// No page: a list of the pictures for another program to read.
    Xml,
}

impl Template {
    pub const ALL: [Template; 6] = [
        Template::TwoPageGrey,
        Template::TwoPageBlack,
        Template::OnePageGrey,
        Template::OnePageBlack,
        Template::OnePageWhite,
        Template::Xml,
    ];

    /// Background, text and link colours.
    fn colours(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Template::TwoPageGrey | Template::OnePageGrey | Template::Xml => {
                ("#cccccc", "#222222", "#113388")
            }
            Template::TwoPageBlack | Template::OnePageBlack => ("#000000", "#dddddd", "#99bbff"),
            Template::OnePageWhite => ("#ffffff", "#222222", "#113388"),
        }
    }

    fn two_pages(self) -> bool {
        matches!(self, Template::TwoPageGrey | Template::TwoPageBlack)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub size: Size,
    pub title: String,
    pub template: Template,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            size: Size::LongestSide(SIZES[1]),
            title: String::new(),
            template: Template::default(),
        }
    }
}

/// What became of an export.
#[derive(Debug)]
pub struct Report {
    /// The folder that was made.
    pub folder: PathBuf,
    /// The page to open, or the list.
    pub index: PathBuf,
    pub exported: usize,
    pub skipped: Vec<(PathBuf, Failure)>,
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// A file name as a link to it from a page beside its folder.
fn link(folder: &str, name: &str) -> String {
    let mut out = format!("{folder}/");
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// The formats every browser shows.
const SHOWN: [ImageFormat; 4] = [
    ImageFormat::Jpeg,
    ImageFormat::Png,
    ImageFormat::Gif,
    ImageFormat::WebP,
];

/// One exported picture.
struct Entry {
    /// The photo's file in `images`.
    name: String,
    /// Its small picture's file in `thumbnails`.
    small: String,
    caption: Option<String>,
    size: (u32, u32),
}

/// What a file holding `format` is to end in: what the photo's own name
/// ends in if that says the same, as `.JPG` and `.jpeg` do.
fn extension(format: ImageFormat, file_name: &str) -> String {
    let own = Path::new(file_name)
        .extension()
        .and_then(|own| own.to_str());
    let known = |own: &&str| {
        let lower = own.to_ascii_lowercase();
        format.extensions_str().contains(&lower.as_str())
    };
    let usual = format.extensions_str().first().copied().unwrap_or("jpg");
    own.filter(known).unwrap_or(usual).to_owned()
}

/// The names of the pictures written so far, without their endings.
#[derive(Default)]
struct Names(Vec<String>);

impl Names {
    /// A name no other picture has, however it ends: `stem`, or with a
    /// number after it. A photo and its small picture share it, and the
    /// small pictures all end the same, so `a.png` and `a.jpg` could not
    /// both keep theirs. Capitals do not tell names apart, as they do
    /// not where the pages may be copied to.
    fn free(&mut self, stem: &str) -> String {
        let mut number = 0u32;
        loop {
            let name = match number {
                0 => stem.to_owned(),
                n => format!("{stem}-{n}"),
            };
            let lower = name.to_lowercase();
            if !self.0.contains(&lower) {
                self.0.push(lower);
                return name;
            }
            number += 1;
        }
    }
}

fn head(title: &str, template: Template) -> String {
    let (background, text, links) = template.colours();
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"generator\" content=\"Mosaic\">\n<title>{title}</title>\n<style>\n\
         body {{ background: {background}; color: {text}; font-family: sans-serif; \
         text-align: center; margin: 2em; }}\n\
         a {{ color: {links}; }}\n\
         .thumbnails a {{ display: inline-block; margin: 6px; }}\n\
         img {{ border: 0; max-width: 100%; height: auto; }}\n\
         .picture {{ margin: 2em 0; }}\n\
         </style>\n</head>\n<body>\n",
        title = escape(title),
    )
}

fn thumbnails(entries: &[Entry], target: impl Fn(usize) -> String) -> String {
    let mut out = String::from("<div class=\"thumbnails\">\n");
    for (index, entry) in entries.iter().enumerate() {
        let _ = writeln!(
            out,
            "<a href=\"{}\"><img src=\"{}\" alt=\"{}\"></a>",
            target(index),
            link(THUMBNAILS, &entry.small),
            escape(entry.caption.as_deref().unwrap_or(&entry.name)),
        );
    }
    out.push_str("</div>\n");
    out
}

fn picture(entry: &Entry) -> String {
    let mut out = format!(
        "<img src=\"{}\" width=\"{}\" height=\"{}\" alt=\"{}\">\n",
        link(IMAGES, &entry.name),
        entry.size.0,
        entry.size.1,
        escape(entry.caption.as_deref().unwrap_or(&entry.name)),
    );
    if let Some(caption) = &entry.caption {
        let _ = writeln!(out, "<p>{}</p>", escape(caption));
    }
    out
}

fn target(index: usize) -> String {
    format!("target{index}.html")
}

fn index_page(entries: &[Entry], options: &Options) -> String {
    let mut out = head(&options.title, options.template);
    let _ = writeln!(out, "<h1>{}</h1>", escape(&options.title));
    if options.template.two_pages() {
        out.push_str(&thumbnails(entries, target));
    } else {
        out.push_str(&thumbnails(entries, |index| format!("#picture{index}")));
        for (index, entry) in entries.iter().enumerate() {
            let _ = writeln!(out, "<div class=\"picture\" id=\"picture{index}\">");
            out.push_str(&picture(entry));
            out.push_str("</div>\n");
        }
    }
    out.push_str("</body>\n</html>\n");
    out
}

/// The page of one photo, with the way to the ones beside it.
fn target_page(entries: &[Entry], index: usize, options: &Options) -> String {
    let entry = &entries[index];
    let mut out = head(&options.title, options.template);
    out.push_str("<p>");
    if index > 0 {
        let _ = write!(out, "<a href=\"{}\">&laquo;</a> | ", target(index - 1));
    }
    let _ = write!(out, "<a href=\"index.html\">{}</a>", escape(&options.title));
    if index + 1 < entries.len() {
        let _ = write!(out, " | <a href=\"{}\">&raquo;</a>", target(index + 1));
    }
    out.push_str("</p>\n");
    out.push_str(&picture(entry));
    out.push_str("</body>\n</html>\n");
    out
}

fn xml(entries: &[Entry], options: &Options) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<album>\n");
    let _ = writeln!(out, "<albumName>{}</albumName>", escape(&options.title));
    let _ = writeln!(out, "<albumItemCount>{}</albumItemCount>", entries.len());
    out.push_str("<images>\n");
    for entry in entries {
        out.push_str("<image>\n");
        let _ = writeln!(out, "<itemName>{}</itemName>", escape(&entry.name));
        let caption = entry.caption.as_deref().unwrap_or_default();
        let _ = writeln!(out, "<itemCaption>{}</itemCaption>", escape(caption));
        let _ = writeln!(out, "<itemWidth>{}</itemWidth>", entry.size.0);
        let _ = writeln!(out, "<itemHeight>{}</itemHeight>", entry.size.1);
        let large = escape(&format!("{IMAGES}/{}", entry.name));
        let _ = writeln!(out, "<itemLargeImage>{large}</itemLargeImage>");
        let small = escape(&format!("{THUMBNAILS}/{}", entry.small));
        let _ = writeln!(out, "<itemThumbnailImage>{small}</itemThumbnailImage>");
        out.push_str("</image>\n");
    }
    out.push_str("</images>\n</album>\n");
    out
}

/// Makes a folder that was not there: `parent/name`, or with a number
/// after the name if that is taken.
fn fresh_folder(parent: &Path, name: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(parent)?;
    let mut number = 0u32;
    loop {
        let folder = parent.join(match number {
            0 => name.to_owned(),
            n => format!("{name}-{n}"),
        });
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Writes one photo into `images` and its small picture into `small`,
/// both under a name of `names`.
fn write_picture(
    photo: &Photo,
    copies: &export::Options,
    (images, small): (&Path, &Path),
    names: &mut Names,
) -> Result<Entry, Failure> {
    let dir = photo.path.parent().unwrap_or(Path::new(""));
    let file_name = photo.path.file_name().unwrap_or_default().to_string_lossy();
    let shown = |format: Option<ImageFormat>| format.is_some_and(|format| SHOWN.contains(&format));
    let (bytes, format) = match export::draw(dir, &file_name, copies, shown)? {
        Drawn::Same(format) => (
            std::fs::read(&photo.path)?,
            format.unwrap_or(ImageFormat::Jpeg),
        ),
        Drawn::Jpeg(bytes, _) => (bytes, ImageFormat::Jpeg),
    };
    // Read before anything is written: a picture that cannot be shown
    // small is not put on the pages at all.
    let (_, picture) = decode_oriented(&bytes)?;
    let size = (picture.width(), picture.height());
    let thumbnail = export::opaque(picture.thumbnail(THUMBNAIL, THUMBNAIL));
    let stem = Path::new(&*file_name).file_stem().unwrap_or_default();
    let stem = names.free(&stem.to_string_lossy());
    let entry = Entry {
        name: format!("{stem}.{}", extension(format, &file_name)),
        small: format!("{stem}.jpg"),
        caption: photo.caption.clone().filter(|c| !c.trim().is_empty()),
        size,
    };
    let large = images.join(&entry.name);
    std::fs::write(&large, &bytes)?;
    let written = std::fs::File::create(small.join(&entry.small))
        .map_err(Failure::from)
        .and_then(|file| {
            let file = io::BufWriter::new(file);
            Ok(JpegEncoder::new_with_quality(file, THUMBNAIL_QUALITY).encode_image(&thumbnail)?)
        });
    if let Err(failure) = written {
        let _ = std::fs::remove_file(&large);
        let _ = std::fs::remove_file(small.join(&entry.small));
        return Err(failure);
    }
    Ok(entry)
}

/// Exports the photos, as they look with their edits, as a folder
/// `parent/name` that was not there before: `index.html` (or `index.xml`),
/// the photos in `images` and small pictures of them in `thumbnails`. The
/// photos are drawn as Export Picture to Folder draws them, with the
/// edits their folder's ini lists; one that cannot be exported is left
/// out and told of.
pub fn export(
    photos: &[Photo],
    parent: &Path,
    name: &str,
    options: &Options,
) -> io::Result<Report> {
    let paths: Vec<PathBuf> = photos.iter().map(|photo| photo.path.clone()).collect();
    if let Some(inside) = in_own_folder(&paths, &parent.join(name)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is in the folder to export to", inside.display()),
        ));
    }
    let folder = fresh_folder(parent, name)?;
    let (images, small) = (folder.join(IMAGES), folder.join(THUMBNAILS));
    std::fs::create_dir(&images)?;
    std::fs::create_dir(&small)?;
    let copies = export::Options {
        size: options.size,
        quality: Quality::Automatic,
        watermark: None,
    };
    let mut names = Names::default();
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    for photo in photos {
        match write_picture(photo, &copies, (&images, &small), &mut names) {
            Ok(entry) => entries.push(entry),
            Err(failure) => skipped.push((photo.path.clone(), failure)),
        }
    }
    let index = if options.template == Template::Xml {
        let index = folder.join("index.xml");
        std::fs::write(&index, xml(&entries, options))?;
        index
    } else {
        if options.template.two_pages() {
            for number in 0..entries.len() {
                let page = target_page(&entries, number, options);
                std::fs::write(folder.join(target(number)), page)?;
            }
        }
        let index = folder.join("index.html");
        std::fs::write(&index, index_page(&entries, options))?;
        index
    };
    Ok(Report {
        folder,
        index,
        exported: entries.len(),
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;
    use crate::render::Edits;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("mosaic-web-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("photos")).unwrap();
            TempDir(dir)
        }

        fn photo(&self, name: &str, caption: Option<&str>) -> Photo {
            let path = self.0.join("photos").join(name);
            RgbImage::from_pixel(800, 600, Rgb([200, 120, 40]))
                .save(&path)
                .unwrap();
            Photo {
                path,
                edits: Edits::default(),
                caption: caption.map(str::to_owned),
            }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn listing(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn two_pages_link_the_small_pictures_to_the_photos() {
        let tmp = TempDir::new("two");
        let photos = vec![
            tmp.photo(
                "platja.jpg",
                Some("A la platja <amb> la \"Maria\" & en Pau"),
            ),
            tmp.photo("el port.jpg", None),
            tmp.photo("nit.png", None),
        ];
        std::fs::write(
            tmp.0.join("photos/.picasa.ini"),
            "[el port.jpg]\r\nrotate=rotate(1)\r\n[nit.png]\r\nfilters=autolight=1;\r\n",
        )
        .unwrap();
        let options = Options {
            size: Size::LongestSide(320),
            title: "Estiu & tardor".to_owned(),
            template: Template::TwoPageBlack,
        };
        let report = export(&photos, &tmp.0.join("out"), "Estiu", &options).unwrap();
        let folder = tmp.0.join("out/Estiu");
        assert_eq!(report.folder, folder);
        assert_eq!(report.index, folder.join("index.html"));
        assert_eq!(report.exported, 2);
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(
            listing(&folder),
            [
                "images",
                "index.html",
                "target0.html",
                "target1.html",
                "thumbnails"
            ]
        );
        assert_eq!(
            listing(&folder.join("images")),
            ["el port.jpg", "platja.jpg"]
        );
        assert_eq!(
            listing(&folder.join("thumbnails")),
            ["el port.jpg", "platja.jpg"]
        );
        // At the size asked for, with the edits; and small.
        let turned = image::open(folder.join("images/el port.jpg")).unwrap();
        assert_eq!((turned.width(), turned.height()), (240, 320));
        let small = image::open(folder.join("thumbnails/platja.jpg")).unwrap();
        assert_eq!((small.width(), small.height()), (160, 120));

        let index = std::fs::read_to_string(&report.index).unwrap();
        assert!(
            index.contains("<title>Estiu &amp; tardor</title>"),
            "{index}"
        );
        assert!(index.contains("background: #000000"), "{index}");
        assert!(
            index.contains("<a href=\"target1.html\"><img src=\"thumbnails/el%20port.jpg\""),
            "{index}"
        );
        // Nothing is asked of any other computer.
        assert!(
            !index.contains("http") && !index.contains("<script"),
            "{index}"
        );
        let first = std::fs::read_to_string(folder.join("target0.html")).unwrap();
        assert!(first.contains("<img src=\"images/platja.jpg\" width=\"320\" height=\"240\""));
        assert!(
            first.contains("<p>A la platja &lt;amb&gt; la &quot;Maria&quot; &amp; en Pau</p>"),
            "{first}"
        );
        assert!(first.contains("href=\"target1.html\"") && !first.contains("&laquo;"));
        let last = std::fs::read_to_string(folder.join("target1.html")).unwrap();
        assert!(last.contains("href=\"target0.html\"") && !last.contains("&raquo;"));

        // A second export does not go into the first.
        let again = export(&photos[..1], &tmp.0.join("out"), "Estiu", &options).unwrap();
        assert_eq!(again.folder, tmp.0.join("out/Estiu-1"));
        // And none goes into the folder the photos are in.
        let own = export(&photos, &tmp.0, "photos", &options);
        assert_eq!(own.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(listing(&tmp.0.join("photos")).len(), 4);
    }

    #[test]
    fn one_page_holds_everything_and_xml_only_lists() {
        let tmp = TempDir::new("one");
        let photos = vec![
            tmp.photo("a.jpg", Some("Primera")),
            tmp.photo("b.jpg", None),
        ];
        let mut options = Options {
            size: Size::Original,
            title: "Varis".to_owned(),
            template: Template::OnePageWhite,
        };
        let report = export(&photos, &tmp.0.join("out"), "Varis", &options).unwrap();
        assert_eq!(
            listing(&report.folder),
            ["images", "index.html", "thumbnails"]
        );
        let index = std::fs::read_to_string(&report.index).unwrap();
        assert!(index.contains("<a href=\"#picture1\"><img src=\"thumbnails/b.jpg\""));
        assert!(index.contains("<div class=\"picture\" id=\"picture1\">"));
        assert!(index.contains("<img src=\"images/a.jpg\" width=\"800\" height=\"600\""));
        assert!(index.contains("background: #ffffff"));
        // Not resized and not edited, the photo is copied as it is.
        assert_eq!(
            std::fs::read(report.folder.join("images/a.jpg")).unwrap(),
            std::fs::read(&photos[0].path).unwrap()
        );

        options.template = Template::Xml;
        let report = export(&photos, &tmp.0.join("out"), "Llista", &options).unwrap();
        assert_eq!(
            listing(&report.folder),
            ["images", "index.xml", "thumbnails"]
        );
        let list = std::fs::read_to_string(&report.index).unwrap();
        assert!(list.contains("<albumName>Varis</albumName>\n<albumItemCount>2</albumItemCount>"));
        assert!(list.contains(
            "<image>\n<itemName>a.jpg</itemName>\n<itemCaption>Primera</itemCaption>\n\
             <itemWidth>800</itemWidth>\n<itemHeight>600</itemHeight>\n\
             <itemLargeImage>images/a.jpg</itemLargeImage>\n\
             <itemThumbnailImage>thumbnails/a.jpg</itemThumbnailImage>\n</image>"
        ));
    }

    /// What a file's contents say it is.
    fn holds(path: &Path) -> ImageFormat {
        let reader = image::ImageReader::open(path).unwrap();
        reader.with_guessed_format().unwrap().format().unwrap()
    }

    #[test]
    fn every_picture_is_one_a_browser_shows_under_a_name_that_says_so() {
        let tmp = TempDir::new("formats");
        // `save` writes what the name ends in: a TIFF and a BMP, which
        // no browser shows, and a PNG and a JPEG of one name.
        let mut photos: Vec<Photo> = ["a.png", "a.jpg", "B.JPG", "escanejat.tif", "antic.bmp"]
            .into_iter()
            .map(|name| tmp.photo(name, None))
            .collect();
        // A JPEG that was given a PNG's name, and a PNG that is turned.
        let mislabelled = tmp.0.join("photos/mal dit.png");
        std::fs::copy(&photos[1].path, &mislabelled).unwrap();
        photos.push(Photo {
            path: mislabelled,
            edits: Edits::default(),
            caption: None,
        });
        photos.push(tmp.photo("girat.png", None));
        std::fs::write(
            tmp.0.join("photos/.picasa.ini"),
            "[girat.png]\r\nrotate=rotate(1)\r\n",
        )
        .unwrap();
        let mut options = Options {
            size: Size::Original,
            title: "Formats".to_owned(),
            template: Template::Xml,
        };
        let report = export(&photos, &tmp.0.join("out"), "Formats", &options).unwrap();
        assert_eq!(report.exported, 7);
        assert_eq!(report.skipped.len(), 0);
        let images = report.folder.join("images");
        let small = report.folder.join("thumbnails");
        let expected = [
            ("a.png", ImageFormat::Png, "a.jpg"),
            ("a-1.jpg", ImageFormat::Jpeg, "a-1.jpg"),
            ("B.JPG", ImageFormat::Jpeg, "B.jpg"),
            ("escanejat.jpg", ImageFormat::Jpeg, "escanejat.jpg"),
            ("antic.jpg", ImageFormat::Jpeg, "antic.jpg"),
            ("mal dit.jpg", ImageFormat::Jpeg, "mal dit.jpg"),
            ("girat.jpg", ImageFormat::Jpeg, "girat.jpg"),
        ];
        let mut large: Vec<&str> = expected.iter().map(|(name, _, _)| *name).collect();
        large.sort_unstable();
        assert_eq!(listing(&images), large);
        let mut thumbnails: Vec<&str> = expected.iter().map(|(_, _, name)| *name).collect();
        thumbnails.sort_unstable();
        assert_eq!(listing(&small), thumbnails);
        let list = std::fs::read_to_string(&report.index).unwrap();
        for (name, format, thumbnail) in expected {
            assert_eq!(holds(&images.join(name)), format, "{name}");
            assert_eq!(holds(&small.join(thumbnail)), ImageFormat::Jpeg, "{name}");
            // The list names the files that are there.
            assert!(
                list.contains(&format!(
                    "<itemName>{name}</itemName>\n<itemCaption></itemCaption>\n"
                )),
                "{name}: {list}"
            );
            assert!(
                list.contains(&format!(
                    "<itemLargeImage>images/{name}</itemLargeImage>\n\
                     <itemThumbnailImage>thumbnails/{thumbnail}</itemThumbnailImage>"
                )),
                "{name}: {list}"
            );
        }
        // What a browser shows and nothing changes is the photo's own
        // file; the others say what they came from in nothing but name.
        let same = |name: &str, photo: &Photo| {
            std::fs::read(images.join(name)).unwrap() == std::fs::read(&photo.path).unwrap()
        };
        assert!(same("a.png", &photos[0]) && same("a-1.jpg", &photos[1]));
        assert!(same("mal dit.jpg", &photos[5]));
        let turned = image::open(images.join("girat.jpg")).unwrap();
        assert_eq!((turned.width(), turned.height()), (600, 800));
        let turned = image::open(small.join("girat.jpg")).unwrap();
        assert_eq!((turned.width(), turned.height()), (120, 160));

        // The pages lead from each small picture to its own photo.
        options.template = Template::TwoPageGrey;
        options.size = Size::LongestSide(320);
        let report = export(&photos, &tmp.0.join("out"), "Pagines", &options).unwrap();
        assert_eq!(report.exported, 7);
        // Made smaller, the PNG is a JPEG too, and still not the JPEG
        // of the same name.
        let images = report.folder.join("images");
        assert_eq!(holds(&images.join("a.jpg")), ImageFormat::Jpeg);
        assert_eq!(holds(&images.join("a-1.jpg")), ImageFormat::Jpeg);
        assert_eq!(listing(&images).len(), 7);
        let index = std::fs::read_to_string(&report.index).unwrap();
        assert!(
            index.contains("<a href=\"target2.html\"><img src=\"thumbnails/B.jpg\""),
            "{index}"
        );
        let third = std::fs::read_to_string(report.folder.join("target2.html")).unwrap();
        assert!(third.contains("<img src=\"images/B.JPG\""), "{third}");
        for name in listing(&report.folder.join("thumbnails")) {
            assert!(index.contains(&link(THUMBNAILS, &name)), "{name}: {index}");
        }

        // Capitals alone do not make two names, where the pages may be
        // copied to.
        let mut names = Names::default();
        assert_eq!(
            [names.free("Mar"), names.free("mar"), names.free("mar-1")],
            ["Mar", "mar-1", "mar-1-1"]
        );
    }
}
