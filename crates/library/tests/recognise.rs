//! What tells faces apart, on real photographs (see
//! `fixtures/faces/SOURCES.txt` for where they are from), and what is
//! kept of what it says.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use image::{Rgb, RgbImage};
use mosaic_library::FaceCache;
use mosaic_library::detect::{self, Detection, Detector, Scanned};
use mosaic_library::recognise::{self, Embedding, Looked, Recogniser};
use mosaic_library::scan::{Photo, Stamp};
use sha2::{Digest as _, Sha256};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/faces")
        .join(name)
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("mosaic-recognise-{name}-{}", std::process::id()));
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

/// What the faces of a photo look like, from the left of the picture to
/// the right.
fn faces_of(name: &str) -> Vec<Embedding> {
    let mut looked = recognise::look(&fixture(name), None).unwrap();
    assert_eq!(looked.embeddings.len(), looked.scanned.faces.len());
    let mut faces: Vec<(Detection, Option<Embedding>)> = looked
        .scanned
        .faces
        .drain(..)
        .zip(looked.embeddings)
        .collect();
    faces.sort_by(|a, b| a.0.rect[0].total_cmp(&b.0.rect[0]));
    let described = faces.into_iter().map(|(_, embedding)| embedding);
    described
        .map(|embedding| embedding.expect("large enough to describe"))
        .collect()
}

#[test]
fn the_network_is_the_file_the_opencv_zoo_publishes() {
    // https://github.com/opencv/opencv_zoo/raw/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx
    assert_eq!(recognise::MODEL.len(), 38_696_353);
    let digest = Sha256::digest(recognise::MODEL);
    let hex = digest.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    assert_eq!(
        hex,
        "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79"
    );
    let licence = recognise::MODEL_LICENCE.trim_start();
    assert!(licence.starts_with("Apache License\n"));
    assert!(licence.contains("Version 2.0, January 2004"));
}

/// The five points of a face that is `scale` times as large as the
/// network wants it, turned by `turn` and with its middle at `middle`.
fn placed(scale: f32, turn: f32, middle: [f32; 2]) -> [[f32; 2]; 5] {
    // Where the network expects the points, and their middle.
    let expected = [
        [38.2946, 51.6963],
        [73.5318, 51.5014],
        [56.0252, 71.7366],
        [41.5493, 92.3655],
        [70.7299, 92.2041],
    ];
    let (sin, cos) = turn.sin_cos();
    expected.map(|[x, y]| {
        let (x, y) = ((x - 56.0262) * scale, (y - 71.9008) * scale);
        [middle[0] + x * cos - y * sin, middle[1] + x * sin + y * cos]
    })
}

const MARKS: [[u8; 3]; 5] = [
    [230, 30, 30],
    [30, 200, 30],
    [40, 40, 230],
    [230, 220, 30],
    [220, 40, 220],
];

/// A grey picture with a mark of its own colour at each point.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positions inside a picture made for them"
)]
fn marked(points: &[[f32; 2]; 5], radius: i32) -> RgbImage {
    let mut picture = RgbImage::from_pixel(900, 700, Rgb([128, 128, 128]));
    for (point, colour) in points.iter().zip(MARKS) {
        let (x, y) = (point[0].round() as i32, point[1].round() as i32);
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                picture.put_pixel((x + dx) as u32, (y + dy) as u32, Rgb(colour));
            }
        }
    }
    picture
}

#[test]
fn a_face_is_turned_and_sized_to_where_the_network_expects_it() {
    let expected = placed(1.0, 0.0, [56.0262, 71.9008]);
    // Smaller than the network wants it and upright; larger, leaning and
    // off to a side; and so large that it is averaged down first.
    for (scale, turn, middle) in [
        (0.6, 0.0, [450.0, 350.0]),
        (1.2, 0.35, [300.0, 420.0]),
        (4.0, -0.5, [520.0, 330.0]),
    ] {
        let points = placed(scale, turn, middle);
        #[expect(clippy::cast_possible_truncation, reason = "a few pixels")]
        let picture = marked(&points, (scale * 2.0).ceil() as i32);
        let face = recognise::align(&picture, &points);
        assert_eq!(face.dimensions(), (112, 112));
        for (point, colour) in expected.iter().zip(MARKS) {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "inside the picture"
            )]
            let found = face.get_pixel(point[0].round() as u32, point[1].round() as u32);
            let off = found.0.iter().zip(colour).map(|(a, b)| a.abs_diff(b));
            assert!(
                off.max().unwrap() < 40,
                "at {point:?} for a face {scale} times as large: {found:?}, not {colour:?}"
            );
        }
        // Twice the same.
        assert_eq!(face, recognise::align(&picture, &points));
    }
    // A face at the edge has black where the picture ends.
    let points = placed(1.0, 0.0, [20.0, 30.0]);
    let face = recognise::align(&marked(&placed(1.0, 0.0, [450.0, 350.0]), 1), &points);
    assert_eq!(face.get_pixel(2, 2), &Rgb([0, 0, 0]));
    assert_eq!(face.get_pixel(100, 100), &Rgb([128, 128, 128]));
}

