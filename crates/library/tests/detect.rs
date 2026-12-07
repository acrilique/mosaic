//! The face detector on real photographs (see `fixtures/faces/SOURCES.txt`
//! for where they are from), and what is kept of what it finds.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use image::RgbImage;
use mosaic_library::detect::{self, Detection, Detector, Scanned};
use mosaic_library::faces;
use mosaic_library::scan::{Photo, Stamp};
use mosaic_library::{FaceCache, Folder};
use picasa_format::Rect64;
use sha2::{Digest as _, Sha256};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/faces")
        .join(name)
}

fn picture(name: &str) -> RgbImage {
    image::open(fixture(name)).unwrap().into_rgb8()
}

fn detector() -> &'static Detector {
    Detector::shared().unwrap()
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mosaic-detect-{name}-{}", std::process::id()));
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

fn middle(rect: [f32; 4]) -> (f32, f32) {
    (
        f32::midpoint(rect[0], rect[2]),
        f32::midpoint(rect[1], rect[3]),
    )
}

/// Whether one of the faces found is about where a face is known to be.
fn found_at(found: &[Detection], x: f32, y: f32) -> bool {
    found.iter().any(|face| {
        let (face_x, face_y) = middle(face.rect);
        (face_x - x).abs() < 0.02 && (face_y - y).abs() < 0.03
    })
}

/// The eyes above the nose above the mouth, and all of it inside the
/// rectangle, or just beside it: the nose of a face seen from the side
/// sticks out.
fn assert_a_face(face: &Detection) {
    let [right_eye, left_eye, nose, right_mouth, left_mouth] = face.landmarks;
    assert!(right_eye[1] < nose[1] && left_eye[1] < nose[1], "{face:?}");
    assert!(
        nose[1] < right_mouth[1] && nose[1] < left_mouth[1],
        "{face:?}"
    );
    let margin = (face.rect[2] - face.rect[0]) / 4.0;
    for [x, y] in face.landmarks {
        assert!(
            (face.rect[0] - margin..face.rect[2] + margin).contains(&x)
                && (face.rect[1]..face.rect[3]).contains(&y),
            "{face:?}"
        );
    }
    assert!(face.rect[0] < face.rect[2] && face.rect[1] < face.rect[3]);
    assert!((detect::THRESHOLD..=1.0).contains(&face.score));
}

#[test]
fn the_network_is_the_file_the_opencv_zoo_publishes() {
    // https://github.com/opencv/opencv_zoo/raw/main/models/face_detection_yunet/face_detection_yunet_2026may.onnx
    assert_eq!(detect::MODEL.len(), 229_738);
    let digest = Sha256::digest(detect::MODEL);
    let hex = digest.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    assert_eq!(
        hex,
        "ebafce4e3c118d6554634be5c27ab333b4c047a9a8c3faf1d7cf93101c22f0f0"
    );
    assert!(detect::MODEL_LICENCE.starts_with("MIT License\n\nCopyright (c) 2020 Shiqi Yu"));
}

#[test]
fn finds_the_faces_of_a_few_people() {
    let found = detector().detect(&picture("five.jpg")).unwrap();
    assert_eq!(found.len(), 5, "{found:?}");
    for (x, y) in [
        (0.219, 0.149),
        (0.289, 0.160),
        (0.426, 0.233),
        (0.547, 0.218),
        (0.629, 0.172),
    ] {
        assert!(found_at(&found, x, y), "none at {x} {y}: {found:?}");
    }
    for face in &found {
        assert_a_face(face);
        let (width, height) = (face.rect[2] - face.rect[0], face.rect[3] - face.rect[1]);
        assert!((0.03..0.06).contains(&width), "{face:?}");
        assert!((0.05..0.12).contains(&height), "{face:?}");
    }
    // The surest first.
    assert!(found.windows(2).all(|pair| pair[0].score >= pair[1].score));
}

#[test]
fn finds_one_large_face() {
    let found = detector().detect(&picture("portrait.jpg")).unwrap();
    let [face] = found.as_slice() else {
        panic!("one face: {found:?}");
    };
    assert_a_face(face);
    // Not seen from the side: the person's right is on the picture's left.
    let [right_eye, left_eye, _, right_mouth, left_mouth] = face.landmarks;
    assert!(right_eye[0] < left_eye[0], "{face:?}");
    assert!(right_mouth[0] < left_mouth[0], "{face:?}");
    for (edge, expected) in face.rect.iter().zip([0.148, 0.205, 0.570, 0.548]) {
        assert!((edge - expected).abs() < 0.04, "{face:?}");
    }
    assert!(face.score > 0.8, "{face:?}");
}

