//! Only edits listed in a folder's own ini are applied. When Picasa "saves"
//! an edit it rewrites the photo, moves the original to `.picasaoriginals`
//! and moves the edit list into the ini there, so nothing is applied twice.
//! (Seen in a real library: of 598 saved photos, the 18 that still had edits
//! beside them had been edited again after saving.)

use std::io::BufReader;
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageReader, ImageResult};
use picasa_format::{ImageMeta, Rect64};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Edits {
    pub crop: Option<Rect64>,
    /// Clockwise quarter turns, 0 to 3.
    pub rotation: u8,
    /// Names of recorded edits that [`Edits::apply`] ignores. A non-empty
    /// list means the rendered picture differs from what Picasa showed.
    pub unsupported: Vec<String>,
}

impl Edits {
    #[must_use]
    pub fn from_meta(meta: &ImageMeta) -> Self {
        let filters = meta.filters();
        Edits {
            // The filter list is what Picasa renders from; the separate
            // `crop=` key is a fallback for files that only have that.
            crop: filters
                .iter()
                .find_map(picasa_format::Filter::crop)
                .or_else(|| meta.crop()),
            rotation: meta.rotation(),
            unsupported: filters
                .iter()
                // The older `crop` filter is covered by the `crop=` key.
                .filter(|f| f.name != "crop64" && f.name != "crop")
                .map(|f| f.name.clone())
                .chain(meta.has_text().then(|| "text".to_owned()))
                .collect(),
        }
    }

    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.crop.is_none() && self.rotation == 0
    }

    /// Crop first, then rotate: the crop rectangle is relative to the
    /// unrotated image, and `rotate(1)` is a quarter turn clockwise. Both
    /// were confirmed against Picasa's own export of a cropped, rotated photo.
    #[must_use]
    pub fn apply(&self, mut img: DynamicImage) -> DynamicImage {
        if let Some(crop) = self.crop {
            let (x, y, w, h) = crop.to_pixels(img.width(), img.height());
            // A degenerate rectangle is treated as "no crop", not an empty image.
            if w > 0 && h > 0 {
                img = img.crop_imm(x, y, w, h);
            }
        }
        match self.rotation % 4 {
            1 => img.rotate90(),
            2 => img.rotate180(),
            3 => img.rotate270(),
            _ => img,
        }
    }

    /// Stable text form, used to key cached renderings.
    pub(crate) fn cache_key(&self) -> String {
        let crop = self.crop.map_or_default(Rect64::to_hex);
        format!("c{crop}r{}", self.rotation % 4)
    }
}

pub fn load_oriented(path: &Path) -> ImageResult<DynamicImage> {
    let reader = ImageReader::new(BufReader::new(std::fs::File::open(path)?));
    // Trust the contents over the extension: mislabelled files are common.
    let mut decoder = reader.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}

pub fn render(path: &Path, edits: &Edits) -> ImageResult<DynamicImage> {
    Ok(edits.apply(load_oriented(path)?))
}
