//! Picasa's Print: photos laid out on sheets of paper at the usual print
//! sizes, several to a sheet where they fit, or small as a contact sheet.
//!
//! The sheets are written as a PDF, which every system can print, and the
//! same layout is drawn small for the preview. Handing the PDF to a
//! printer is at the end of this file.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{ImageResult, Rgb, RgbImage};
use tiny_skia::{FillRule, Paint, Pixmap, Transform};

use crate::export::opaque;
use crate::pdf;
use crate::render::{Edits, Working, load_oriented};

/// Points, of which PDF and printers count 72 to the inch.
const INCH: f32 = 72.0;
/// Pixels per inch beyond which paper shows no more detail.
const PRINT_DPI: f32 = 300.0;
const JPEG_QUALITY: u8 = 92;
/// The line under a picture: the room it takes and how tall its text is.
const LABEL_ROOM: f32 = 13.0;
const LABEL_TEXT: f32 = 9.0;
/// Around a full page picture, which no printer prints to the very edge.
const PAGE_MARGIN: f32 = 0.25 * INCH;
const SHEET_MARGIN: f32 = 0.5 * INCH;
const SHEET_GAP: f32 = 6.0;
const SHEET_COLUMNS: usize = 5;
const SHEET_ROWS: usize = 6;
/// The heading of a contact sheet.
const TITLE_ROOM: f32 = 24.0;
const TITLE_TEXT: f32 = 13.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paper {
    #[default]
    A4,
    Letter,
}

impl Paper {
    /// Width and height in points.
    #[must_use]
    pub fn size(self) -> (f32, f32) {
        match self {
            Paper::A4 => (595.28, 841.89),
            Paper::Letter => (612.0, 792.0),
        }
    }
}

/// Picasa's print layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    Wallet,
    ThreeByFive,
    #[default]
    FourBySix,
    FiveBySeven,
    EightByTen,
    FullPage,
    ContactSheet,
}

impl Layout {
    pub const ALL: [Layout; 7] = [
        Layout::Wallet,
        Layout::ThreeByFive,
        Layout::FourBySix,
        Layout::FiveBySeven,
        Layout::EightByTen,
        Layout::FullPage,
        Layout::ContactSheet,
    ];

    /// The size of one print in inches, for the layouts that have one.
    fn inches(self) -> Option<(f32, f32)> {
        match self {
            Layout::Wallet => Some((2.5, 3.5)),
            Layout::ThreeByFive => Some((3.5, 5.0)),
            Layout::FourBySix => Some((4.0, 6.0)),
            Layout::FiveBySeven => Some((5.0, 7.0)),
            Layout::EightByTen => Some((8.0, 10.0)),
            Layout::FullPage | Layout::ContactSheet => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// The whole picture, with paper left blank where its shape differs.
    #[default]
    Shrink,
    /// The whole print covered, losing the picture's edges.
    Crop,
}

/// What is written under each picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Label {
    #[default]
    None,
    Caption,
    FileName,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub paper: Paper,
    pub layout: Layout,
    pub fit: Fit,
    pub label: Label,
    /// How many prints of each picture.
    pub copies: u16,
    /// Written at the top of a contact sheet: what the pictures are of.
    pub title: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            paper: Paper::default(),
            layout: Layout::default(),
            fit: Fit::default(),
            label: Label::default(),
            copies: 1,
            title: None,
        }
    }
}

impl Options {
    /// A contact sheet is for seeing what there is: whole pictures.
    fn fit(&self) -> Fit {
        if self.layout == Layout::ContactSheet {
            Fit::Shrink
        } else {
            self.fit
        }
    }

    fn title(&self) -> Option<&str> {
        let title = self.title.as_deref().map(str::trim)?;
        (self.layout == Layout::ContactSheet && !title.is_empty()).then_some(title)
    }
}

/// A photo to print.
#[derive(Debug, Clone, PartialEq)]
pub struct Photo {
    pub path: PathBuf,
    pub edits: Edits,
    pub caption: Option<String>,
}