#[test]
fn finds_the_small_faces_of_a_group() {
    // Twenty-nine people in three rows, each face some twenty pixels
    // wide: the ones a stricter threshold loses.
    let found = detector().detect(&picture("group.jpg")).unwrap();
    assert_eq!(found.len(), 29, "{found:?}");
    for face in &found {
        assert_a_face(face);
        assert!((0.3..0.65).contains(&middle(face.rect).1), "{face:?}");
    }
}

#[test]
fn finds_no_face_where_there_is_none() {
    // The lower half of the five: suits, hands, shoes and a balustrade.
    let whole = picture("five.jpg");
    let (width, height) = whole.dimensions();
    let below = image::imageops::crop_imm(&whole, 0, height * 45 / 100, width, height * 55 / 100);
    let found = detector().detect(&below.to_image()).unwrap();
    assert_eq!(found, [], "the lower half");

    let drawn = RgbImage::from_fn(320, 240, |x, y| {
        let sun = (i64::from(x) - 220).pow(2) + (i64::from(y) - 70).pow(2) < 30 * 30;
        if sun {
            image::Rgb([250, 230, 150])
        } else {
            let shade = |at: u32| u8::try_from(at / 2).unwrap_or(u8::MAX);
            image::Rgb([shade(x), 120, shade(y)])
        }
    });
    assert_eq!(detector().detect(&drawn).unwrap(), [], "a drawn picture");
    assert_eq!(detector().detect(&RgbImage::new(0, 0)).unwrap(), []);
    // Smaller than one cell of the network.
    assert_eq!(detector().detect(&RgbImage::new(5, 3)).unwrap(), []);
}

#[test]
fn a_picture_is_shrunk_but_never_enlarged() {
    let bytes = std::fs::read(fixture("portrait.jpg")).unwrap();
    let (small, orientation) = detect::load_small(&bytes, detect::INPUT).unwrap();
    assert_eq!((small.dimensions(), orientation), ((300, 494), 1));
    let (smaller, _) = detect::load_small(&bytes, 200).unwrap();
    assert_eq!(smaller.dimensions(), (121, 200));

    // Enlarged four times by hand, the photo gives the same face as at
    // its own size: it was brought back down, not looked at larger.
    let own = detector().detect(&small).unwrap();
    let large = image::imageops::resize(&small, 1200, 1976, image::imageops::FilterType::Triangle);
    let from_large = detector().detect(&large).unwrap();
    assert_eq!((own.len(), from_large.len()), (1, 1));
    assert!(faces::overlap(own[0].rect, from_large[0].rect) > 0.85);

    // A face too small to be told from anything else is left out, the
    // same face a little larger is not.
    let five = picture("five.jpg");
    let tiny = image::imageops::thumbnail(&five, 110, 80);
    assert_eq!(detector().detect(&tiny).unwrap(), [], "four pixels wide");
    let small = image::imageops::thumbnail(&five, 240, 174);
    assert_eq!(detector().detect(&small).unwrap().len(), 5, "nine pixels");
}

/// A JPEG's bytes with the EXIF of a camera held on its side put in: the
/// picture is stored lying down, to be turned a quarter clockwise.
fn held_sideways(jpeg: &[u8]) -> Vec<u8> {
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    exif.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0");
    exif.extend(b"\0\0\0\0");
    let mut out = jpeg[..2].to_vec();
    out.extend([0xff, 0xe1]);
    out.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
    out.extend(exif);
    out.extend(&jpeg[2..]);
    out
}

