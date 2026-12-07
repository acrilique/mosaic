//! Where a face is on the picture as it is shown.
//!
//! Picasa's `faces=` rectangles are fractions of the picture **as the file
//! stores it**: before the EXIF orientation is applied, before the ini's
//! `rotate=`, and whatever the crop. So from a rectangle to the screen it
//! is, in this order: the EXIF orientation, then the edits as
//! [`Edits::apply`] replays them (the crop, Straighten), then the quarter
//! turns of `rotate=`. [`Placement`] is the one place that knows this.
//!
//! What this rests on:
//!
//! - The EXIF part is measured. picasa2digikam's tests place the faces of
//!   three JPEGs with orientations 3, 6 and 8 where a face tagged by hand
//!   in digiKam is (the same numbers are in the tests here), and
//!   `ExifTool`'s `picasa_faces.config` copies the rectangles of a JPEG
//!   unchanged into MWG regions, which are relative to the stored picture.
//! - That `rotate=` does not move them is what picasa2digikam's author
//!   states, and what the shapes of 46,900 rectangles in the ini files of
//!   one real library say. Picasa's rectangles are a little taller than
//!   wide, so on the usual lying photo their width is about 0.62 of their
//!   height as fractions, and on an upright one about 1.1. The 146 faces
//!   of photos with `rotate(1)` or `rotate(3)` gather near 0.9 and 1.6
//!   instead: faces lying on their side, in the picture before the turn.
//! - That a crop does not is said by the same library: the 2,663 faces of
//!   cropped photos have the shapes of the others, whatever the shape of
//!   the crop, and 117 of them have their middle outside it.
//! - Under Straighten it is a guess that they follow the picture; that
//!   library has no straightened photo with a face.
//!
//! `ExifTool` found one exception: for camera RAW files Picasa measured
//! from the corner of the upright picture. No such file is opened here.

use picasa_format::Rect64;

use crate::Edits;
use crate::ops::geometry;

/// What happens to the picture between the file and the screen, as far as
/// positions on it go.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    /// An EXIF orientation, 1 to 8.
    Orient(u8),
    /// Fractions of the picture cut from.
    Crop {
        left: f64,
        top: f64,
        width: f64,
        height: f64,
    },
    /// Straighten, on a picture of this many pixels.
    Tilt {
        sin: f64,
        cos: f64,
        scale: f64,
        width: f64,
        height: f64,
    },
}

/// A rectangle by its middle and half its sizes, as fractions.
#[derive(Debug, Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    half_width: f64,
    half_height: f64,
}

impl Area {
    fn of([left, top, right, bottom]: [f32; 4]) -> Self {
        let [left, top, right, bottom] = [left, top, right, bottom].map(f64::from);
        Area {
            x: f64::midpoint(left, right),
            y: f64::midpoint(top, bottom),
            half_width: (right - left).abs() / 2.0,
            half_height: (bottom - top).abs() / 2.0,
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "fractions of a picture, for which f32 is plenty"
    )]
    fn edges(self) -> [f32; 4] {
        [
            self.x - self.half_width,
            self.y - self.half_height,
            self.x + self.half_width,
            self.y + self.half_height,
        ]
        .map(|edge| edge as f32)
    }
}

/// The orientation that undoes another.
fn opposite(orientation: u8) -> u8 {
    match orientation {
        6 => 8,
        8 => 6,
        other => other,
    }
}

impl Step {
    fn forward(self, area: Area) -> Area {
        let Area {
            x,
            y,
            half_width,
            half_height,
        } = area;
        match self {
            Step::Orient(orientation) => {
                let (x, y) = match orientation {
                    2 => (1.0 - x, y),
                    3 => (1.0 - x, 1.0 - y),
                    4 => (x, 1.0 - y),
                    5 => (y, x),
                    6 => (1.0 - y, x),
                    7 => (1.0 - y, 1.0 - x),
                    8 => (y, 1.0 - x),
                    _ => (x, y),
                };
                let (half_width, half_height) = if (5..=8).contains(&orientation) {
                    (half_height, half_width)
                } else {
                    (half_width, half_height)
                };
                Area {
                    x,
                    y,
                    half_width,
                    half_height,
                }
            }
            Step::Crop {
                left,
                top,
                width,
                height,
            } => Area {
                x: (x - left) / width,
                y: (y - top) / height,
                half_width: half_width / width,
                half_height: half_height / height,
            },
            Step::Tilt {
                sin,
                cos,
                scale,
                width,
                height,
            } => {
                let (dx, dy) = ((x - 0.5) * width, (y - 0.5) * height);
                // The rectangle stays level and only grows with the
                // picture: a box drawn askew would say more than is known.
                Area {
                    x: (dx * cos + dy * sin) / scale / width + 0.5,
                    y: (dy * cos - dx * sin) / scale / height + 0.5,
                    half_width: half_width / scale,
                    half_height: half_height / scale,
                }
            }
        }
    }