impl Photo {
    fn label(&self, label: Label) -> Option<String> {
        let text = match label {
            Label::None => return None,
            Label::Caption => self.caption.clone()?,
            Label::FileName => self.path.file_name()?.to_string_lossy().into_owned(),
        };
        Some(text.trim().to_owned()).filter(|text| !text.is_empty())
    }
}

/// A rectangle on the page, in points from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Where the prints of one sheet go: all the same size, spread evenly.
#[must_use]
pub fn cells(paper: Paper, layout: Layout, titled: bool) -> Vec<Rect> {
    let (page_width, page_height) = paper.size();
    let grid = |columns: usize, rows: usize, width: f32, height: f32| {
        #[expect(clippy::cast_precision_loss, reason = "a handful of prints")]
        let (across, down) = (columns as f32, rows as f32);
        let gap_x = (page_width - across * width) / (across + 1.0);
        let gap_y = (page_height - down * height) / (down + 1.0);
        let cell = move |index: usize| {
            #[expect(clippy::cast_precision_loss, reason = "a handful of prints")]
            let (column, row) = ((index % columns) as f32, (index / columns) as f32);
            Rect {
                x: gap_x + column * (width + gap_x),
                y: gap_y + row * (height + gap_y),
                width,
                height,
            }
        };
        (
            (0..columns * rows).map(cell).collect::<Vec<_>>(),
            gap_x.min(gap_y),
        )
    };
    match layout.inches() {
        Some((width, height)) => {
            let (width, height) = (width * INCH, height * INCH);
            // Upright or on its side, whichever way more prints fit; if
            // as many do, the way that leaves them further from the edge.
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "how many prints fit on a page"
            )]
            let fitting = |width: f32, height: f32| {
                let columns = (page_width / width).floor() as usize;
                let rows = (page_height / height).floor() as usize;
                grid(columns, rows, width, height)
            };
            let (upright, upright_gap) = fitting(width, height);
            let (sideways, sideways_gap) = fitting(height, width);
            if sideways.len() > upright.len()
                || (sideways.len() == upright.len() && sideways_gap > upright_gap)
            {
                sideways
            } else {
                upright
            }
        }
        None if layout == Layout::FullPage => vec![Rect {
            x: PAGE_MARGIN,
            y: PAGE_MARGIN,
            width: page_width - 2.0 * PAGE_MARGIN,
            height: page_height - 2.0 * PAGE_MARGIN,
        }],
        None => {
            let top = SHEET_MARGIN + if titled { TITLE_ROOM } else { 0.0 };
            #[expect(clippy::cast_precision_loss, reason = "a handful of prints")]
            let (across, down) = (SHEET_COLUMNS as f32, SHEET_ROWS as f32);
            let width = (page_width - 2.0 * SHEET_MARGIN - (across - 1.0) * SHEET_GAP) / across;
            let height = (page_height - top - SHEET_MARGIN - (down - 1.0) * SHEET_GAP) / down;
            let cell = |index: usize| {
                #[expect(clippy::cast_precision_loss, reason = "a handful of prints")]
                let (column, row) = (
                    (index % SHEET_COLUMNS) as f32,
                    (index / SHEET_COLUMNS) as f32,
                );
                Rect {
                    x: SHEET_MARGIN + column * (width + SHEET_GAP),
                    y: top + row * (height + SHEET_GAP),
                    width,
                    height,
                }
            };
            (0..SHEET_COLUMNS * SHEET_ROWS).map(cell).collect()
        }
    }
}

/// One print: which photo, and the part of the page that is its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub photo: usize,
    pub cell: Rect,
}

/// The sheets that `photos` photos take, each with its prints. The copies
/// of a picture follow each other, as in Picasa.
#[must_use]
pub fn pages(photos: usize, options: &Options) -> Vec<Vec<Slot>> {
    let cells = cells(options.paper, options.layout, options.title().is_some());
    let copies = usize::from(options.copies.max(1));
    let prints: Vec<usize> = (0..photos)
        .flat_map(|photo| std::iter::repeat_n(photo, copies))
        .collect();
    prints
        .chunks(cells.len().max(1))
        .map(|sheet| {
            let slots = sheet.iter().zip(&cells);
            slots.map(|(&photo, &cell)| Slot { photo, cell }).collect()
        })
        .collect()
}

