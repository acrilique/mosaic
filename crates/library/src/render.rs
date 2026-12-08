//! Only edits listed in a folder's own ini are applied. When Picasa "saves"
//! an edit it rewrites the photo, moves the original to `.picasaoriginals`
//! and moves the edit list into the ini there, so nothing is applied twice.
//! (Seen in a real library: of 598 saved photos, the 18 that still had edits
//! beside them had been edited again after saving.)

use std::io::{BufReader, Cursor};
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, ImageResult, RgbImage};
use picasa_format::{Filter, ImageMeta, Rect64, TextBlock};

use crate::ops::{effects, geometry, tone};

/// Edits Picasa records but whose result is already in the file: it wrote
/// red-eye fixes and retouching into the photo at once and kept no record
/// of where they were.
const ALREADY_IN_FILE: [&str; 2] = ["redeye", "retouch"];

/// Edits that are drawn here. Auto Contrast and Auto Color are not: how
/// Picasa picks their strength is not known well enough to match it. Nor
/// are the effects of Picasa's two later Effects tabs.
const DRAWN: [&str; 22] = [
    "crop64",
    "crop",
    "tilt",
    "enhance",
    "fill",
    "finetune2",
    "finetune",
    "unsharp2",
    "unsharp",
    "sepia",
    "bw",
    "warm",
    "grain2",
    "grain",
    "tint",
    "sat",
    "radblur",
    "glow2",
    "glow",
    "ansel",
    "radsat",
    "dir_tint",
];

/// Whether [`Edits::apply`] shows the edit Picasa stores under `name`.
#[must_use]
pub fn draws(name: &str) -> bool {
    DRAWN.contains(&name) || ALREADY_IN_FILE.contains(&name)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Edits {
    /// The edit list, in the order the edits were made.
    pub filters: Vec<Filter>,
    /// The `crop=` key, for files that have a crop there and not in the list.
    pub fallback_crop: Option<Rect64>,
    /// Clockwise quarter turns, 0 to 3.
    pub rotation: u8,
    pub text: Vec<TextBlock>,
    /// Names of recorded edits that [`Edits::apply`] ignores. A non-empty
    /// list means the rendered picture differs from what Picasa showed.
    pub unsupported: Vec<String>,
}

/// Where to cut, relative to the picture as stored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Crop {
    Fractions(Rect64),
    /// Pixel edges of the full-size picture: left, top, right, bottom.
    /// Written by Picasa 2.
    Pixels([u32; 4]),
}

impl Crop {
    fn of(filter: &Filter) -> Option<Self> {
        if let Some(rect) = filter.crop() {
            return Some(Crop::Fractions(rect));
        }
        if filter.name != "crop" {
            return None;
        }
        let mut edges = [0u32; 4];
        for (edge, arg) in edges.iter_mut().zip(filter.args.get(1..5)?) {
            *edge = arg.parse().ok()?;
        }
        Some(Crop::Pixels(edges))
    }

    /// `(x, y, width, height)` in a picture of the given size that is
    /// `scale` times the full-size one.
    #[must_use]
    pub fn to_pixels(self, width: u32, height: u32, scale: f32) -> (u32, u32, u32, u32) {
        match self {
            Crop::Fractions(rect) => rect.to_pixels(width, height),
            Crop::Pixels(edges) => {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_precision_loss,
                    clippy::cast_sign_loss,
                    reason = "pixel positions, clamped to the picture below"
                )]
                let [x0, y0, x1, y1] = edges.map(|edge| (edge as f32 * scale).round() as u32);
                let (x0, y0) = (x0.min(width), y0.min(height));
                (
                    x0,
                    y0,
                    x1.min(width).saturating_sub(x0),
                    y1.min(height).saturating_sub(y0),
                )
            }
        }
    }
}