#[test]
fn one_person_looks_more_alike_than_two() {
    // Five people talking, then two other photographs of the second
    // from the left, taken four and six years before.
    let five = faces_of("heads.jpg");
    assert_eq!(five.len(), 5);
    let (second, third) = (faces_of("second.jpg"), faces_of("third.jpg"));
    let (other, same) = (faces_of("portrait.jpg"), [five[1], second[0], third[0]]);
    assert_eq!((second.len(), third.len(), other.len()), (1, 1, 1));

    // 0.63 to 0.70 here; no pair of two people reaches 0.35. Between
    // them is where the app draws its lines (see `likeness::Thresholds`),
    // with room on both sides for arithmetic that is not quite the same
    // from one version of the engine to the next.
    let mut least = f32::MAX;
    for (n, a) in same.iter().enumerate() {
        for b in &same[n + 1..] {
            least = least.min(a.cosine(b));
        }
    }
    assert!(least > 0.55, "{least}");
    let strangers = [five[0], five[2], five[3], five[4]];
    let mut most = f32::MIN;
    for (n, a) in strangers.iter().enumerate() {
        for b in &strangers[n + 1..] {
            most = most.max(a.cosine(b));
        }
        for b in &same {
            most = most.max(a.cosine(b));
        }
    }
    // The person of the portrait is one of the five, so only against the
    // three that are certainly somebody else.
    for b in &same {
        most = most.max(other[0].cosine(b));
    }
    assert!(most < 0.45, "{most}");

    // The same file gives the same numbers, to the last one.
    assert_eq!(faces_of("heads.jpg"), five);
    assert!((five[0].cosine(&five[0]) - 1.0).abs() < 1e-6);
}

#[test]
fn a_face_too_small_to_tell_is_not_described() {
    // The same five people in a photo so small that their faces are 32
    // to 38 pixels wide: those under 36 are found, and left at that.
    let looked = recognise::look(&fixture("five.jpg"), None).unwrap();
    assert_eq!(looked.scanned.faces.len(), 5);
    assert_eq!(looked.embeddings.len(), 5);
    let described = looked.embeddings.iter().flatten().count();
    assert!((1..5).contains(&described), "{:?}", looked.embeddings);
    for (face, embedding) in looked.scanned.faces.iter().zip(&looked.embeddings) {
        let width = (face.rect[2] - face.rect[0]) * 800.0;
        assert_eq!(embedding.is_some(), width >= recognise::SMALLEST, "{width}");
    }
    // The far rows of a group: found, none described.
    let looked = recognise::look(&fixture("group.jpg"), None).unwrap();
    assert!(looked.scanned.faces.len() > 20);
    assert!(looked.embeddings.iter().all(Option::is_none));
}

fn face_of_width(width: f32) -> Detection {
    Detection {
        rect: [0.4, 0.4, 0.4 + width / 640.0, 0.5],
        landmarks: [[0.5; 2]; 5],
        score: 0.9,
    }
}

#[test]
fn a_photo_is_read_again_only_for_faces_that_gain_by_it() {
    let small = (640, 480);
    let wanted = |widths: &[f32]| {
        let faces: Vec<Detection> = widths.iter().map(|&w| face_of_width(w)).collect();
        recognise::side_wanted(&faces, small)
    };
    // Large enough as they are.
    assert_eq!(wanted(&[]), None);
    assert_eq!(wanted(&[120.0]), None);
    assert_eq!(wanted(&[60.0, 200.0]), None);
    // Twice as large brings a face of 42 pixels to what the network
    // wants; the narrowest decides.
    assert_eq!(wanted(&[42.0]), Some(1280));
    assert_eq!(wanted(&[200.0, 42.0, 45.0]), Some(1280));
    // Never more than is read cheaply.
    assert_eq!(wanted(&[15.0]), Some(recognise::LARGEST));
    // A face that would still be too small is not worth the reading.
    assert_eq!(wanted(&[8.0]), None);
    assert_eq!(wanted(&[8.0, 100.0]), None);
    assert_eq!(wanted(&[8.0, 42.0]), Some(1280));
}