/// How a picture goes into its print.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Turned a quarter, because the print is the other way up than the
    /// picture and would otherwise be mostly blank, or mostly cut away.
    pub turned: bool,
    /// The part that is printed, in pixels of the picture once turned:
    /// left, top, width, height.
    pub crop: (u32, u32, u32, u32),
    /// Where on the page it is printed.
    pub rect: Rect,
}

/// Places a picture of `size` pixels in `area`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixel sizes, kept inside the picture"
)]
pub fn place(size: (u32, u32), area: Rect, fit: Fit, may_turn: bool) -> Placement {
    let lying = |width: f32, height: f32| width > height;
    let turned = may_turn
        && size.0 != size.1
        && (area.width - area.height).abs() > f32::EPSILON
        && lying(size.0 as f32, size.1 as f32) != lying(area.width, area.height);
    let (width, height) = if turned { (size.1, size.0) } else { size };
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    match fit {
        Fit::Shrink => {
            let scale = (area.width / w).min(area.height / h);
            let (shown_width, shown_height) = (w * scale, h * scale);
            Placement {
                turned,
                crop: (0, 0, width, height),
                rect: Rect {
                    x: area.x + (area.width - shown_width) / 2.0,
                    y: area.y + (area.height - shown_height) / 2.0,
                    width: shown_width,
                    height: shown_height,
                },
            }
        }
        Fit::Crop => {
            let shape = area.width / area.height;
            let (kept_width, kept_height) = if w / h > shape {
                (((h * shape).round() as u32).clamp(1, width.max(1)), height)
            } else {
                (width, ((w / shape).round() as u32).clamp(1, height.max(1)))
            };
            Placement {
                turned,
                crop: (
                    (width - kept_width) / 2,
                    (height - kept_height) / 2,
                    kept_width,
                    kept_height,
                ),
                rect: area,
            }
        }
    }
}

/// The part of a print the picture has, above the line of text if any.
fn picture_area(cell: Rect, labelled: bool) -> Rect {
    Rect {
        height: cell.height - if labelled { LABEL_ROOM } else { 0.0 },
        ..cell
    }
}

/// The picture as it is printed in `area`: turned and cut as placed, and
/// no larger than `pixels_per_point` asks for.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "pixel sizes"
)]
fn printed(img: &RgbImage, placement: &Placement, pixels_per_point: f32) -> RgbImage {
    let turned;
    let img = if placement.turned {
        turned = imageops::rotate90(img);
        &turned
    } else {
        img
    };
    let (x, y, width, height) = placement.crop;
    let cut = imageops::crop_imm(img, x, y, width, height);
    let wanted_width = ((placement.rect.width * pixels_per_point).round() as u32).max(1);
    let wanted_height = ((placement.rect.height * pixels_per_point).round() as u32).max(1);
    if wanted_width < width {
        imageops::resize(&*cut, wanted_width, wanted_height, FilterType::CatmullRom)
    } else {
        cut.to_image()
    }
}

/// The outline of `text`, shortened until it is no wider than `room`,
/// and its width.
pub(crate) fn fitted(text: &str, height: f32, room: f32) -> Option<(tiny_skia::Path, f32)> {
    let mut shown: Vec<char> = text.chars().take(200).collect();
    let mut cut = false;
    loop {
        let mut line: String = shown.iter().collect();
        if cut {
            line = format!("{}…", line.trim_end());
        }
        let (path, width) = crate::text::line(&line, height)?;
        if width <= room || shown.len() <= 1 {
            return Some((path, width));
        }
        // Proportionally at first, then a letter at a time.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss,
            reason = "a number of letters"
        )]
        let keep = ((shown.len() as f32 * room / width) as usize).min(shown.len() - 1);
        shown.truncate(keep.max(1));
        cut = true;
    }
}

