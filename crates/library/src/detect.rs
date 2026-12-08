//! Finds the faces in a picture.
//!
//! The network is `YuNet` (Shiqi Yu and others, MIT licence; see `models/`),
//! in the file the `OpenCV` model zoo publishes, run by `tract`. What goes in
//! and what is made of what comes out follow `OpenCV`'s `FaceDetectorYN`,
//! against which the boxes were compared: blue first, values 0 to 255, the
//! picture in the top left corner of an input whose sides are multiples of
//! 32, and a square root of class times objectness as the score.
//!
//! A detector sees the picture upright, so everything here is in fractions
//! of the upright picture; [`crate::faces`] knows how that relates to the
//! rectangles Picasa wrote.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageReader, RgbImage};
use picasa_format::Rect64;
use tract_onnx::prelude::*;

use crate::faces;

/// As published at
/// <https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet>.
pub const MODEL: &[u8] = include_bytes!("../models/face_detection_yunet_2026may.onnx");

/// The licence the network is published under, which asks to go wherever
/// the network goes: so it is in the program too.
pub const MODEL_LICENCE: &str = include_str!("../models/LICENSE");

/// Changes whenever the same photo could be found other faces: another
/// model, another threshold, another size. What was found with another
/// number is looked for again.
pub const VERSION: u32 = 1;

/// The longer side of what the network is shown. A picture is shrunk to
/// it and never enlarged: on an enlarged picture the network finds faces
/// that are not there.
pub const INPUT: u32 = 640;

/// `OpenCV`'s own 0.9 leaves out the small faces of a group, which score
/// 0.65 to 0.8 at this size. Under 0.6 come hands, lamps and foliage.
pub const THRESHOLD: f32 = 0.65;

/// A face narrower than this many pixels of the network's input is left
/// out: under it the network's answers are as often wrong as right, and
/// there is too little of the face to tell whose it is.
pub const SMALLEST: f32 = 6.0;

/// How much two boxes may overlap (intersection over union) before the
/// one that scores less is taken for the same face. `OpenCV`'s value.
const SAME_BOX: f32 = 0.3;

const STRIDES: [usize; 3] = [8, 16, 32];
/// Networks kept ready, one for each shape of input met. Photos come in
/// few shapes; a folder of odd crops must not fill the memory.
const SHAPES_KEPT: usize = 12;

/// A face found in a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detection {
    /// Left, top, right, bottom, as fractions of the upright picture, as
    /// the network gave them: from the eyebrows to the chin.
    pub rect: [f32; 4],
    /// The person's right eye, left eye, tip of the nose, right and left
    /// corner of the mouth: across and down, as fractions of the upright
    /// picture. What a face is turned straight by before it is compared
    /// with others.
    pub landmarks: [[f32; 2]; 5],
    pub score: f32,
}

impl Detection {
    /// The rectangle Picasa would have in the ini for this face, in a
    /// file with this EXIF orientation: around the head, and relative to
    /// the picture as stored.
    #[must_use]
    pub fn stored_rect(&self, orientation: u8) -> Rect64 {
        faces::from_upright(orientation, faces::head(self.rect))
    }
}

/// What looking at a photo's file gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Scanned {
    /// The EXIF orientation (1 to 8) the file had.
    pub orientation: u8,
    pub faces: Vec<Detection>,
}

