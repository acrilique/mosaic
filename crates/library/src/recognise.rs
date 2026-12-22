//! Says what a face looks like, in numbers that are close for two
//! pictures of one person and far for pictures of two.
//!
//! The network is `SFace` (Yaoyao Zhong and others, Apache licence 2.0;
//! see `models/`), in the file the `OpenCV` model zoo publishes, run by
//! `tract`. What goes in follows `OpenCV`'s `FaceRecognizerSF`, against
//! which the numbers were compared: the face turned and sized by its five
//! points so that they fall where the network was taught to expect them,
//! in a picture of 112 pixels a side, red first, values 0 to 255.
//!
//! Nothing here says whose a face is: see [`crate::likeness`].

use std::sync::{Arc, OnceLock};

use image::{RgbImage, imageops};
use tract_onnx::prelude::*;

use crate::detect::{self, Detection, ScanError, Scanned};

/// As published at
/// <https://github.com/opencv/opencv_zoo/tree/main/models/face_recognition_sface>,
/// found or fetched by the build script.
pub const MODEL: &[u8] = include_bytes!(env!("MOSAIC_SFACE_FILE"));

/// The licence the network is published under, which asks to go wherever
/// the network goes: so it is in the program too.
pub const MODEL_LICENCE: &str = include_str!("../models/LICENSE-SFace");

/// Changes whenever the same face would be given other numbers: another
/// model, another way of cutting the face out. What was worked out with
/// another number is worked out again, from the faces already found.
pub const VERSION: u32 = 1;

/// How many numbers describe a face.
pub const SIZE: usize = 128;

/// The side of the picture the network is shown.
const SIDE: u32 = 112;

/// Where the network expects the eyes, the nose and the corners of the
/// mouth, in the order [`Detection::landmarks`] has them, and their
/// middle: `OpenCV`'s numbers.
const TEMPLATE: [[f32; 2]; 5] = [
    [38.2946, 51.6963],
    [73.5318, 51.5014],
    [56.0252, 71.7366],
    [41.5493, 92.3655],
    [70.7299, 92.2041],
];
const TEMPLATE_MIDDLE: [f32; 2] = [56.0262, 71.9008];

/// How wide the rectangle the detector draws around a face is when the
/// face fills the network's picture pixel for pixel: the template's eyes
/// are 35 pixels apart, and the eyes of the faces of the test photographs
/// 0.42 of the rectangle's width.
pub const FULL_WIDTH: f32 = 84.0;

/// A face at least this wide in the detector's picture of its photo is
/// described from that picture: on the photographs docs/faces.md tells of,
/// what is said of a face stops getting better at about 44 pixels, and
/// reading a photo again, larger, takes as long as looking for faces in
/// it did.
pub const ENOUGH: f32 = 48.0;

/// A face narrower than this many pixels, in the largest picture its
/// file gives, is not described. Under it what is said of a face gets
/// worse quickly, even of faces made small from sharp ones, as on the
/// photographs docs/faces.md tells of; a face that is small in a real
/// photo is seldom sharp.
pub const SMALLEST: f32 = 36.0;

/// The longer side of the picture a photo is read at, at most, to give
/// its small faces more pixels than the detector's picture has. A
/// little under half the side of a 12 megapixel photo, so that reading
/// it at half its size is enough.
pub const LARGEST: u32 = 1920;

/// A face shown this much larger than the network's picture is first
/// made smaller by averaging: picked pixel by pixel as it is turned,
/// what the network sees depends on which pixels happened to be picked.
const SHRINK_FROM: f32 = 1.25;

/// The numbers are kept as bytes: a component of a description of
/// length one, times this, rounded. One beyond 0.5 would be cut there;
/// none of the faces looked at has one beyond 0.4.
pub const SCALE: f32 = 254.0;

/// What a face looks like. Two are compared with [`Embedding::cosine`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Embedding(pub [i8; SIZE]);

impl std::fmt::Debug for Embedding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Embedding({:?}…)", &self.0[..4])
    }
}

impl Embedding {
    /// From the numbers as the network gives them, of any length.
    #[must_use]
    pub fn from_raw(raw: &[f32; SIZE]) -> Self {
        let length = raw
            .iter()
            .map(|n| n * n)
            .sum::<f32>()
            .sqrt()
            .max(f32::EPSILON);
        let mut bytes = [0i8; SIZE];
        for (byte, number) in bytes.iter_mut().zip(raw) {
            #[expect(clippy::cast_possible_truncation, reason = "clamped to a byte first")]
            let rounded = (number / length * SCALE).round().clamp(-127.0, 127.0) as i8;
            *byte = rounded;
        }
        Embedding(bytes)
    }