/// The lines of text of a sheet: the outline of each, and where its top
/// left corner goes.
fn texts(slots: &[Slot], photos: &[Photo], options: &Options) -> Vec<(tiny_skia::Path, f32, f32)> {
    let mut lines = Vec::new();
    if let Some(title) = options.title() {
        let room = options.paper.size().0 - 2.0 * SHEET_MARGIN;
        if let Some((path, _)) = fitted(title, TITLE_TEXT, room) {
            lines.push((path, SHEET_MARGIN, SHEET_MARGIN));
        }
    }
    for slot in slots {
        let label = photos.get(slot.photo).and_then(|p| p.label(options.label));
        if let Some(label) = label
            && let Some((path, width)) = fitted(&label, LABEL_TEXT, slot.cell.width)
        {
            let x = slot.cell.x + (slot.cell.width - width) / 2.0;
            let y = slot.cell.y + slot.cell.height - LABEL_ROOM + (LABEL_ROOM - LABEL_TEXT) / 2.0;
            lines.push((path, x, y));
        }
    }
    lines
}

/// What became of a print job.
#[derive(Debug, Default)]
pub struct Report {
    pub pages: usize,
    /// Photos that could not be read, whose prints are left blank.
    pub failed: Vec<(PathBuf, String)>,
}

/// Writes the sheets as a PDF, each picture as a JPEG with as many pixels
/// as its print can show. The photos must not have edits that cannot be
/// drawn: see [`Edits::unsupported`].
pub fn write_pdf(photos: &[Photo], options: &Options, out: impl Write) -> io::Result<Report> {
    let (page_width, page_height) = options.paper.size();
    let labelled = options.label != Label::None;
    let may_turn = options.layout != Layout::ContactSheet;
    let mut writer = pdf::Writer::new(out)?;
    let mut report = Report::default();
    // By photo, once it has been read: the object its picture is, and
    // where in its cell it goes. Every print of a photo is the same.
    let mut drawn: Vec<Option<Option<(u32, Rect)>>> = vec![None; photos.len()];
    for slots in pages(photos.len(), options) {
        let mut content = pdf::Content::default();
        for slot in &slots {
            let photo = &photos[slot.photo];
            let cell = slot.cell;
            if drawn[slot.photo].is_none() {
                let area = picture_area(cell, labelled);
                let encoded = load_oriented(&photo.path).and_then(|img| {
                    let img = opaque(photo.edits.apply(img));
                    let placement = place(img.dimensions(), area, options.fit(), may_turn);
                    let picture = printed(&img, &placement, PRINT_DPI / INCH);
                    drop(img);
                    let mut jpeg = Vec::new();
                    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
                        .encode_image(&picture)?;
                    Ok((jpeg, picture.dimensions(), placement.rect))
                });
                drawn[slot.photo] = Some(match encoded {
                    Ok((jpeg, (width, height), rect)) => {
                        let within = Rect {
                            x: rect.x - cell.x,
                            y: rect.y - cell.y,
                            ..rect
                        };
                        Some((writer.image(&jpeg, width, height)?, within))
                    }
                    Err(e) => {
                        report.failed.push((photo.path.clone(), e.to_string()));
                        None
                    }
                });
            }
            if let Some(Some((image, within))) = drawn[slot.photo] {
                // PDF counts upwards from the bottom of the page.
                let bottom = page_height - (cell.y + within.y + within.height);
                content.image(
                    image,
                    cell.x + within.x,
                    bottom,
                    within.width,
                    within.height,
                );
            }
        }
        for (path, x, y) in texts(&slots, photos, options) {
            content.fill(&path, |px, py| (x + px, page_height - y - py));
        }
        writer.page(page_width, page_height, &content)?;
    }
    report.pages = writer.finish()?;
    Ok(report)
}

/// A photo with its edits, small, to lay the preview out with.
pub fn proof(photo: &Photo, max_edge: u32) -> ImageResult<RgbImage> {
    let working = Working::load(&photo.path, max_edge)?;
    Ok(opaque(working.render(&photo.edits)))
}

