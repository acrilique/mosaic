//! Picasa's Make a Poster: a photo cut into sheets, each written as a
//! picture of its own beside the photo, to be printed one to a sheet of
//! paper and put together on a wall.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixel positions, small and never negative where they are cast"
)]

use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::{Rgb, RgbImage, imageops};

use crate::export::{Failure, opaque, write_new};
use crate::print::Photo;
use crate::render::load_oriented;
use crate::save::JPEG_QUALITY;

/// The poster sizes Picasa's list had: how many times the sheet the
/// poster is, in hundredths.
pub const SIZES: [u32; 9] = [200, 300, 400, 500, 600, 700, 800, 900, 1000];

/// How much of a sheet is also on the sheet beside it, when sheets
/// overlap: enough to glue one over the other.
const OVERLAP: f32 = 1.0 / 16.0;

/// The two papers Picasa's dialog offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paper {
    FourBySix,
    #[default]
    Letter,
}

impl Paper {
    /// Shorter and longer side, in inches.
    fn inches(self) -> (f32, f32) {
        match self {
            Paper::FourBySix => (4.0, 6.0),
            Paper::Letter => (8.5, 11.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// One of [`SIZES`]: 200 is a poster two sheets across and two down.
    pub percent: u32,
    pub paper: Paper,
    pub overlap: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            percent: SIZES[0],
            paper: Paper::default(),
            overlap: false,
        }
    }
}

/// One sheet: where it is in the poster, and the part of the picture on
/// it, in pixels of the picture. That part may reach past the picture's
/// edge, where the sheet stays white.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    pub row: u32,
    pub column: u32,
    pub x: i64,
    pub y: i64,
    pub width: u32,
    pub height: u32,
}

/// The sheets of a poster of a picture of `size` pixels, row by row.
///
/// The paper lies the way the picture does. At 100% the picture would
/// just fit one sheet; at 200% it is twice as wide and twice as tall, and
/// so on, less what the sheets overlap by. Only the sheets some of the picture falls on are made, and the
/// picture is in the middle of them.
#[must_use]
pub fn tiles(size: (u32, u32), options: &Options) -> Vec<Tile> {
    let (width, height) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let (short, long) = options.paper.inches();
    let (sheet_width, sheet_height) = if width >= height {
        (long, short)
    } else {
        (short, long)
    };
    let times = options.percent.max(100) as f32 / 100.0;
    let overlap = if options.overlap { OVERLAP } else { 0.0 };
    // Sheets that overlap reach less far: the poster is still as many
    // sheets as its size says, and a little smaller.
    let reach = times - (times - 1.0) * overlap;
    // Pixels of the picture to an inch of paper.
    let density = (width / sheet_width).max(height / sheet_height) / reach;
    let (sheet_width, sheet_height) = (sheet_width * density, sheet_height * density);
    let along = |picture: f32, sheet: f32| {
        let step = sheet * (1.0 - overlap);
        let count = (((picture - sheet * overlap) / step) - 0.01)
            .ceil()
            .max(1.0);
        let covered = step * (count - 1.0) + sheet;
        (count as u32, step, (picture - covered) / 2.0)
    };
    let (columns, step_x, left) = along(width, sheet_width);
    let (rows, step_y, top) = along(height, sheet_height);
    let (tile_width, tile_height) = (
        sheet_width.round().max(1.0) as u32,
        sheet_height.round().max(1.0) as u32,
    );
    (0..rows)
        .flat_map(|row| (0..columns).map(move |column| (row, column)))
        .map(|(row, column)| Tile {
            row,
            column,
            x: (left + step_x * column as f32).round() as i64,
            y: (top + step_y * row as f32).round() as i64,
            width: tile_width,
            height: tile_height,
        })
        .collect()
}

fn cut(picture: &RgbImage, tile: &Tile) -> RgbImage {
    let mut sheet = RgbImage::from_pixel(tile.width, tile.height, Rgb([255; 3]));
    imageops::replace(&mut sheet, picture, -tile.x, -tile.y);
    sheet
}