#[derive(Debug)]
pub enum ScanError {
    /// The file could not be read at all: it may be back later.
    Unreadable(io::Error),
    /// The file is not a picture that can be opened here, and will not be
    /// until it changes.
    Undecodable(String),
    /// The network failed, which is this program's fault and not the
    /// photo's.
    Detector(String),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScanError::Unreadable(e) => write!(f, "{e}"),
            ScanError::Undecodable(e) | ScanError::Detector(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for ScanError {}

type Plan = Arc<TypedRunnableModel>;

pub struct Detector {
    model: InferenceModel,
    /// By the width and height of the input.
    plans: Mutex<HashMap<(usize, usize), Plan>>,
}

fn failed(error: &TractError) -> ScanError {
    ScanError::Detector(format!("{error:#}"))
}

impl Detector {
    /// Reads the network out of the program itself.
    pub fn new() -> Result<Self, ScanError> {
        let model = tract_onnx::onnx()
            .model_for_read(&mut &*MODEL)
            .map_err(|e| failed(&e))?;
        Ok(Detector {
            model,
            plans: Mutex::default(),
        })
    }

    /// The one detector of the program, made when first asked for.
    pub fn shared() -> Result<&'static Detector, ScanError> {
        static SHARED: OnceLock<Result<Detector, String>> = OnceLock::new();
        SHARED
            .get_or_init(|| Detector::new().map_err(|e| e.to_string()))
            .as_ref()
            .map_err(|e| ScanError::Detector(e.clone()))
    }

    fn plan(&self, width: usize, height: usize) -> TractResult<Plan> {
        // Held while the network is made ready: the others waiting most
        // likely want the same shape, and would make it ready again.
        let mut plans = self.plans.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(plan) = plans.get(&(width, height)) {
            return Ok(plan.clone());
        }
        let plan = self
            .model
            .clone()
            .with_input_fact(0, f32::fact([1, 3, height, width]).into())?
            .into_optimized()?
            .into_runnable()?;
        if plans.len() >= SHAPES_KEPT {
            plans.clear();
        }
        plans.insert((width, height), plan.clone());
        Ok(plan)
    }

    /// The faces of an upright picture, the surest first.
    pub fn detect(&self, picture: &RgbImage) -> Result<Vec<Detection>, ScanError> {
        self.detect_at(picture, INPUT, THRESHOLD, SMALLEST)
    }

    /// Like [`Detector::detect`], with the choices it makes left open:
    /// the longer side of the network's input, the least score, and the
    /// least width of a face in pixels of that input.
    pub fn detect_at(
        &self,
        picture: &RgbImage,
        input: u32,
        threshold: f32,
        smallest: f32,
    ) -> Result<Vec<Detection>, ScanError> {
        if picture.width() == 0 || picture.height() == 0 {
            return Ok(Vec::new());
        }
        let shrunk;
        let small = if picture.width().max(picture.height()) > input {
            shrunk =
                image::imageops::thumbnail(picture, fit(picture, input).0, fit(picture, input).1);
            &shrunk
        } else {
            picture
        };
        let (width, height) = (small.width() as usize, small.height() as usize);
        let (across, down) = (width.next_multiple_of(32), height.next_multiple_of(32));
        let plane = across * down;
        let mut input = vec![0f32; 3 * plane];
        for (x, y, pixel) in small.enumerate_pixels() {
            let at = y as usize * across + x as usize;
            let [red, green, blue] = pixel.0;
            input[at] = f32::from(blue);
            input[plane + at] = f32::from(green);
            input[2 * plane + at] = f32::from(red);
        }
        let run = || -> TractResult<Vec<Detection>> {
            let plan = self.plan(across, down)?;
            let tensor = Tensor::from_shape(&[1, 3, down, across], &input)?;
            let outputs = plan.run(tvec!(tensor.into()))?;
            let outlets = plan.model().output_outlets()?;
            let named = |name: &str| -> TractResult<Vec<f32>> {
                let at = outlets
                    .iter()
                    .position(|outlet| plan.model().outlet_label(*outlet) == Some(name))
                    .ok_or_else(|| TractError::msg(format!("the network has no output {name}")))?;
                Ok(outputs[at]
                    .to_plain_array_view::<f32>()?
                    .iter()
                    .copied()
                    .collect())
            };
            let mut found = Vec::new();
            for stride in STRIDES {
                let (columns, rows) = (across / stride, down / stride);
                let class = named(&format!("cls_{stride}"))?;
                let object = named(&format!("obj_{stride}"))?;
                let boxes = named(&format!("bbox_{stride}"))?;
                let points = named(&format!("kps_{stride}"))?;
                let cells = columns * rows;
                if class.len() != cells
                    || object.len() != cells
                    || boxes.len() != cells * 4
                    || points.len() != cells * 10
                {
                    return Err(TractError::msg(
                        "the network's outputs are not of the shape expected",
                    ));
                }
                read_level(
                    &Level {
                        stride,
                        columns,
                        class: &class,
                        object: &object,
                        boxes: &boxes,
                        points: &points,
                    },
                    (width, height),
                    threshold,
                    smallest,
                    &mut found,
                );
            }
            Ok(found)
        };
        let found = run().map_err(|e| failed(&e))?;
        Ok(distinct(found))
    }

    /// Opens a photo and looks for faces in it.
    pub fn scan(&self, path: &Path) -> Result<Scanned, ScanError> {
        let bytes = std::fs::read(path).map_err(ScanError::Unreadable)?;
        let (picture, orientation) = load_small(File::of(path, &bytes), INPUT)
            .map_err(|e| ScanError::Undecodable(e.to_string()))?;
        Ok(Scanned {
            orientation,
            faces: self.detect(&picture)?,
        })
    }
}

/// A photo's file, held in memory.
#[derive(Debug, Clone, Copy)]
pub struct File<'a> {
    pub bytes: &'a [u8],
    /// A camera's RAW file, which its name says and its contents do not:
    /// read as the TIFF most of them also are, it gives a thumbnail.
    pub raw: bool,
}