impl Edits {
    #[must_use]
    pub fn from_meta(meta: &ImageMeta) -> Self {
        let filters = meta.filters();
        let text = meta.text();
        Edits {
            unsupported: filters
                .iter()
                .filter(|f| f.enabled() && !draws(&f.name))
                .map(|f| f.name.clone())
                // A caption in a form older than Picasa 3.9's.
                .chain((meta.has_text() && text.is_empty()).then(|| "text".to_owned()))
                .collect(),
            fallback_crop: meta.crop(),
            rotation: meta.rotation(),
            text,
            filters,
        }
    }

    /// The crop in force. Picasa appends a new crop to the list when the
    /// picture is cropped again; only the last one counts, and it is always
    /// relative to the whole picture.
    #[must_use]
    pub fn crop(&self) -> Option<Crop> {
        self.filters
            .iter()
            .rev()
            .filter(|f| f.enabled())
            .find_map(Crop::of)
            .or(self.fallback_crop.map(Crop::Fractions))
    }

    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.crop().is_none()
            && self.rotation == 0
            && self.text.is_empty()
            && !self.filters.iter().any(changes_pixels)
    }

    /// The same edits without any crop, to show the whole frame while the
    /// crop is being chosen.
    #[must_use]
    pub fn uncropped(&self) -> Self {
        let mut edits = self.clone();
        edits.filters.retain(|f| Crop::of(f).is_none());
        edits.fallback_crop = None;
        edits
    }

    /// The size the picture has once cropped and turned.
    #[must_use]
    pub fn output_size(&self, width: u32, height: u32) -> (u32, u32) {
        let (width, height) = match self.crop().map(|c| c.to_pixels(width, height, 1.0)) {
            Some((_, _, w, h)) if w > 0 && h > 0 => (w, h),
            _ => (width, height),
        };
        if self.rotation % 2 == 1 {
            (height, width)
        } else {
            (width, height)
        }
    }

    #[must_use]
    pub fn apply(&self, img: DynamicImage) -> DynamicImage {
        self.apply_scaled(img, 1.0)
    }

    /// The edits are replayed in the order they were made, then the picture
    /// is turned: a crop is relative to the unturned picture, and
    /// `rotate(1)` is a quarter turn clockwise. Both were confirmed against
    /// Picasa's own export of a cropped, rotated photo.
    ///
    /// `scale` says how much smaller `img` is than the photo it came from,
    /// for the few edits that are measured in pixels.
    #[must_use]
    pub fn apply_scaled(&self, img: DynamicImage, scale: f32) -> DynamicImage {
        let crop = self.crop();
        let img = if self.text.is_empty() && !self.filters.iter().any(changes_pixels) {
            // Nothing touches the colours: keep the picture as decoded,
            // transparency included.
            match crop.map(|c| c.to_pixels(img.width(), img.height(), scale)) {
                // A degenerate rectangle is treated as "no crop", not an empty image.
                Some((x, y, w, h)) if w > 0 && h > 0 => img.crop_imm(x, y, w, h),
                _ => img,
            }
        } else {
            DynamicImage::ImageRgb8(self.replay(img.into_rgb8(), crop, scale))
        };
        let mut img = match self.rotation % 4 {
            1 => img.rotate90(),
            2 => img.rotate180(),
            3 => img.rotate270(),
            _ => img,
        };
        if !self.text.is_empty() {
            let mut rgb = img.into_rgb8();
            crate::text::draw(&mut rgb, &self.text);
            img = DynamicImage::ImageRgb8(rgb);
        }
        img
    }

    fn replay(&self, mut img: RgbImage, crop: Option<Crop>, scale: f32) -> RgbImage {
        let cut = |img: RgbImage| match crop.map(|c| c.to_pixels(img.width(), img.height(), scale))
        {
            Some((x, y, w, h)) if w > 0 && h > 0 => {
                image::imageops::crop_imm(&img, x, y, w, h).to_image()
            }
            _ => img,
        };
        let mut cropped = false;
        for (position, filter) in self.filters.iter().enumerate() {
            if !filter.enabled() {
                continue;
            }
            let number = |index: usize, default: f32| filter.arg_f32(index).unwrap_or(default);
            let colour = |index: usize| filter.arg_color(index).unwrap_or([255; 3]);
            match filter.name.as_str() {
                // The crop is made where the first one was, so that edits
                // made on the cropped picture still see a cropped picture.
                "crop64" | "crop" if !cropped => {
                    img = cut(img);
                    cropped = true;
                }
                "tilt" => img = geometry::straighten(&img, number(1, 0.0)),
                "enhance" => tone::lucky(&mut img),
                "fill" => tone::fill_light(&mut img, number(1, 0.0)),
                "finetune2" | "finetune" => {
                    tone::fill_light(&mut img, number(1, 0.0));
                    tone::levels(&mut img, number(2, 0.0), number(3, 0.0));
                    if let Some(neutral) = filter.arg_color(4).filter(|c| *c != [0; 3]) {
                        tone::white_balance(&mut img, neutral);
                    }
                    if filter.name == "finetune2" {
                        tone::temperature(&mut img, number(5, 0.0));
                    } else {
                        tone::temperature_v1(&mut img, number(5, 0.0));
                    }
                }
                "unsharp2" | "unsharp" => effects::sharpen(&mut img, number(1, 0.6)),
                "sepia" => effects::sepia(&mut img),
                "bw" => effects::black_and_white(&mut img),
                "warm" => effects::warmify(&mut img),
                "grain2" | "grain" => {
                    let seed = u64::from(img.width()) << 32 | u64::from(img.height()) << 8;
                    effects::film_grain(&mut img, seed + position as u64);
                }
                "tint" => effects::tint(&mut img, number(1, 255.0), colour(2)),
                "sat" => effects::saturation(&mut img, number(1, 0.0)),
                "radblur" => effects::soft_focus(
                    &mut img,
                    number(1, 0.5),
                    number(2, 0.5),
                    number(3, 0.0),
                    number(4, 0.0),
                ),
                "glow2" | "glow" => {
                    effects::glow(&mut img, number(1, 0.65), number(2, 3.0) * scale);
                }
                "ansel" => effects::filtered_black_and_white(&mut img, colour(1)),
                "radsat" => effects::focal_black_and_white(
                    &mut img,
                    number(1, 0.5),
                    number(2, 0.5),
                    number(3, 0.0),
                    number(4, 0.5),
                ),
                "dir_tint" => effects::graduated_tint(
                    &mut img,
                    (number(1, 0.5), number(2, 0.5)),
                    number(3, 0.25),
                    number(4, 0.25),
                    colour(5),
                    self.rotation,
                ),
                _ => {}
            }
        }
        if cropped { img } else { cut(img) }
    }

    /// Stable text form, used to key cached renderings.
    pub(crate) fn cache_key(&self) -> String {
        format!(
            "{}|{}|r{}|{}",
            picasa_format::filters::format(&self.filters),
            self.fallback_crop.map_or_default(Rect64::to_hex),
            self.rotation % 4,
            picasa_format::text::format(&self.text),
        )
    }
}