    /// How alike two faces look: near 1 for the same picture, around 0
    /// for two people, between 0.5 and 0.8 for most pairs of pictures of
    /// one person.
    #[must_use]
    pub fn cosine(&self, other: &Embedding) -> f32 {
        let dot = |a: &[i8; SIZE], b: &[i8; SIZE]| -> f32 {
            let sum: i32 = a
                .iter()
                .zip(b)
                .map(|(a, b)| i32::from(*a) * i32::from(*b))
                .sum();
            #[expect(clippy::cast_precision_loss, reason = "at most 127 * 127 * 128")]
            let sum = sum as f32;
            sum
        };
        let lengths = (dot(&self.0, &self.0) * dot(&other.0, &other.0)).sqrt();
        if lengths > 0.0 {
            dot(&self.0, &other.0) / lengths
        } else {
            0.0
        }
    }
}

/// A turn, a scale and a shift: what takes a place in a picture to a
/// place in the network's, `(turn·u − lean·v + right, lean·u + turn·v +
/// down)`.
#[derive(Clone, Copy)]
struct Placing {
    /// The scale times the cosine of the turn, and times its sine.
    turn: f64,
    lean: f64,
    right: f64,
    down: f64,
}

impl Placing {
    /// Pixels of the network's picture for each pixel of the other.
    fn scale(self) -> f64 {
        self.turn.hypot(self.lean)
    }

    /// Where in the picture a place of the network's comes from.
    fn back(self, column: f64, row: f64) -> (f64, f64) {
        let (across, along) = (column - self.right, row - self.down);
        let square = (self.turn * self.turn + self.lean * self.lean).max(f64::MIN_POSITIVE);
        (
            (self.turn * across + self.lean * along) / square,
            (self.turn * along - self.lean * across) / square,
        )
    }
}

/// What takes a face's five points as near as can be to where the
/// network expects them.
///
/// `OpenCV` gets there by Umeyama's method; for points in a plane that
/// comes to this, without the decomposition.
fn similarity(points: &[[f32; 2]; 5]) -> Placing {
    let mean = |axis: usize| points.iter().map(|p| f64::from(p[axis])).sum::<f64>() / 5.0;
    let (mean_x, mean_y) = (mean(0), mean(1));
    let (to_x, to_y) = (f64::from(TEMPLATE_MIDDLE[0]), f64::from(TEMPLATE_MIDDLE[1]));
    let (mut along, mut across, mut spread) = (0.0, 0.0, 0.0);
    for (point, to) in points.iter().zip(&TEMPLATE) {
        let (from_x, from_y) = (f64::from(point[0]) - mean_x, f64::from(point[1]) - mean_y);
        let (at_x, at_y) = (f64::from(to[0]) - to_x, f64::from(to[1]) - to_y);
        along += from_x * at_x + from_y * at_y;
        across += from_x * at_y - from_y * at_x;
        spread += from_x * from_x + from_y * from_y;
    }
    if spread <= 0.0 {
        return Placing {
            turn: 1.0,
            lean: 0.0,
            right: to_x - mean_x,
            down: to_y - mean_y,
        };
    }
    let (turn, lean) = (along / spread, across / spread);
    Placing {
        turn,
        lean,
        right: to_x - (turn * mean_x - lean * mean_y),
        down: to_y - (lean * mean_x + turn * mean_y),
    }
}