#[test]
fn a_larger_reading_of_a_photo_is_as_large_as_asked_or_all_there_is() {
    let dir = TempDir::new("larger");
    let file = dir.0.join("large.jpg");
    RgbImage::from_fn(1600, 1200, |x, y| {
        let shade = |n: u32| u8::try_from(n % 256).unwrap_or(0);
        Rgb([shade(x), shade(y), 90])
    })
    .save(&file)
    .unwrap();
    let bytes = std::fs::read(&file).unwrap();
    // A JPEG is read at a half, a quarter or an eighth of its size.
    let (picture, orientation) = detect::load_at_least(&bytes, 700).unwrap();
    assert_eq!((picture.dimensions(), orientation), ((800, 600), 1));
    assert_eq!(
        detect::load_at_least(&bytes, 900).unwrap().0.dimensions(),
        (1600, 1200)
    );
    assert_eq!(
        detect::load_at_least(&bytes, 5000).unwrap().0.dimensions(),
        (1600, 1200)
    );
    assert_eq!(
        detect::load_small(&bytes, 640).unwrap().0.dimensions(),
        (640, 480)
    );
}

#[test]
fn faces_found_before_are_described_without_being_looked_for_again() {
    let photo = fixture("heads.jpg");
    let fresh = recognise::look(&photo, None).unwrap();
    assert_eq!(fresh.scanned.faces.len(), 5);
    // What an earlier version found, which is not quite what this one
    // would: one face less. It is taken as it is.
    let mut known = fresh.scanned.clone();
    let dropped = known.faces.pop().unwrap();
    let again = recognise::look(&photo, Some(&known)).unwrap();
    assert_eq!(again.scanned, known);
    assert_eq!(again.embeddings, fresh.embeddings[..4]);
    assert!(!again.scanned.faces.contains(&dropped));

    // A photo that had no faces is not even opened.
    let nothing = Scanned {
        orientation: 6,
        faces: Vec::new(),
    };
    let looked = recognise::look(Path::new("/no/such/photo.jpg"), Some(&nothing)).unwrap();
    assert_eq!((looked.scanned, looked.embeddings), (nothing, Vec::new()));
    assert!(recognise::look(Path::new("/no/such/photo.jpg"), None).is_err());
}

fn stamp(seconds: u64, size: u64) -> Stamp {
    Stamp {
        modified: SystemTime::UNIX_EPOCH + Duration::new(seconds, 250),
        size,
    }
}

fn photo(path: &str, stamp: Stamp) -> Photo {
    Photo {
        path: PathBuf::from(path),
        file_name: path.rsplit('/').next().unwrap().to_owned(),
        modified: stamp.modified,
        size: stamp.size,
        original: None,
        embedded: None,
    }
}

fn scanned(faces: usize) -> Scanned {
    #[expect(clippy::cast_precision_loss, reason = "a few faces")]
    let face = |n: usize| Detection {
        rect: [0.1 * n as f32, 0.2, 0.1 * n as f32 + 0.05, 0.3],
        landmarks: [[0.25; 2]; 5],
        score: 0.9,
    };
    Scanned {
        orientation: 1,
        faces: (0..faces).map(face).collect(),
    }
}

/// A description that is nobody's, to tell from others by `seed`.
fn looks(seed: i8) -> Embedding {
    let mut numbers = [0i8; recognise::SIZE];
    for (at, number) in numbers.iter_mut().enumerate() {
        #[expect(clippy::cast_possible_truncation, reason = "made up")]
        let made_up = (at as i8).wrapping_mul(seed).wrapping_add(seed);
        *number = made_up;
    }
    Embedding(numbers)
}