#[test]
fn a_face_of_a_turned_photo_is_placed_in_the_file_as_stored() {
    let dir = TempDir::new("turned");
    let upright = picture("portrait.jpg");
    let expected = detector().detect(&upright).unwrap()[0];

    // The same photo as a camera held on its side stores it.
    let lying = image::imageops::rotate270(&upright);
    assert_eq!(lying.dimensions(), (494, 300));
    let plain = dir.0.join("plain.jpg");
    lying.save(&plain).unwrap();
    let turned = dir.0.join("turned.jpg");
    std::fs::write(&turned, held_sideways(&std::fs::read(&plain).unwrap())).unwrap();

    let scanned = detector().scan(&turned).unwrap();
    assert_eq!(scanned.orientation, 6);
    let [face] = scanned.faces.as_slice() else {
        panic!("one face: {scanned:?}");
    };
    // Seen upright, it is the face of the upright photo.
    assert!(faces::overlap(face.rect, expected.rect) > 0.8, "{face:?}");
    assert_a_face(face);

    // In the file the head lies on its side: what was down the upright
    // picture is across the stored one, and its right edge is the top.
    let [left, top, right, bottom] = faces::head(expected.rect);
    let stored = face.stored_rect(scanned.orientation);
    let (stored_left, stored_top, stored_right, stored_bottom) = stored.to_fractions();
    for (found, wanted) in [
        (stored_left, top),
        (stored_top, 1.0 - right),
        (stored_right, bottom),
        (stored_bottom, 1.0 - left),
    ] {
        assert!((found - wanted).abs() < 0.03, "{stored:?} for {expected:?}");
    }
    // And that rectangle, cut out of the stored picture, is the head:
    // stood up again, the detector finds the face in the middle of the
    // cut, as much smaller than it as a face is than a head.
    let (x, y, width, height) = stored.to_pixels(lying.width(), lying.height());
    let cut = image::imageops::crop_imm(&lying, x, y, width, height).to_image();
    let stood = image::imageops::rotate90(&cut);
    let again = detector().detect(&stood).unwrap();
    assert_eq!(again.len(), 1, "{again:?}");
    let filled = again[0].rect;
    let (width, height) = (filled[2] - filled[0], filled[3] - filled[1]);
    assert!((0.5..0.8).contains(&width), "{again:?}");
    assert!((0.55..0.85).contains(&height), "{again:?}");
    assert!(faces::same_face(
        Rect64::from_fractions(0.0, 0.0, 1.0, 1.0),
        again[0].stored_rect(1)
    ));
    // Back from the ini's rectangle to the upright picture.
    let back = faces::upright(scanned.orientation, stored);
    assert!(faces::overlap(back, faces::head(face.rect)) > 0.98);

    // Without the EXIF the same file is a face on its side, which is
    // not looked for: photos are looked at the way they are shown.
    let lying_down = detector().scan(&plain).unwrap();
    assert_eq!(lying_down.orientation, 1);
}

#[test]
fn what_is_not_a_picture_says_so() {
    let dir = TempDir::new("broken");
    let missing = detector().scan(&dir.0.join("gone.jpg"));
    assert!(matches!(missing, Err(detect::ScanError::Unreadable(_))));
    let broken = dir.0.join("broken.jpg");
    std::fs::write(&broken, b"\xff\xd8\xff not a picture").unwrap();
    let scanned = detector().scan(&broken);
    assert!(matches!(scanned, Err(detect::ScanError::Undecodable(_))));
    // Other formats go through the decoder of everything else.
    let png = dir.0.join("five.png");
    picture("five.jpg").save(&png).unwrap();
    assert_eq!(detector().scan(&png).unwrap().faces.len(), 5);
    // And a JPEG without colours through the quick one.
    assert_eq!(
        detector().scan(&fixture("group.jpg")).unwrap().faces.len(),
        29
    );
}