fn changes_pixels(filter: &Filter) -> bool {
    filter.enabled()
        && draws(&filter.name)
        && !ALREADY_IN_FILE.contains(&filter.name.as_str())
        && Crop::of(filter).is_none()
        && filter.name != "crop"
}

/// The picture's size in pixels as stored, without decoding it.
#[must_use]
pub fn dimensions(path: &Path) -> Option<(u32, u32)> {
    if crate::video::is_video(path) {
        return None;
    }
    if crate::raw::is_raw(path) {
        return crate::raw::dimensions(path);
    }
    ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// A picture held in memory, upright, and the format it was stored in.
pub(crate) fn decode_oriented(bytes: &[u8]) -> ImageResult<(Option<ImageFormat>, DynamicImage)> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let format = reader.format();
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok((format, img))
}

pub fn load_oriented(path: &Path) -> ImageResult<DynamicImage> {
    Ok(load_upright(path)?.0)
}

/// The picture upright, and the EXIF orientation (1 to 8) that said how
/// to turn what the file stores to get it so.
fn load_upright(path: &Path) -> ImageResult<(DynamicImage, u8)> {
    if crate::video::is_video(path) {
        return Err(not_a_picture(path));
    }
    if crate::raw::is_raw(path) {
        let (img, orientation, _) = crate::raw::load_upright(path, crate::raw::Want::Full)?;
        return Ok((img, orientation));
    }
    let reader = ImageReader::new(BufReader::new(std::fs::File::open(path)?));
    // Trust the contents over the extension: mislabelled files are common.
    let mut decoder = reader.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok((img, orientation.to_exif()))
}