#[test]
fn what_faces_look_like_is_kept_beside_where_they_are() {
    let dir = TempDir::new("cache");
    let file = dir.0.join("faces.bin");
    let (first, second) = (stamp(100, 5000), stamp(200, 7000));
    let two = Looked {
        scanned: scanned(2),
        embeddings: vec![Some(looks(3)), None],
    };

    let mut cache = FaceCache::open(file.clone());
    cache.insert_looked(Path::new("/p/a.jpg"), first, two.clone());
    cache.insert_looked(
        Path::new("/p/none.jpg"),
        first,
        Looked {
            scanned: scanned(0),
            embeddings: Vec::new(),
        },
    );
    // As a version that only found faces left it.
    cache.insert(PathBuf::from("/p/old.jpg"), second, scanned(3));
    cache.flush().unwrap();

    let mut cache = FaceCache::open(file.clone());
    let a = photo("/p/a.jpg", first);
    assert_eq!(cache.get(&a), Some(&two.scanned));
    assert_eq!(cache.embeddings(&a), Some(&two.embeddings[..]));
    // Not of the file as it is after a change.
    assert_eq!(cache.embeddings(&photo("/p/a.jpg", second)), None);
    // Nothing to describe where there is no face.
    let none = photo("/p/none.jpg", first);
    assert_eq!(cache.embeddings(&none), Some(&[][..]));
    // The faces of the old entry are there; what they look like is to
    // be worked out, and nothing of them to be looked for again.
    let old = photo("/p/old.jpg", second);
    assert_eq!(cache.get(&old), Some(&scanned(3)));
    assert_eq!(cache.embeddings(&old), None);

    // Completed: the file only grows, by what the faces look like.
    let before = std::fs::read(&file).unwrap();
    let three = vec![Some(looks(5)), Some(looks(7)), None];
    cache.insert_looked(
        Path::new("/p/old.jpg"),
        second,
        Looked {
            scanned: scanned(3),
            embeddings: three.clone(),
        },
    );
    cache.flush().unwrap();
    let after = std::fs::read(&file).unwrap();
    assert!(after.starts_with(&before));
    // The path, when and which versions, a byte for each face and 128
    // more for each of the two that are described.
    assert!((2 * 128..2 * 128 + 80).contains(&(after.len() - before.len())));
    let mut cache = FaceCache::open(file.clone());
    assert_eq!(cache.embeddings(&old), Some(&three[..]));
    assert_eq!(cache.get(&old), Some(&scanned(3)));

    // Renamed, a photo keeps both; written afresh, the file does.
    cache.moved(Path::new("/p/old.jpg"), Path::new("/q/new.jpg"));
    cache.flush().unwrap();
    let mut cache = FaceCache::open(file.clone());
    let new = photo("/q/new.jpg", second);
    assert_eq!(cache.embeddings(&old), None);
    assert_eq!(cache.embeddings(&new), Some(&three[..]));
    cache.compact().unwrap();
    let cache = FaceCache::open(file.clone());
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.embeddings(&new), Some(&three[..]));
    assert_eq!(cache.embeddings(&a), Some(&two.embeddings[..]));

    // Another recogniser: the faces are still good, and what they look
    // like is worked out again, without looking for them.
    let mut cache = FaceCache::open_with(file.clone(), detect::VERSION, recognise::VERSION + 1);
    assert_eq!(cache.get(&a), Some(&two.scanned));
    assert_eq!(cache.embeddings(&a), None);
    assert_eq!(cache.embeddings(&none), Some(&[][..]));
    let other = vec![Some(looks(9)), Some(looks(11))];
    cache.insert_looked(
        Path::new("/p/a.jpg"),
        first,
        Looked {
            scanned: two.scanned.clone(),
            embeddings: other.clone(),
        },
    );
    cache.flush().unwrap();
    let cache = FaceCache::open_with(file.clone(), detect::VERSION, recognise::VERSION + 1);
    assert_eq!(cache.embeddings(&a), Some(&other[..]));
    // Each finds its own in the file, until it is written afresh.
    let cache = FaceCache::open(file.clone());
    assert_eq!(cache.embeddings(&a), Some(&two.embeddings[..]));
    assert_eq!(cache.embeddings(&new), Some(&three[..]));

    // Another detector: nothing of it is of use.
    let cache = FaceCache::open_for(file, detect::VERSION + 1);
    assert!(cache.is_empty());
}

#[test]
fn a_cache_cut_short_keeps_the_faces_whose_looks_were_lost() {
    let dir = TempDir::new("cut");
    let file = dir.0.join("faces.bin");
    let at = stamp(100, 5000);
    let mut cache = FaceCache::open(file.clone());
    let looked = Looked {
        scanned: scanned(1),
        embeddings: vec![Some(looks(3))],
    };
    cache.insert_looked(Path::new("/p/a.jpg"), at, looked.clone());
    cache.flush().unwrap();
    // The record of what the face looks like is the last: half of it.
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() - 60]).unwrap();
    let mut cache = FaceCache::open(file.clone());
    let a = photo("/p/a.jpg", at);
    assert_eq!(cache.get(&a), Some(&looked.scanned));
    assert_eq!(cache.embeddings(&a), None);
    cache.insert_looked(Path::new("/p/a.jpg"), at, looked.clone());
    cache.flush().unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert!(Detector::shared().is_ok() && Recogniser::shared().is_ok());
}