#[test]
fn rectangles_of_one_face_are_told_from_those_of_two() {
    let rect = |l, t, r, b| Rect64::from_fractions(l, t, r, b);
    let found = rect(0.40, 0.30, 0.50, 0.44);
    // Picasa's, larger and reaching higher; one drawn by hand around the
    // whole head; the face itself.
    assert!(faces::same_face(found, rect(0.38, 0.25, 0.53, 0.46)));
    assert!(faces::same_face(found, rect(0.33, 0.18, 0.58, 0.52)));
    assert!(faces::same_face(found, found));
    // The neighbour, cheek to cheek, and a face behind, half hidden.
    assert!(!faces::same_face(found, rect(0.50, 0.30, 0.60, 0.44)));
    assert!(!faces::same_face(found, rect(0.46, 0.22, 0.54, 0.33)));
    assert!(faces::overlap([0.0, 0.0, 0.5, 0.5], [0.25, 0.0, 0.75, 0.5]) - 1.0 / 3.0 < 1e-6);
    assert!(faces::overlap([0.0, 0.0, 0.2, 0.2], [0.5, 0.5, 0.7, 0.7]).abs() < f32::EPSILON);

    // In a real group no head is taken for its neighbour's, nor for the
    // face in it that the detector framed for the neighbour.
    for name in ["group.jpg", "five.jpg"] {
        let found = detector().detect(&picture(name)).unwrap();
        let tight = |face: &Detection| faces::from_upright(1, face.rect);
        for (n, a) in found.iter().enumerate() {
            assert!(faces::same_face(a.stored_rect(1), tight(a)));
            for b in &found[n + 1..] {
                assert!(!faces::same_face(a.stored_rect(1), b.stored_rect(1)));
                assert!(!faces::same_face(a.stored_rect(1), tight(b)));
                assert!(!faces::same_face(tight(a), b.stored_rect(1)));
            }
        }
    }
}

#[test]
fn a_found_face_is_framed_as_picasa_framed_a_head() {
    // Wider and taller by the factors, about a middle a little higher.
    let face = [0.40, 0.30, 0.50, 0.50];
    let [left, top, right, bottom] = faces::head(face);
    assert!((right - left - 0.1 * faces::HEAD_WIDTH).abs() < 1e-5);
    assert!((bottom - top - 0.2 * faces::HEAD_HEIGHT).abs() < 1e-5);
    assert!((f32::midpoint(left, right) - 0.45).abs() < 1e-5);
    let rise = 0.40 - f32::midpoint(top, bottom);
    assert!((rise - 0.2 * faces::HEAD_RISE).abs() < 1e-5);
    // More above the face than below it: the forehead and the hair.
    assert!(top < 0.30 && 0.30 - top > bottom - 0.50 && bottom > 0.50);
    // At the edge of the picture the head ends with it.
    assert_eq!(faces::head([0.0, 0.0, 0.1, 0.1])[..2], [0.0, 0.0]);
    assert_eq!(faces::head([0.95, 0.9, 1.0, 1.0])[2..], [1.0, 1.0]);

    // On real faces: whole heads, about 0.85 as wide as tall in pixels
    // as Picasa's are, and what is written is that rectangle while what
    // the detector said stays as it was.
    let photo = picture("portrait.jpg");
    let found = detector().detect(&photo).unwrap();
    let head = found[0].stored_rect(1);
    let (x, y, width, height) = head.to_pixels(photo.width(), photo.height());
    #[expect(clippy::cast_precision_loss, reason = "sizes of a small picture")]
    let shape = width as f32 / height as f32;
    assert!((0.75..0.95).contains(&shape), "{width} by {height}");
    let (raw_x, raw_y, raw_width, raw_height) =
        faces::from_upright(1, found[0].rect).to_pixels(photo.width(), photo.height());
    assert!(x < raw_x && y < raw_y);
    assert!(x + width > raw_x + raw_width && y + height > raw_y + raw_height);
    assert!(y < photo.height() / 5, "the forehead and hair are in: {y}");
}

fn stamp(seconds: u64, size: u64) -> Stamp {
    Stamp {
        modified: SystemTime::UNIX_EPOCH + Duration::new(seconds, 123_456_789),
        size,
    }
}

fn photo(path: &str, stamp: Stamp) -> Photo {
    let path = PathBuf::from(path);
    Photo {
        file_name: path.file_name().unwrap().to_string_lossy().into_owned(),
        path,
        modified: stamp.modified,
        size: stamp.size,
        original: None,
        embedded: None,
    }
}

fn scanned(faces: usize) -> Scanned {
    #[expect(clippy::cast_precision_loss, reason = "a handful of made-up faces")]
    let face = |n: usize| Detection {
        rect: [0.1 * n as f32, 0.2, 0.1 * n as f32 + 0.05, 0.3],
        landmarks: [
            [0.11, 0.22],
            [0.14, 0.22],
            [0.125, 0.25],
            [0.11, 0.28],
            [0.14, 0.28],
        ],
        score: 0.9 - 0.01 * n as f32,
    };
    Scanned {
        orientation: 6,
        faces: (0..faces).map(face).collect(),
    }
}