impl<'a> File<'a> {
    #[must_use]
    pub fn of(path: &Path, bytes: &'a [u8]) -> Self {
        File {
            bytes,
            raw: crate::raw::is_raw(path),
        }
    }
}

/// Bytes that are not known to be anything else: a picture to look at.
impl<'a> From<&'a [u8]> for File<'a> {
    fn from(bytes: &'a [u8]) -> Self {
        File { bytes, raw: false }
    }
}

impl<'a> From<&'a Vec<u8>> for File<'a> {
    fn from(bytes: &'a Vec<u8>) -> Self {
        File { bytes, raw: false }
    }
}

/// The size of the picture once its longer side is `longest`.
fn fit(picture: &RgbImage, longest: u32) -> (u32, u32) {
    let (width, height) = picture.dimensions();
    let scaled = |side: u32| {
        let side = u64::from(side) * u64::from(longest) / u64::from(width.max(height));
        u32::try_from(side).unwrap_or(longest).max(1)
    };
    (scaled(width), scaled(height))
}

/// A JPEG read at the least of the sizes its decoder can produce directly
/// (a half, a quarter, an eighth) that is not under `longest`, and its
/// EXIF orientation. `None` for anything else, and for a JPEG of a kind
/// that decoder does not read.
pub(crate) fn reduced_jpeg(bytes: &[u8], longest: u32) -> Option<(DynamicImage, Orientation)> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut decoder = jpeg_decoder::Decoder::new(bytes);
    decoder.read_info().ok()?;
    let wanted = u16::try_from(longest).unwrap_or(u16::MAX);
    let (width, height) = decoder.scale(wanted, wanted).ok()?;
    let format = decoder.info()?.pixel_format;
    let orientation = decoder
        .exif_data()
        .and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms);
    let pixels = decoder.decode().ok()?;
    let (width, height) = (u32::from(width), u32::from(height));
    let picture = match format {
        jpeg_decoder::PixelFormat::RGB24 => {
            DynamicImage::ImageRgb8(RgbImage::from_raw(width, height, pixels)?)
        }
        jpeg_decoder::PixelFormat::L8 => {
            DynamicImage::ImageLuma8(image::GrayImage::from_raw(width, height, pixels)?)
        }
        _ => return None,
    };
    Some((picture, orientation))
}

/// The picture a file holds as it is stored, no larger than it need be
/// to have `longest` on its longer side, and its EXIF orientation.
fn decode(file: File<'_>, longest: u32) -> image::ImageResult<(DynamicImage, Orientation)> {
    let bytes = file.bytes;
    if file.raw {
        let loaded = crate::raw::load(bytes, crate::raw::Want::Quick(longest))?;
        return Ok((loaded.image, loaded.orientation));
    }
    if let Some(read) = reduced_jpeg(bytes, longest) {
        return Ok(read);
    }
    let reader = ImageReader::new(io::Cursor::new(bytes)).with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    Ok((DynamicImage::from_decoder(decoder)?, orientation))
}

