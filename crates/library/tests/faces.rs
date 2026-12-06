//! Where the face rectangles of the ini fall on the picture as shown,
//! checked against the pictures the renderer itself makes.

use image::metadata::Orientation;
use image::{DynamicImage, Rgb, RgbImage};
use mosaic_library::Edits;
use mosaic_library::faces::{self, Placement};
use picasa_format::{Filter, Rect64};

const MARK: Rgb<u8> = Rgb([250, 20, 20]);

/// A face well off the middle, so that a flip or a turn the wrong way
/// puts it somewhere else.
fn face() -> Rect64 {
    Rect64::from_fractions(0.1, 0.2, 0.3, 0.65)
}

/// A picture as a file would store it, with a face painted on it.
fn stored(face: Rect64) -> DynamicImage {
    let (width, height) = (240, 160);
    let (x, y, w, h) = face.to_pixels(width, height);
    DynamicImage::ImageRgb8(RgbImage::from_fn(width, height, |px, py| {
        if (x..x + w).contains(&px) && (y..y + h).contains(&py) {
            MARK
        } else {
            Rgb([90, 120, 150])
        }
    }))
}

/// The edges of the painted face in a picture: left, top, right, bottom.
fn painted(img: &RgbImage) -> Option<[f32; 4]> {
    let marked = img.enumerate_pixels().filter(|(_, _, pixel)| {
        let [r, g, b] = pixel.0;
        r > 200 && g < 80 && b < 80
    });
    let mut edges: Option<[u32; 4]> = None;
    for (x, y, _) in marked {
        let [l, t, r, b] = edges.unwrap_or([x, y, x, y]);
        edges = Some([l.min(x), t.min(y), r.max(x), b.max(y)]);
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "pixel positions of a small picture"
    )]
    edges.map(|[l, t, r, b]| [l as f32, t as f32, (r + 1) as f32, (b + 1) as f32])
}

/// The picture the app shows for a file with this orientation and edits,
/// and where the placement says the face is on it, in pixels.
fn shown(orientation: u8, edits: &Edits) -> (RgbImage, Option<[f32; 4]>) {
    shown_face(face(), orientation, edits)
}

fn shown_face(face: Rect64, orientation: u8, edits: &Edits) -> (RgbImage, Option<[f32; 4]>) {
    let mut upright = stored(face);
    upright.apply_orientation(Orientation::from_exif(orientation).unwrap());
    let placement = Placement::new(orientation, edits, (upright.width(), upright.height()));
    let img = edits.apply(upright).into_rgb8();
    #[expect(clippy::cast_precision_loss, reason = "pixel sizes of a small picture")]
    let (width, height) = (img.width() as f32, img.height() as f32);
    let placed = placement
        .to_shown(face)
        .map(|[l, t, r, b]| [l * width, t * height, r * width, b * height]);
    (img, placed)
}

fn assert_close(placed: [f32; 4], found: [f32; 4], within: f32, what: &str) {
    for (a, b) in placed.iter().zip(found) {
        assert!(
            (a - b).abs() <= within,
            "{what}: placed {placed:?}, painted {found:?}"
        );
    }
}

fn crop(left: f32, top: f32, right: f32, bottom: f32) -> Rect64 {
    Rect64::from_fractions(left, top, right, bottom)
}

#[test]
fn every_exif_orientation_and_every_rotation() {
    for orientation in 1..=8 {
        for rotation in 0..4 {
            let edits = Edits {
                rotation,
                ..Edits::default()
            };
            let (img, placed) = shown(orientation, &edits);
            let what = format!("orientation {orientation}, rotate({rotation})");
            let placed = placed.unwrap_or_else(|| panic!("{what}: not placed"));
            assert_close(placed, painted(&img).expect("painted"), 0.6, &what);

            let placement = Placement::new(orientation, &edits, (240, 160));
            let back = placement.from_shown(placement.to_shown(face()).unwrap());
            assert_eq!(back, face(), "{what}");
        }
    }
}

#[test]
fn a_crop_moves_the_faces_and_leaves_some_out() {
    // The crop is relative to the upright picture, the face to the file.
    for orientation in 1..=8 {
        for rotation in 0..4 {
            let what = format!("orientation {orientation}, rotate({rotation})");
            let around = crop(0.04, 0.06, 0.97, 0.93);
            for edits in [
                Edits {
                    filters: vec![Filter::crop64(around)],
                    rotation,
                    ..Edits::default()
                },
                // Some files have their crop only in the key.
                Edits {
                    fallback_crop: Some(around),
                    rotation,
                    ..Edits::default()
                },
            ] {
                let (img, placed) = shown(orientation, &edits);
                let placed = placed.unwrap_or_else(|| panic!("{what}: not placed"));
                assert_close(placed, painted(&img).expect("painted"), 1.6, &what);
            }
        }
    }

    // With the file as it is, the face is in the left third, above the middle.
    let cut = |rect: Rect64| Edits {
        filters: vec![Filter::crop64(rect)],
        rotation: 1,
        ..Edits::default()
    };
    let (img, placed) = shown(1, &cut(crop(0.5, 0.0, 1.0, 1.0)));
    assert_eq!(painted(&img), None);
    assert_eq!(placed, None);

    // Cut through the face, it ends where the picture does.
    let (img, placed) = shown(1, &cut(crop(0.15, 0.0, 1.0, 0.6)));
    assert_close(placed.unwrap(), painted(&img).unwrap(), 1.6, "partly cut");
    // Its middle outside, it is not shown though a sliver of it is there.
    let (img, placed) = shown(1, &cut(crop(0.25, 0.0, 1.0, 1.0)));
    assert!(painted(&img).is_some());
    assert_eq!(placed, None);
}