#[test]
fn what_was_found_is_kept_and_added_to() {
    let dir = TempDir::new("cache");
    let file = dir.0.join("nested/faces.bin");
    let (a, b) = (stamp(1000, 10), stamp(2000, 20));
    let mut cache = FaceCache::open(file.clone());
    assert!(cache.is_empty());
    cache.insert("/p/a.jpg".into(), a, scanned(2));
    cache.insert("/p/b.jpg".into(), b, scanned(0));
    // In memory at once, in the file when asked.
    assert_eq!(cache.get(&photo("/p/a.jpg", a)), Some(&scanned(2)));
    assert!(!file.exists());
    cache.flush().unwrap();
    let first = std::fs::read(&file).unwrap();

    let mut cache = FaceCache::open(file.clone());
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.get(&photo("/p/a.jpg", a)), Some(&scanned(2)));
    // A photo with no faces is known to have none, which is not the
    // same as not having been looked at.
    assert_eq!(cache.get(&photo("/p/b.jpg", b)), Some(&scanned(0)));
    assert_eq!(cache.get(&photo("/p/c.jpg", b)), None);
    // Another file under the same name was not looked at.
    assert_eq!(cache.get(&photo("/p/a.jpg", stamp(1000, 11))), None);
    assert_eq!(cache.get(&photo("/p/a.jpg", stamp(1001, 10))), None);

    // What comes later is put after what is there, which stays as it is.
    cache.insert("/p/c.jpg".into(), a, scanned(1));
    cache.insert("/p/a.jpg".into(), stamp(1001, 10), scanned(3));
    cache.flush().unwrap();
    cache.flush().unwrap();
    let second = std::fs::read(&file).unwrap();
    assert!(second.len() > first.len() && second.starts_with(&first));
    let mut cache = FaceCache::open(file.clone());
    assert_eq!(cache.len(), 3);
    // The later answer for a photo is the one that counts.
    assert_eq!(
        cache.get(&photo("/p/a.jpg", stamp(1001, 10))),
        Some(&scanned(3))
    );

    // A photo renamed as it is keeps what was found in it.
    cache.moved(Path::new("/p/c.jpg"), Path::new("/q/d.jpg"));
    assert_eq!(cache.get(&photo("/p/c.jpg", a)), None);
    assert_eq!(cache.get(&photo("/q/d.jpg", a)), Some(&scanned(1)));
    cache.flush().unwrap();
    let cache = FaceCache::open(file.clone());
    assert_eq!(cache.get(&photo("/q/d.jpg", a)), Some(&scanned(1)));

    // A photo that is no more is let go of, in the file too.
    let mut cache = FaceCache::open(file.clone());
    cache.forget(&["/p/b.jpg".into(), "/p/never.jpg".into()]);
    assert_eq!(cache.get(&photo("/p/b.jpg", b)), None);
    let mut paths: Vec<&Path> = cache.paths().collect();
    paths.sort();
    assert_eq!(paths, [Path::new("/p/a.jpg"), Path::new("/q/d.jpg")]);
    cache.flush().unwrap();
    let mut cache = FaceCache::open(file.clone());
    assert_eq!(cache.len(), 2);
    cache.insert("/p/b.jpg".into(), b, scanned(0));
    cache.flush().unwrap();

    // Another detector has no use for what this one found, and what it
    // finds takes its place.
    let mut newer = FaceCache::open_for(file.clone(), detect::VERSION + 1);
    assert!(newer.is_empty());
    newer.insert("/p/a.jpg".into(), stamp(1001, 10), scanned(1));
    newer.flush().unwrap();
    let newer = FaceCache::open_for(file.clone(), detect::VERSION + 1);
    assert_eq!(newer.len(), 1);
    assert_eq!(FaceCache::open(file).len(), 3);
}