/// Cuts the photo, as it looks with its edits, into the sheets of a
/// poster, and writes them beside it as `name_poster_row_column.jpg`,
/// counted from 1. Returns the files written, row by row. The photo
/// itself is not touched, and no file already there is replaced.
pub fn make(photo: &Photo, options: &Options) -> Result<Vec<PathBuf>, Failure> {
    if !photo.edits.unsupported.is_empty() {
        return Err(Failure::Unsupported(photo.edits.unsupported.clone()));
    }
    let picture = opaque(photo.edits.apply(load_oriented(&photo.path)?));
    let dir = photo.path.parent().unwrap_or(Path::new(""));
    let stem = photo.path.file_stem().unwrap_or_default().to_string_lossy();
    let mut written = Vec::new();
    for tile in tiles(picture.dimensions(), options) {
        let mut encoded = Vec::new();
        JpegEncoder::new_with_quality(&mut encoded, JPEG_QUALITY)
            .encode_image(&cut(&picture, &tile))?;
        let name = format!("{stem}_poster_{}_{}.jpg", tile.row + 1, tile.column + 1);
        written.push(write_new(dir, &name, &encoded)?);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Edits;

    fn options(percent: u32, paper: Paper, overlap: bool) -> Options {
        Options {
            percent,
            paper,
            overlap,
        }
    }

    #[test]
    fn a_poster_is_as_many_sheets_as_its_size_says() {
        // The shape of the paper, lying down: two by two, three by three.
        let two = tiles((1100, 850), &options(200, Paper::Letter, false));
        assert_eq!(two.len(), 4);
        assert_eq!((two[0].width, two[0].height), (550, 425));
        assert_eq!((two[3].x, two[3].y), (550, 425));
        assert_eq!((two[3].row, two[3].column), (1, 1));
        assert_eq!(
            tiles((1100, 850), &options(300, Paper::Letter, false)).len(),
            9
        );
        // Standing up, the paper stands too.
        let tall = tiles((850, 1100), &options(200, Paper::Letter, false));
        assert_eq!((tall[0].width, tall[0].height), (425, 550));
        // A picture of another shape leaves out the sheets it does not
        // reach, and is in the middle of the others.
        let wide = tiles((1200, 300), &options(400, Paper::FourBySix, false));
        assert_eq!(wide.len(), 8);
        assert_eq!((wide[0].width, wide[0].height), (300, 200));
        assert_eq!((wide[0].x, wide[0].y), (0, -50));
        assert_eq!(wide[7].y, 150);
    }

    #[test]
    fn overlapping_sheets_share_their_edges() {
        let sheets = tiles((1100, 850), &options(200, Paper::Letter, true));
        // Still two by two, each sheet a little more of the picture: a
        // sixteenth of it is on its neighbour too.
        assert_eq!(sheets.len(), 4);
        assert_eq!((sheets[0].width, sheets[0].height), (568, 439));
        let step = sheets[1].x - sheets[0].x;
        assert_eq!(i64::from(sheets[0].width) - step, 36);
        let last = sheets[3];
        assert!(last.x + i64::from(last.width) >= 1100 && sheets[0].x <= 0);
        assert!(last.y + i64::from(last.height) >= 850 && sheets[0].y <= 0);
    }

    #[test]
    fn the_sheets_are_written_beside_the_photo() {
        let dir = std::env::temp_dir().join(format!("mosaic-poster-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mar.png");
        // Red on the left and blue on the right, standing up once turned.
        RgbImage::from_fn(440, 340, |x, _| {
            if x < 220 {
                Rgb([220, 20, 20])
            } else {
                Rgb([20, 20, 220])
            }
        })
        .save(&path)
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut photo = Photo {
            path: path.clone(),
            edits: Edits::default(),
            caption: None,
        };
        let written = make(&photo, &Options::default()).unwrap();
        let names: Vec<_> = written
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "mar_poster_1_1.jpg",
                "mar_poster_1_2.jpg",
                "mar_poster_2_1.jpg",
                "mar_poster_2_2.jpg"
            ]
        );
        let sheet = image::open(&written[1]).unwrap().to_rgb8();
        assert_eq!(sheet.dimensions(), (220, 170));
        let blue = sheet.get_pixel(110, 80);
        assert!(blue[2] > 180 && blue[0] < 80, "{blue:?}");
        assert_eq!(std::fs::read(&path).unwrap(), before);

        // With its edits: turned a quarter, the poster stands up, and a
        // second poster replaces nothing of the first.
        photo.edits.rotation = 1;
        let turned = make(&photo, &Options::default()).unwrap();
        assert!(turned[0].ends_with("mar_poster_1_1-1.jpg"));
        let sheet = image::open(&turned[0]).unwrap().to_rgb8();
        assert_eq!(sheet.dimensions(), (170, 220));
        let red = sheet.get_pixel(80, 110);
        assert!(red[0] > 180 && red[2] < 80, "{red:?}");

        photo.edits.unsupported = vec!["autolight".to_owned()];
        assert!(matches!(
            make(&photo, &Options::default()),
            Err(Failure::Unsupported(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