/// The face whose five points are at `points`, in pixels of `picture`,
/// as the network wants it: upright, 112 pixels a side, the eyes and the
/// mouth where it expects them. What falls outside the picture is black.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "positions in a picture, checked to be inside it"
)]
pub fn align(picture: &RgbImage, points: &[[f32; 2]; 5]) -> RgbImage {
    let placing = similarity(points);
    let scale = placing.scale();
    if scale > 0.0 && scale * f64::from(SHRINK_FROM) < 1.0 {
        // The part of the picture the face is cut from, made as small
        // as the face will be.
        let side = f64::from(SIDE);
        let corners = [(0.0, 0.0), (side, 0.0), (0.0, side), (side, side)]
            .map(|(column, row)| placing.back(column, row));
        let edge = |pick: fn(f64, f64) -> f64, start: f64, axis: usize, most: u32| {
            let corners = corners.iter().map(|c| if axis == 0 { c.0 } else { c.1 });
            corners.fold(start, pick).clamp(0.0, f64::from(most))
        };
        let (width, height) = picture.dimensions();
        let (left, right) = (
            edge(f64::min, f64::MAX, 0, width).floor() as u32,
            edge(f64::max, f64::MIN, 0, width).ceil() as u32,
        );
        let (top, bottom) = (
            edge(f64::min, f64::MAX, 1, height).floor() as u32,
            edge(f64::max, f64::MIN, 1, height).ceil() as u32,
        );
        if right > left && bottom > top {
            let part = imageops::crop_imm(picture, left, top, right - left, bottom - top);
            let smaller = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
            let (across, down) = (smaller(right - left), smaller(bottom - top));
            let part = imageops::thumbnail(&*part, across, down);
            let (by_x, by_y) = (
                across as f32 / (right - left) as f32,
                down as f32 / (bottom - top) as f32,
            );
            // A pixel's position is that of its middle, on both sides.
            let moved = points.map(|[x, y]| {
                [
                    (x - left as f32 + 0.5) * by_x - 0.5,
                    (y - top as f32 + 0.5) * by_y - 0.5,
                ]
            });
            return warp(&part, similarity(&moved));
        }
    }
    warp(picture, placing)
}

/// Between the four pixels around each place, as `OpenCV`'s `warpAffine`
/// does it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positions in a picture, checked to be inside it"
)]
fn warp(picture: &RgbImage, placing: Placing) -> RgbImage {
    let (width, height) = (i64::from(picture.width()), i64::from(picture.height()));
    let pixels = picture.as_raw();
    let at = |column: i64, row: i64, channel: usize| -> f64 {
        if (0..width).contains(&column) && (0..height).contains(&row) {
            f64::from(pixels[(row * width + column) as usize * 3 + channel])
        } else {
            0.0
        }
    };
    RgbImage::from_fn(SIDE, SIDE, |column, row| {
        let (from_x, from_y) = placing.back(f64::from(column), f64::from(row));
        let (left, top) = (from_x.floor(), from_y.floor());
        let (part_x, part_y) = (from_x - left, from_y - top);
        let (left, top) = (left as i64, top as i64);
        let mut pixel = [0u8; 3];
        for (channel, value) in pixel.iter_mut().enumerate() {
            let above =
                at(left, top, channel) * (1.0 - part_x) + at(left + 1, top, channel) * part_x;
            let below = at(left, top + 1, channel) * (1.0 - part_x)
                + at(left + 1, top + 1, channel) * part_x;
            *value = (above * (1.0 - part_y) + below * part_y).round() as u8;
        }
        image::Rgb(pixel)
    })
}

pub struct Recogniser {
    plan: Arc<TypedRunnableModel>,
}

fn failed(error: &TractError) -> ScanError {
    ScanError::Detector(format!("{error:#}"))
}

impl Recogniser {
    /// Reads the network out of the program itself.
    pub fn new() -> Result<Self, ScanError> {
        let side = SIDE as usize;
        let plan = tract_onnx::onnx()
            .model_for_read(&mut &*MODEL)
            .and_then(|model| model.with_input_fact(0, f32::fact([1, 3, side, side]).into()))
            .and_then(InferenceModel::into_optimized)
            .and_then(TypedModel::into_runnable)
            .map_err(|e| failed(&e))?;
        Ok(Recogniser { plan })
    }

    /// The one recogniser of the program, made when first asked for and
    /// used by every thread that looks at photos: the network is 39 MB,
    /// and takes as much again once it is ready to run.
    pub fn shared() -> Result<&'static Recogniser, ScanError> {
        static SHARED: OnceLock<Result<Recogniser, String>> = OnceLock::new();
        SHARED
            .get_or_init(|| Recogniser::new().map_err(|e| e.to_string()))
            .as_ref()
            .map_err(|e| ScanError::Detector(e.clone()))
    }

    /// What the network says of a face cut out by [`align`], as it says
    /// it.
    pub fn describe(&self, face: &RgbImage) -> Result<[f32; SIZE], ScanError> {
        let side = SIDE as usize;
        if face.dimensions() != (SIDE, SIDE) {
            return Err(ScanError::Detector(
                "a face is described from a picture of 112 pixels a side".to_owned(),
            ));
        }
        let plane = side * side;
        let mut input = vec![0f32; 3 * plane];
        for (at, pixel) in face.pixels().enumerate() {
            for (channel, value) in pixel.0.iter().enumerate() {
                input[channel * plane + at] = f32::from(*value);
            }
        }
        let run = || -> TractResult<[f32; SIZE]> {
            let tensor = Tensor::from_shape(&[1, 3, side, side], &input)?;
            let outputs = self.plan.run(tvec!(tensor.into()))?;
            let numbers = outputs[0].to_plain_array_view::<f32>()?;
            let mut raw = [0f32; SIZE];
            if numbers.len() != SIZE {
                return Err(TractError::msg(
                    "the network's output is not of the shape expected",
                ));
            }
            for (to, from) in raw.iter_mut().zip(numbers.iter()) {
                *to = *from;
            }
            Ok(raw)
        };
        run().map_err(|e| failed(&e))
    }

    /// What a face found in an upright picture looks like. `None` for
    /// one with too few pixels there to say.
    pub fn embed(
        &self,
        picture: &RgbImage,
        face: &Detection,
    ) -> Result<Option<Embedding>, ScanError> {
        #[expect(clippy::cast_precision_loss, reason = "the sides of a picture")]
        let (width, height) = (picture.width() as f32, picture.height() as f32);
        if (face.rect[2] - face.rect[0]) * width < SMALLEST {
            return Ok(None);
        }
        let points = face.landmarks.map(|[x, y]| [x * width, y * height]);
        let raw = self.describe(&align(picture, &points))?;
        Ok(Some(Embedding::from_raw(&raw)))
    }
}