/// The picture a file holds, upright and with no side longer than
/// `longest` unless it was already smaller, and the EXIF orientation the
/// file had.
pub fn load_small<'a>(
    file: impl Into<File<'a>>,
    longest: u32,
) -> image::ImageResult<(RgbImage, u8)> {
    let (picture, orientation) = decode(file.into(), longest)?;
    let picture = if picture.width().max(picture.height()) > longest {
        picture.thumbnail(longest, longest)
    } else {
        picture
    };
    // Turned once it is small, which is far less work.
    let mut picture = DynamicImage::ImageRgb8(picture.into_rgb8());
    picture.apply_orientation(orientation);
    Ok((picture.into_rgb8(), orientation.to_exif()))
}

/// Like [`load_small`], but at the size the file gives most cheaply that
/// has at least `longest` on its longer side, or all the file has: for
/// when pixels are wanted and how many exactly does not matter.
pub fn load_at_least<'a>(
    file: impl Into<File<'a>>,
    longest: u32,
) -> image::ImageResult<(RgbImage, u8)> {
    let (picture, orientation) = decode(file.into(), longest)?;
    let mut picture = DynamicImage::ImageRgb8(picture.into_rgb8());
    picture.apply_orientation(orientation);
    Ok((picture.into_rgb8(), orientation.to_exif()))
}

/// What the network says at one of its three scales: for each cell of
/// `stride` pixels, whether a face is centred there and where it is.
struct Level<'a> {
    stride: usize,
    columns: usize,
    class: &'a [f32],
    object: &'a [f32],
    boxes: &'a [f32],
    points: &'a [f32],
}

#[expect(
    clippy::cast_precision_loss,
    reason = "positions in a picture of a few hundred pixels"
)]
fn read_level(
    level: &Level<'_>,
    (width, height): (usize, usize),
    threshold: f32,
    smallest: f32,
    found: &mut Vec<Detection>,
) {
    let stride = level.stride as f32;
    let (width, height) = (width as f32, height as f32);
    for (cell, (class, object)) in level.class.iter().zip(level.object).enumerate() {
        let score = (class.clamp(0.0, 1.0) * object.clamp(0.0, 1.0)).sqrt();
        if score < threshold {
            continue;
        }
        let (column, row) = ((cell % level.columns) as f32, (cell / level.columns) as f32);
        let [x, y, w, h] = [0, 1, 2, 3].map(|n| level.boxes[cell * 4 + n]);
        let (middle_x, middle_y) = ((column + x) * stride, (row + y) * stride);
        let (face_width, face_height) = (w.exp() * stride, h.exp() * stride);
        if face_width < smallest {
            continue;
        }
        let mut landmarks = [[0.0; 2]; 5];
        for (n, landmark) in landmarks.iter_mut().enumerate() {
            let at = cell * 10 + 2 * n;
            *landmark = [
                (level.points[at] + column) * stride / width,
                (level.points[at + 1] + row) * stride / height,
            ];
        }
        found.push(Detection {
            rect: [
                (middle_x - face_width / 2.0) / width,
                (middle_y - face_height / 2.0) / height,
                (middle_x + face_width / 2.0) / width,
                (middle_y + face_height / 2.0) / height,
            ]
            .map(|edge| edge.clamp(0.0, 1.0)),
            landmarks,
            score,
        });
    }
}

fn overlap(a: &Detection, b: &Detection) -> f32 {
    let across = (a.rect[2].min(b.rect[2]) - a.rect[0].max(b.rect[0])).max(0.0);
    let down = (a.rect[3].min(b.rect[3]) - a.rect[1].max(b.rect[1])).max(0.0);
    let area = |d: &Detection| (d.rect[2] - d.rect[0]) * (d.rect[3] - d.rect[1]);
    let shared = across * down;
    shared / (area(a) + area(b) - shared)
}

/// Each face once: the network answers for a face from several cells.
fn distinct(mut found: Vec<Detection>) -> Vec<Detection> {
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Detection> = Vec::new();
    for face in found {
        if kept.iter().all(|other| overlap(other, &face) <= SAME_BOX) {
            kept.push(face);
        }
    }
    kept
}