/// A video has pictures, and is none: nothing here draws one.
pub(crate) fn not_a_picture(path: &Path) -> image::ImageError {
    image::ImageError::IoError(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        format!("{} is a video", path.display()),
    ))
}

pub fn render(path: &Path, edits: &Edits) -> ImageResult<DynamicImage> {
    Ok(edits.apply(load_oriented(path)?))
}

/// A photo shrunk to work on: the picture and how much smaller it is than
/// the file. Edits are quick on it and look the same as at full size.
#[derive(Debug, Clone)]
pub struct Working {
    pub image: DynamicImage,
    pub scale: f32,
    /// The size of the photo itself.
    pub full_size: (u32, u32),
    /// The EXIF orientation (1 to 8) the file had, which `image` no longer
    /// shows: Picasa's face rectangles are relative to the file as stored.
    pub orientation: u8,
}

impl Working {
    /// Shrinks so that neither side is longer than `max_edge`.
    #[must_use]
    pub fn new(img: DynamicImage, max_edge: u32) -> Self {
        let full_size = (img.width(), img.height());
        let longest = img.width().max(img.height());
        if longest <= max_edge {
            return Working {
                image: img,
                scale: 1.0,
                full_size,
                orientation: 1,
            };
        }
        let image = img.thumbnail(max_edge, max_edge);
        #[expect(clippy::cast_precision_loss, reason = "a ratio of picture sizes")]
        let scale = image.width().max(image.height()) as f32 / longest as f32;
        Working {
            image,
            scale,
            full_size,
            orientation: 1,
        }
    }

    pub fn load(path: &Path, max_edge: u32) -> ImageResult<Self> {
        Self::load_as(path, max_edge, false)
    }

    /// Like [`Working::load`], for a picture that is looked at small and
    /// in passing: a RAW file's is the one the camera made, whatever its
    /// size, and never developed here if there is one.
    pub fn load_quickly(path: &Path, max_edge: u32) -> ImageResult<Self> {
        Self::load_as(path, max_edge, true)
    }

    fn load_as(path: &Path, max_edge: u32, quickly: bool) -> ImageResult<Self> {
        if crate::raw::is_raw(path) {
            let want = if quickly {
                crate::raw::Want::Quick(max_edge)
            } else {
                crate::raw::Want::Pixels(max_edge)
            };
            let (img, orientation, full_size) = crate::raw::load_upright(path, want)?;
            let mut working = Working::new(img, max_edge);
            // What was read may be smaller than the photo is.
            let longest = full_size.0.max(full_size.1).max(1);
            let shown = working.image.width().max(working.image.height());
            #[expect(clippy::cast_precision_loss, reason = "a ratio of picture sizes")]
            let scale = (shown as f32 / longest as f32).min(1.0);
            working.scale = scale;
            working.full_size = if shown >= longest {
                (working.image.width(), working.image.height())
            } else {
                full_size
            };
            working.orientation = orientation;
            return Ok(working);
        }
        let (img, orientation) = load_upright(path)?;
        Ok(Working {
            orientation,
            ..Working::new(img, max_edge)
        })
    }

    #[must_use]
    pub fn render(&self, edits: &Edits) -> DynamicImage {
        edits.apply_scaled(self.image.clone(), self.scale)
    }
}