/// Draws sheet number `page` (from 0) as it will print, `width` pixels
/// wide, from the [`proof`]s of the photos on it. A photo without one
/// leaves its print blank. `None` if there is no such sheet.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixel positions on the page"
)]
pub fn preview(
    photos: &[Photo],
    proofs: &[Option<Arc<RgbImage>>],
    options: &Options,
    page: usize,
    width: u32,
) -> Option<RgbImage> {
    let slots = pages(photos.len(), options).into_iter().nth(page)?;
    let (page_width, page_height) = options.paper.size();
    let scale = width as f32 / page_width;
    let height = (page_height * scale).round() as u32;
    let mut sheet = RgbImage::from_pixel(width, height, Rgb([255; 3]));
    let labelled = options.label != Label::None;
    let may_turn = options.layout != Layout::ContactSheet;
    for slot in &slots {
        let Some(Some(proof)) = proofs.get(slot.photo) else {
            continue;
        };
        let area = picture_area(slot.cell, labelled);
        let placement = place(proof.dimensions(), area, options.fit(), may_turn);
        let wanted = (
            ((placement.rect.width * scale).round() as u32).max(1),
            ((placement.rect.height * scale).round() as u32).max(1),
        );
        let (x, y, w, h) = placement.crop;
        let turned;
        let proof: &RgbImage = if placement.turned {
            turned = imageops::rotate90(&**proof);
            &turned
        } else {
            proof
        };
        let cut = imageops::crop_imm(proof, x, y, w, h);
        let picture = imageops::resize(&*cut, wanted.0, wanted.1, FilterType::Triangle);
        imageops::replace(
            &mut sheet,
            &picture,
            (placement.rect.x * scale).round() as i64,
            (placement.rect.y * scale).round() as i64,
        );
    }
    let lines = texts(&slots, photos, options);
    if let Some(mut layer) = Pixmap::new(width, height).filter(|_| !lines.is_empty()) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(0, 0, 0, 255);
        paint.anti_alias = true;
        for (path, x, y) in lines {
            let placed = Transform::from_translate(x, y).post_scale(scale, scale);
            layer.fill_path(&path, &paint, FillRule::Winding, placed, None);
        }
        for (pixel, ink) in sheet.pixels_mut().zip(layer.pixels()) {
            let keep = 255 - u32::from(ink.alpha());
            pixel.0 = pixel.0.map(|value| (u32::from(value) * keep / 255) as u8);
        }
    }
    Some(sheet)
}

/// The printers that can be sent to, and the one used when none is named.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Printers {
    pub names: Vec<String>,
    pub default: Option<String>,
}

fn parse_printers(listed: &str, default: &str) -> Printers {
    let names: Vec<String> = listed
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect();
    // "system default destination: name", or a sentence with no colon
    // when there is none.
    let default = default
        .lines()
        .next()
        .and_then(|line| line.rsplit_once(": "))
        .map(|(_, name)| name.trim().to_owned())
        .filter(|name| names.contains(name));
    Printers { names, default }
}

/// What `lp` is told: the sheet is already laid out for the paper, so
/// the print system must not scale it to what the printer can reach.
fn lp_arguments(pdf: &Path, printer: &str, paper: Paper, title: &str) -> Vec<std::ffi::OsString> {
    let media = match paper {
        Paper::A4 => "media=A4",
        Paper::Letter => "media=Letter",
    };
    let mut arguments: Vec<std::ffi::OsString> = [
        "-d",
        printer,
        "-t",
        title,
        "-o",
        media,
        "-o",
        "print-scaling=none",
        "--",
    ]
    .map(Into::into)
    .to_vec();
    arguments.push(pdf.into());
    arguments
}