#[test]
fn a_damaged_cache_loses_only_what_is_damaged() {
    let dir = TempDir::new("damaged");
    let file = dir.0.join("faces.bin");
    let at = stamp(1000, 10);
    let mut cache = FaceCache::open(file.clone());
    cache.insert("/p/a.jpg".into(), at, scanned(2));
    cache.flush().unwrap();
    let one = std::fs::read(&file).unwrap().len();
    cache.insert("/p/b.jpg".into(), at, scanned(1));
    cache.insert("/p/c.jpg".into(), at, scanned(1));
    cache.flush().unwrap();
    let whole = std::fs::read(&file).unwrap();

    // Cut short in the middle of a record, as by a crash while writing.
    std::fs::write(&file, &whole[..whole.len() - 7]).unwrap();
    let mut cache = FaceCache::open(file.clone());
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.get(&photo("/p/c.jpg", at)), None);
    // What is found next is written over the half record, not after it.
    cache.insert("/p/d.jpg".into(), at, scanned(4));
    cache.flush().unwrap();
    let cache = FaceCache::open(file.clone());
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.get(&photo("/p/d.jpg", at)), Some(&scanned(4)));

    // A byte gone wrong in the second record: the first is still good.
    let mut bad = whole.clone();
    bad[one + 20] ^= 0x40;
    std::fs::write(&file, &bad).unwrap();
    let cache = FaceCache::open(file.clone());
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.get(&photo("/p/a.jpg", at)), Some(&scanned(2)));

    // A length that says the record is longer than the file.
    let mut bad = whole[..one].to_vec();
    bad.extend(u32::MAX.to_le_bytes());
    bad.extend([0; 40]);
    std::fs::write(&file, &bad).unwrap();
    assert_eq!(FaceCache::open(file.clone()).len(), 1);

    // Something else altogether, or nothing: an empty cache, and the
    // next thing found starts the file again.
    for rubbish in [&b"not a cache at all"[..], &b""[..], &whole[..9]] {
        std::fs::write(&file, rubbish).unwrap();
        let mut cache = FaceCache::open(file.clone());
        assert!(cache.is_empty());
        cache.insert("/p/e.jpg".into(), at, scanned(1));
        cache.flush().unwrap();
        let cache = FaceCache::open(file.clone());
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get(&photo("/p/e.jpg", at)), Some(&scanned(1)));
    }
}

#[test]
fn a_cache_mostly_superseded_is_written_afresh() {
    let dir = TempDir::new("compact");
    let file = dir.0.join("faces.bin");
    let mut cache = FaceCache::open(file.clone());
    // The same few photos looked at again and again, as after edits.
    for round in 0..300 {
        for n in 0..5 {
            let path = PathBuf::from(format!("/p/{n}.jpg"));
            cache.insert(path, stamp(round, 10), scanned(2));
        }
        cache.flush().unwrap();
    }
    let grown = std::fs::metadata(&file).unwrap().len();
    let cache = FaceCache::open(file.clone());
    assert_eq!(cache.len(), 5);
    let compact = std::fs::metadata(&file).unwrap().len();
    assert!(compact * 100 < grown, "{compact} of {grown}");
    let cache = FaceCache::open(file);
    assert_eq!(cache.len(), 5);
    assert_eq!(
        cache.get(&photo("/p/3.jpg", stamp(299, 10))),
        Some(&scanned(2))
    );
}

/// The whole way a library goes: scanned, looked at, and kept.
#[test]
fn a_folder_is_looked_through_once() {
    let dir = TempDir::new("folder");
    let photos = dir.0.join("photos");
    std::fs::create_dir_all(&photos).unwrap();
    for name in ["five.jpg", "portrait.jpg"] {
        std::fs::copy(fixture(name), photos.join(name)).unwrap();
    }
    let folders: Vec<Folder> = mosaic_library::scan(&photos);
    let file = dir.0.join("faces.bin");
    let mut cache = FaceCache::open(file.clone());
    for photo in &folders[0].photos {
        assert_eq!(cache.get(photo), None);
        let found = detector().scan(&photo.path).unwrap();
        let stamp = Stamp {
            modified: photo.modified,
            size: photo.size,
        };
        cache.insert(photo.path.clone(), stamp, found);
    }
    cache.flush().unwrap();
    let cache = FaceCache::open(file);
    let counts: Vec<usize> = folders[0]
        .photos
        .iter()
        .map(|photo| cache.get(photo).unwrap().faces.len())
        .collect();
    assert_eq!(counts, [5, 1]);
    // The five landmarks of each face are kept, for telling whose it is.
    let kept = &cache.get(&folders[0].photos[1]).unwrap().faces[0];
    assert_a_face(kept);
}