    fn back(self, area: Area) -> Area {
        let Area {
            x,
            y,
            half_width,
            half_height,
        } = area;
        match self {
            Step::Orient(orientation) => Step::Orient(opposite(orientation)).forward(area),
            Step::Crop {
                left,
                top,
                width,
                height,
            } => Area {
                x: x * width + left,
                y: y * height + top,
                half_width: half_width * width,
                half_height: half_height * height,
            },
            Step::Tilt {
                sin,
                cos,
                scale,
                width,
                height,
            } => {
                let (dx, dy) = ((x - 0.5) * width * scale, (y - 0.5) * height * scale);
                Area {
                    x: (dx * cos - dy * sin) / width + 0.5,
                    y: (dx * sin + dy * cos) / height + 0.5,
                    half_width: half_width * scale,
                    half_height: half_height * scale,
                }
            }
        }
    }
}

/// The upright picture's part a face is in, for a rectangle of the ini:
/// left, top, right, bottom as fractions.
#[must_use]
pub fn upright(orientation: u8, rect: Rect64) -> [f32; 4] {
    let (left, top, right, bottom) = rect.to_fractions();
    Step::Orient(orientation)
        .forward(Area::of([left, top, right, bottom]))
        .edges()
}

/// The ini's rectangle for a part of the upright picture: where a face
/// found on the picture as [`crate::Working`] holds it is to be written.
#[must_use]
pub fn from_upright(orientation: u8, rect: [f32; 4]) -> Rect64 {
    let [left, top, right, bottom] = Step::Orient(orientation).back(Area::of(rect)).edges();
    Rect64::from_fractions(left, top, right, bottom)
}

/// How the rectangles of a photo's faces relate to the picture shown for
/// it with some edits.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    steps: Vec<Step>,
}

impl Placement {
    /// `orientation` is the EXIF orientation of the file (1 to 8) and
    /// `upright_size` its size in pixels once that is applied, which is
    /// what the edits are relative to.
    #[must_use]
    pub fn new(orientation: u8, edits: &Edits, upright_size: (u32, u32)) -> Self {
        let mut steps = vec![Step::Orient(orientation)];
        let (mut width, mut height) = upright_size;
        let crop = edits
            .crop()
            .map(|crop| crop.to_pixels(width, height, 1.0))
            .filter(|(_, _, w, h)| *w > 0 && *h > 0)
            .filter(|_| width > 0 && height > 0);
        let cut = |steps: &mut Vec<Step>, width: &mut u32, height: &mut u32| {
            if let Some((x, y, w, h)) = crop {
                steps.push(Step::Crop {
                    left: f64::from(x) / f64::from(*width),
                    top: f64::from(y) / f64::from(*height),
                    width: f64::from(w) / f64::from(*width),
                    height: f64::from(h) / f64::from(*height),
                });
                (*width, *height) = (w, h);
            }
        };
        // In the order the picture is drawn in: the crop is made where the
        // first one of the list is, or at the end if it is only in `crop=`.
        let mut cropped = false;
        for filter in edits.filters.iter().filter(|f| f.enabled()) {
            match filter.name.as_str() {
                "crop64" | "crop" if !cropped => {
                    cut(&mut steps, &mut width, &mut height);
                    cropped = true;
                }
                "tilt" => {
                    let amount = filter.arg_f32(1).unwrap_or(0.0);
                    if amount != 0.0 && width > 0 && height > 0 {
                        let (sin, cos, scale) = geometry::straighten_turn(width, height, amount);
                        steps.push(Step::Tilt {
                            sin,
                            cos,
                            scale,
                            width: f64::from(width),
                            height: f64::from(height),
                        });
                    }
                }
                _ => {}
            }
        }
        if !cropped {
            cut(&mut steps, &mut width, &mut height);
        }
        // A quarter turn clockwise is what orientation 6 asks for.
        steps.push(Step::Orient([1, 6, 3, 8][usize::from(edits.rotation % 4)]));
        Placement { steps }
    }