/// The print queues of CUPS, which is what prints on Linux and macOS.
/// Empty where there is no CUPS, as on Windows, or it knows no printer.
#[must_use]
pub fn printers() -> Printers {
    if !cfg!(unix) {
        return Printers::default();
    }
    let ask = |arguments: &[&str]| {
        std::process::Command::new("lpstat")
            .args(arguments)
            // The answers are read, so they must not be translated.
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let Some(listed) = ask(&["-e"]).or_else(|| ask(&["-a"])) else {
        return Printers::default();
    };
    parse_printers(&listed, &ask(&["-d"]).unwrap_or_default())
}

/// Sends a PDF made by [`write_pdf`] to a printer of [`printers`].
pub fn send(pdf: &Path, printer: &str, paper: Paper, title: &str) -> io::Result<()> {
    if !cfg!(unix) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no print system to send to",
        ));
    }
    let output = std::process::Command::new("lp")
        .args(lp_arguments(pdf, printer, paper, title))
        .stdin(std::process::Stdio::null())
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::check::Read;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("mosaic-print-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A photo lying down: red on the left, blue on the right, with a
    /// green band along the top.
    fn photo(dir: &Path, name: &str, width: u32, height: u32) -> Photo {
        let path = dir.join(name);
        RgbImage::from_fn(width, height, |x, y| {
            if y < height / 5 {
                Rgb([20, 200, 20])
            } else if x < width / 2 {
                Rgb([220, 20, 20])
            } else {
                Rgb([20, 20, 220])
            }
        })
        .save(&path)
        .unwrap();
        Photo {
            path,
            edits: Edits::default(),
            caption: None,
        }
    }

    fn options(layout: Layout) -> Options {
        Options {
            layout,
            ..Options::default()
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn as_many_prints_to_a_sheet_as_fit() {
        for paper in [Paper::A4, Paper::Letter] {
            let (page_width, page_height) = paper.size();
            for (layout, count, size) in [
                (Layout::Wallet, 9, (2.5, 3.5)),
                (Layout::ThreeByFive, 4, (3.5, 5.0)),
                (Layout::FourBySix, 2, (6.0, 4.0)),
                (Layout::FiveBySeven, 2, (7.0, 5.0)),
                (Layout::EightByTen, 1, (8.0, 10.0)),
            ] {
                let cells = cells(paper, layout, false);
                assert_eq!(cells.len(), count, "{layout:?} on {paper:?}");
                for (index, cell) in cells.iter().enumerate() {
                    // The size the layout is named for, to the point.
                    assert!(close(cell.width, size.0 * 72.0), "{layout:?} {cell:?}");
                    assert!(close(cell.height, size.1 * 72.0), "{layout:?} {cell:?}");
                    assert!(cell.x >= 0.0 && cell.x + cell.width <= page_width);
                    assert!(cell.y >= 0.0 && cell.y + cell.height <= page_height);
                    for other in &cells[..index] {
                        let apart = other.x + other.width <= cell.x + 0.01
                            || other.y + other.height <= cell.y + 0.01;
                        assert!(apart, "{layout:?}: {other:?} and {cell:?}");
                    }
                }
            }
            assert_eq!(cells(paper, Layout::FullPage, false).len(), 1);
            let sheet = cells(paper, Layout::ContactSheet, true);
            assert_eq!(sheet.len(), 30);
            // The heading has room above the first row.
            assert!(sheet[0].y > cells(paper, Layout::ContactSheet, false)[0].y + 20.0);
        }
    }

    #[test]
    fn copies_follow_each_other_over_the_sheets() {
        let laid = pages(
            3,
            &Options {
                copies: 3,
                ..options(Layout::ThreeByFive)
            },
        );
        let order: Vec<Vec<usize>> = laid
            .iter()
            .map(|sheet| sheet.iter().map(|slot| slot.photo).collect())
            .collect();
        assert_eq!(order, [vec![0, 0, 0, 1], vec![1, 1, 2, 2], vec![2]]);
        assert_eq!(pages(0, &options(Layout::Wallet)).len(), 0);
        assert_eq!(pages(31, &options(Layout::ContactSheet)).len(), 2);
        assert_eq!(pages(5, &options(Layout::FullPage)).len(), 5);
    }

    #[test]
    fn a_picture_is_shrunk_or_cropped_to_its_print() {
        let area = Rect {
            x: 10.0,
            y: 20.0,
            width: 400.0,
            height: 200.0,
        };
        // Shrunk: all of it, in the middle, with paper left at the sides.
        let whole = place((300, 200), area, Fit::Shrink, true);
        assert!(!whole.turned);
        assert_eq!(whole.crop, (0, 0, 300, 200));
        assert!(close(whole.rect.width, 300.0) && close(whole.rect.height, 200.0));
        assert!(close(whole.rect.x, 60.0) && close(whole.rect.y, 20.0));

        // Cropped: all of the print, losing the top and the bottom.
        let covering = place((300, 200), area, Fit::Crop, true);
        assert_eq!(covering.rect, area);
        assert_eq!(covering.crop, (0, 25, 300, 150));

        // A picture standing up is laid down for a print that lies.
        let turned = place((200, 300), area, Fit::Crop, true);
        assert!(turned.turned);
        assert_eq!(turned.crop, (0, 25, 300, 150));
        // But never on a contact sheet, where it would have to be read
        // sideways.
        let upright = place((200, 300), area, Fit::Shrink, false);
        assert!(!upright.turned);
        assert!(close(upright.rect.height, 200.0) && close(upright.rect.width, 133.333_33));
        assert!(!place((200, 200), area, Fit::Shrink, true).turned);
    }

    #[test]
    fn the_pdf_holds_the_sheets() {
        let tmp = TempDir::new("pdf");
        let mut photos = vec![
            photo(&tmp.0, "a.jpg", 600, 400),
            photo(&tmp.0, "b.jpg", 400, 600),
            photo(&tmp.0, "c.jpg", 600, 400),
        ];
        photos[1].edits.rotation = 1;
        photos[0].caption = Some("Un títol".to_owned());
        let options = Options {
            fit: Fit::Crop,
            copies: 2,
            ..options(Layout::FourBySix)
        };
        let mut bytes = Vec::new();
        let report = write_pdf(&photos, &options, &mut bytes).unwrap();
        assert_eq!(report.pages, 3);
        assert_eq!(report.failed.len(), 0);

        let pdf = Read::new(&bytes);
        let pages = pdf.pages();
        assert_eq!(pages.len(), 3);
        let first = pdf.page(pages[0]);
        assert!(close(first.size.0, 595.28) && close(first.size.1, 841.89));
        // Both prints of the sheet are of the same photo, held once.
        assert_eq!(first.images.len(), 1);
        assert_eq!(first.content.matches(" Do Q").count(), 2);
        // 6 by 4 inches, so 432 by 288 points, wherever each is put.
        assert_eq!(first.content.matches("q 432.00 0 0 288.00 ").count(), 2);
        // Cropped from 3:2 it is all there, and a small picture is not
        // made larger than it is.
        let (_, size, jpeg) = first.images[0];
        assert_eq!(size, (600, 400));
        let picture = image::load_from_memory(jpeg).unwrap().to_rgb8();
        assert_eq!(picture.dimensions(), size);
        let left = picture.get_pixel(100, 300);
        assert!(left[0] > 180 && left[2] < 80, "{left:?}");

        // The photo turned by its edits is printed as edited.
        let second = pdf.page(pages[1]);
        let picture = image::load_from_memory(second.images[0].2)
            .unwrap()
            .to_rgb8();
        assert_eq!(picture.dimensions(), (600, 400));
        let right = picture.get_pixel(550, 200);
        assert!(right[1] > 150 && right[0] < 80, "the green band: {right:?}");
        // No text was asked for.
        assert!(!first.content.contains(" m\n"));

        // With captions, the picture gives up a line, and the photo that
        // has a caption gets it drawn there.
        let options = Options {
            label: Label::Caption,
            ..options
        };
        let mut labelled = Vec::new();
        write_pdf(&photos, &options, &mut labelled).unwrap();
        let pdf = Read::new(&labelled);
        let pages = pdf.pages();
        let first = pdf.page(pages[0]);
        assert_eq!(first.content.matches("q 432.00 0 0 275.00 ").count(), 2);
        if !crate::text::families().is_empty() {
            assert_eq!(first.content.matches("\nf\n").count(), 2);
            assert!(!pdf.page(pages[2]).content.contains("\nf\n"));
        }
    }

    #[test]
    fn a_print_has_no_more_pixels_than_paper_shows() {
        let tmp = TempDir::new("pixels");
        let photos = vec![
            photo(&tmp.0, "large.jpg", 1500, 1000),
            photo(&tmp.0, "tall.jpg", 1000, 1500),
        ];
        let mut bytes = Vec::new();
        write_pdf(&photos, &options(Layout::Wallet), &mut bytes).unwrap();
        let pdf = Read::new(&bytes);
        let page = pdf.page(pdf.pages()[0]);
        // 2.5 by 3.5 inches at 300 to the inch; the one lying down is
        // turned to stand, and neither fills its print.
        let sizes: Vec<(u32, u32)> = page.images.iter().map(|image| image.1).collect();
        assert_eq!(sizes, [(700, 1050), (700, 1050)]);
        assert_eq!(page.content.matches("q 168.00 0 0 252.00 ").count(), 2);
        let turned = image::load_from_memory(page.images[0].2).unwrap().to_rgb8();
        let band = turned.get_pixel(650, 500);
        assert!(band[1] > 150 && band[0] < 80, "{band:?}");
    }

    #[test]
    fn a_contact_sheet_names_its_pictures() {
        let tmp = TempDir::new("sheet");
        let mut photos: Vec<Photo> = (0..32)
            .map(|n| photo(&tmp.0, &format!("foto_{n:02}.jpg"), 60, 40))
            .collect();
        // One that is not a picture at all.
        std::fs::write(tmp.0.join("broken.jpg"), "not a picture").unwrap();
        photos[1].path = tmp.0.join("broken.jpg");
        let options = Options {
            label: Label::FileName,
            fit: Fit::Crop,
            title: Some("Estiu a la Costa Brava".to_owned()),
            ..options(Layout::ContactSheet)
        };
        let mut bytes = Vec::new();
        let report = write_pdf(&photos, &options, &mut bytes).unwrap();
        assert_eq!(report.pages, 2);
        // It leaves its place blank, and is told of.
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, tmp.0.join("broken.jpg"));
        let pdf = Read::new(&bytes);
        let pages = pdf.pages();
        let first = pdf.page(pages[0]);
        assert_eq!(first.images.len(), 29);
        assert_eq!(pdf.page(pages[1]).images.len(), 2);
        // Whole pictures whatever was asked, and never on their side.
        assert!(first.images.iter().all(|image| image.1 == (60, 40)));
        if !crate::text::families().is_empty() {
            // A name under every print and the heading above them.
            assert_eq!(first.content.matches("\nf\n").count(), 31);
        }

        let proofs: Vec<Option<Arc<RgbImage>>> = photos
            .iter()
            .map(|photo| proof(photo, 64).ok().map(Arc::new))
            .collect();
        assert!(proofs[1].is_none() && proofs[0].is_some());
        let sheet = preview(&photos, &proofs, &options, 0, 300).unwrap();
        assert_eq!(sheet.dimensions(), (300, 424));
        // Where the first print is there is red; where the broken one
        // would be, paper.
        let cells = cells(Paper::A4, Layout::ContactSheet, true);
        let scale = 300.0 / 595.28;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a place on the page"
        )]
        let at = |cell: &Rect, across: f32| {
            let x = (cell.x + cell.width * across) * scale;
            let y = (cell.y + (cell.height - LABEL_ROOM) / 2.0) * scale;
            *sheet.get_pixel(x as u32, y as u32)
        };
        let red = at(&cells[0], 0.25);
        assert!(red[0] > 180 && red[2] < 90, "{red:?}");
        assert_eq!(at(&cells[1], 0.25), Rgb([255; 3]));
        assert!(preview(&photos, &proofs, &options, 2, 300).is_none());
    }

    #[test]
    fn printers_are_read_from_what_cups_says() {
        let listed = "Office_Laser\nPhoto-Inkjet\n";
        let found = parse_printers(listed, "system default destination: Photo-Inkjet\n");
        assert_eq!(found.names, ["Office_Laser", "Photo-Inkjet"]);
        assert_eq!(found.default.as_deref(), Some("Photo-Inkjet"));
        // The older listing, and no default.
        let listed = "Office_Laser accepting requests since Sun Dec  6 11:45:40 2026\n";
        let found = parse_printers(listed, "no system default destination\n");
        assert_eq!(found.names, ["Office_Laser"]);
        assert_eq!(found.default, None);

        let arguments = lp_arguments(
            Path::new("/tmp/a b.pdf"),
            "Office_Laser",
            Paper::Letter,
            "Estiu",
        );
        let arguments: Vec<_> = arguments.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            arguments,
            [
                "-d",
                "Office_Laser",
                "-t",
                "Estiu",
                "-o",
                "media=Letter",
                "-o",
                "print-scaling=none",
                "--",
                "/tmp/a b.pdf"
            ]
        );
    }
}