/// The longer side a photo is to be read at for its faces to be
/// described, given what was found in the detector's picture of it.
/// `None` if none of them needs more pixels than the detector had, or
/// none would have enough even then.
#[must_use]
pub fn side_wanted(faces: &[Detection], small: (u32, u32)) -> Option<u32> {
    #[expect(clippy::cast_precision_loss, reason = "the sides of a picture")]
    let (width, longest) = (small.0 as f32, small.0.max(small.1) as f32);
    #[expect(clippy::cast_precision_loss, reason = "the side of a picture")]
    let most = (LARGEST as f32).max(longest);
    let narrowest = faces
        .iter()
        .map(|face| (face.rect[2] - face.rect[0]) * width)
        .filter(|pixels| pixels * most / longest >= SMALLEST)
        .min_by(f32::total_cmp)?;
    if narrowest >= ENOUGH {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "no more than the longest side there is"
    )]
    let wanted = (longest * FULL_WIDTH / narrowest).round().min(most) as u32;
    (wanted > small.0.max(small.1)).then_some(wanted)
}

/// What the faces of a photo look like, in the order they were found in
/// `small`, the detector's picture of it: the photo is read again,
/// larger, if they are small there.
pub fn embed_all(
    recogniser: &Recogniser,
    file: detect::File<'_>,
    small: &RgbImage,
    faces: &[Detection],
) -> Result<Vec<Option<Embedding>>, ScanError> {
    let larger;
    let picture = match side_wanted(faces, small.dimensions()) {
        Some(side) => {
            larger = detect::load_at_least(file, side)
                .map_err(|e| ScanError::Undecodable(e.to_string()))?
                .0;
            // A file with no more pixels than the detector saw.
            if larger.width() > small.width() {
                &larger
            } else {
                small
            }
        }
        None => small,
    };
    faces
        .iter()
        .map(|face| recogniser.embed(picture, face))
        .collect()
}

/// What looking at a photo's file gave: the faces, and what each looks
/// like.
#[derive(Debug, Clone, PartialEq)]
pub struct Looked {
    pub scanned: Scanned,
    /// One for each face of `scanned`, in its order; `None` for a face
    /// too small to say.
    pub embeddings: Vec<Option<Embedding>>,
}

/// Opens a photo, looks for faces in it and says what each looks like.
/// With `known`, the faces found in the file before, they are not looked
/// for again.
pub fn look(path: &std::path::Path, known: Option<&Scanned>) -> Result<Looked, ScanError> {
    if let Some(known) = known.filter(|known| known.faces.is_empty()) {
        return Ok(Looked {
            scanned: known.clone(),
            embeddings: Vec::new(),
        });
    }
    let bytes = std::fs::read(path).map_err(ScanError::Unreadable)?;
    let file = detect::File::of(path, &bytes);
    let (small, orientation) = detect::load_small(file, detect::INPUT)
        .map_err(|e| ScanError::Undecodable(e.to_string()))?;
    let scanned = match known {
        Some(known) => known.clone(),
        None => Scanned {
            orientation,
            faces: detect::Detector::shared()?.detect(&small)?,
        },
    };
    let embeddings = if scanned.faces.is_empty() {
        Vec::new()
    } else {
        embed_all(Recogniser::shared()?, file, &small, &scanned.faces)?
    };
    Ok(Looked {
        scanned,
        embeddings,
    })
}