#[test]
fn straighten_carries_the_faces_along() {
    let middle = |[l, t, r, b]: [f32; 4]| (f32::midpoint(l, r), f32::midpoint(t, b));
    // Far enough from the edge that straightening does not push it out.
    let face = Rect64::from_fractions(0.3, 0.25, 0.42, 0.55);
    for orientation in [1, 6, 7] {
        for rotation in [0, 3] {
            for amount in [-0.8, 0.5] {
                let tilt = Filter::with_args("tilt", [format!("{amount:.6}")]);
                let around = Filter::crop64(crop(0.04, 0.06, 0.97, 0.93));
                for filters in [
                    vec![tilt.clone()],
                    // Straightened and then cropped, and the other way round.
                    vec![tilt.clone(), around.clone()],
                    vec![around.clone(), tilt.clone()],
                ] {
                    let edits = Edits {
                        filters,
                        rotation,
                        ..Edits::default()
                    };
                    let what = format!(
                        "orientation {orientation}, rotate({rotation}), {amount}: {edits:?}"
                    );
                    let (img, placed) = shown_face(face, orientation, &edits);
                    let placed = placed.unwrap_or_else(|| panic!("{what}: not placed"));
                    let found = painted(&img).expect("painted");
                    // The painted face leans now, so its corners reach
                    // further than the level box drawn for it: the middles
                    // are what must agree.
                    let (a, b) = (middle(placed), middle(found));
                    assert!(
                        (a.0 - b.0).abs() < 2.5 && (a.1 - b.1).abs() < 2.5,
                        "{what}: placed {placed:?}, painted {found:?}"
                    );
                    assert!(placed[2] - placed[0] <= found[2] - found[0] + 1.0, "{what}");

                    let upright = if (5..=8).contains(&orientation) {
                        (160, 240)
                    } else {
                        (240, 160)
                    };
                    let placement = Placement::new(orientation, &edits, upright);
                    let back = placement.from_shown(placement.to_shown(face).unwrap());
                    for (a, b) in [
                        (back.left, face.left),
                        (back.top, face.top),
                        (back.right, face.right),
                        (back.bottom, face.bottom),
                    ] {
                        assert!(a.abs_diff(b) <= 2, "{what}: {back:?}");
                    }
                }
            }
        }
    }
}

/// The faces of three real JPEGs from picasa2digikam's tests
/// (`rect64_test.py`): what Picasa wrote for each, the size of the upright
/// picture, and where digiKam, which keeps faces relative to the upright
/// picture, has the same face: x, y, width, height.
#[test]
fn faces_picasa_wrote_for_turned_jpegs_are_where_digikam_has_them() {
    type Case = (u8, &'static str, (f32, f32), [f32; 4], f32);
    let cases: [Case; 3] = [
        // Checked there against the picture itself; digiKam's own
        // detection found a smaller box inside this one.
        (
            3,
            "59c75b558ae3a9c6",
            (4608., 3456.),
            [2108., 1164., 883., 1058.],
            3.,
        ),
        // The other two are faces marked by hand in digiKam.
        (
            6,
            "34009caa6232b668",
            (4912., 3264.),
            [1405., 661., 476., 582.],
            25.,
        ),
        (
            8,
            "8d22b337991ec231",
            (3264., 4912.),
            [2291., 1975., 183., 229.],
            10.,
        ),
    ];
    for (orientation, rect, (width, height), [x, y, w, h], within) in cases {
        let [left, top, right, bottom] = faces::upright(orientation, Rect64::parse(rect).unwrap());
        let placed = [left * width, top * height, right * width, bottom * height];
        assert_close(
            placed,
            [x, y, x + w, y + h],
            within,
            &format!("orientation {orientation}"),
        );
    }
}

#[test]
fn a_face_found_on_the_upright_picture_is_written_for_the_file() {
    for orientation in 1..=8 {
        let upright = faces::upright(orientation, face());
        assert_eq!(faces::from_upright(orientation, upright), face());
    }
    // Orientation 6 is shown a quarter turn clockwise: the left of the
    // file is the top of the picture.
    let [left, top, right, bottom] = faces::upright(6, face());
    assert!((left - 0.35).abs() < 0.001 && (right - 0.8).abs() < 0.001);
    assert!((top - 0.1).abs() < 0.001 && (bottom - 0.3).abs() < 0.001);
}