    /// Where a face of the ini is on the picture shown: left, top, right,
    /// bottom as fractions of it. `None` for a face the crop left out,
    /// which is one whose middle is no longer in the picture; one that is
    /// partly cut ends at the edge.
    #[must_use]
    pub fn to_shown(&self, rect: Rect64) -> Option<[f32; 4]> {
        let (left, top, right, bottom) = rect.to_fractions();
        let start = Area::of([left, top, right, bottom]);
        let area = self
            .steps
            .iter()
            .fold(start, |area, step| step.forward(area));
        let inside = |at: f64| (0.0..=1.0).contains(&at);
        (inside(area.x) && inside(area.y)).then(|| area.edges().map(|edge| edge.clamp(0.0, 1.0)))
    }

    /// The ini's rectangle for a part of the picture shown, given as
    /// [`Placement::to_shown`] gives it.
    #[must_use]
    pub fn from_shown(&self, rect: [f32; 4]) -> Rect64 {
        let start = Area::of(rect);
        let area = self
            .steps
            .iter()
            .rev()
            .fold(start, |area, step| step.back(area));
        let [left, top, right, bottom] = area.edges();
        Rect64::from_fractions(left, top, right, bottom)
    }
}

/// How a head, as Picasa framed one, relates to the face a detector
/// frames in it, from the eyebrows to the chin: so many times as wide and
/// as tall, and its middle so much of the face's height further up.
///
/// The source is thin and should be known for what it is: one face of one
/// photo of one real library, which Picasa had found and `YuNet` found
/// again, 0.644 as wide and 0.714 as tall as Picasa's rectangle and with
/// its middle 0.09 of its own height lower. (It was also 0.07 of its
/// width to one side, which is taken for the turn of that one head: a
/// head has no side it leans to on the whole.) What speaks for the
/// numbers beyond that face is the shape they give. `YuNet`'s rectangles
/// are about 0.77 as wide as tall in pixels, so the grown ones are about
/// 0.85, and the 46,900 rectangles of the library mentioned above are
/// 0.83 on its usual photos. The public descriptions of the ini say how
/// a rectangle is written and nothing of how Picasa sized one.
pub const HEAD_WIDTH: f32 = 1.55;
pub const HEAD_HEIGHT: f32 = 1.40;
pub const HEAD_RISE: f32 = 0.09;

/// The rectangle Picasa would have drawn for a face a detector found:
/// the head around it, as far as the picture goes. Both as left, top,
/// right, bottom in fractions of the upright picture.
///
/// This is the one place where a found face gets the rectangle it is
/// framed with, compared with the ini's by, and written with once it has
/// a name. What the detector said is kept as it said it, so the numbers
/// above can change without a photo being looked at again.
#[must_use]
pub fn head(face: [f32; 4]) -> [f32; 4] {
    let [left, top, right, bottom] = face;
    let (width, height) = (right - left, bottom - top);
    let (middle_x, middle_y) = (
        f32::midpoint(left, right),
        f32::midpoint(top, bottom) - height * HEAD_RISE,
    );
    let (half_width, half_height) = (width * HEAD_WIDTH / 2.0, height * HEAD_HEIGHT / 2.0);
    [
        middle_x - half_width,
        middle_y - half_height,
        middle_x + half_width,
        middle_y + half_height,
    ]
    .map(|edge| edge.clamp(0.0, 1.0))
}

/// How much of the area two rectangles cover together they share: 0 for
/// rectangles apart, 1 for the same one. Both as left, top, right, bottom.
#[must_use]
pub fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let across = (a[2].min(b[2]) - a[0].max(b[0])).max(0.0);
    let down = (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let area = |r: [f32; 4]| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
    let shared = across * down;
    let covered = area(a) + area(b) - shared;
    if covered > 0.0 { shared / covered } else { 0.0 }
}

/// Whether two rectangles of the same picture mark the same face: each
/// has the middle of the other inside it.
///
/// Not a share of area, because the rectangles of one face differ too
/// much in size for that: Picasa framed the head, a detector frames from
/// the eyebrows to the chin, and a box drawn by hand is anything. Two
/// heads side by side have their middles a head apart, which is outside
/// each other's rectangle.
#[must_use]
pub fn same_face(a: Rect64, b: Rect64) -> bool {
    let middle = |r: Rect64| {
        (
            u32::midpoint(u32::from(r.left), u32::from(r.right)),
            u32::midpoint(u32::from(r.top), u32::from(r.bottom)),
        )
    };
    let holds = |r: Rect64, (x, y): (u32, u32)| {
        (u32::from(r.left)..=u32::from(r.right)).contains(&x)
            && (u32::from(r.top)..=u32::from(r.bottom)).contains(&y)
    };
    holds(a, middle(b)) && holds(b, middle(a))
}
