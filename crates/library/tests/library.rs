use std::path::{Path, PathBuf};

use image::{GenericImageView, Rgb, RgbImage};
use mosaic_library::{Edits, ThumbCache, render, scan};

/// A scratch directory removed when the test ends.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("mosaic-library-{name}-{}", std::process::id()));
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

const RED: Rgb<u8> = Rgb([255, 0, 0]);
const BLUE: Rgb<u8> = Rgb([0, 0, 255]);

/// 40x20, left half red and right half blue. PNG, so colours are exact.
fn write_test_image(path: &Path) {
    RgbImage::from_fn(40, 20, |x, _| if x < 20 { RED } else { BLUE })
        .save(path)
        .unwrap();
}

/// Builds: root/summer/{a.png, B.PNG, notes.txt, .picasa.ini},
/// root/summer/.picasaoriginals/a.png, root/empty/, root/docs/readme.txt
fn build_library(root: &Path) {
    let summer = root.join("summer");
    std::fs::create_dir_all(summer.join(".picasaoriginals")).unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    write_test_image(&summer.join("a.png"));
    write_test_image(&summer.join("B.PNG"));
    write_test_image(&summer.join(".picasaoriginals/a.png"));
    std::fs::write(summer.join("notes.txt"), "not a photo").unwrap();
    std::fs::write(root.join("docs/readme.txt"), "no photos here").unwrap();
    // a.png: keep the right half (left edge at 0x8000 = 50%), then turn clockwise.
    std::fs::write(
        summer.join(".picasa.ini"),
        "[Picasa]\r\nname=Summer trip\r\n[a.png]\r\nrotate=rotate(1)\r\n\
         filters=crop64=1,80000000ffffffff;enhance=1;\r\n",
    )
    .unwrap();
}

#[test]
fn scan_finds_only_photo_folders() {
    let tmp = TempDir::new("scan");
    build_library(&tmp.0);

    let folders = scan(&tmp.0);
    assert_eq!(folders.len(), 1);
    let folder = &folders[0];
    assert_eq!(folder.display_name(), "Summer trip");
    let names: Vec<_> = folder.photos.iter().map(|p| p.file_name.as_str()).collect();
    assert_eq!(names, ["B.PNG", "a.png"]);
}

#[test]
fn edits_are_read_and_applied() {
    let tmp = TempDir::new("render");
    build_library(&tmp.0);
    let folders = scan(&tmp.0);
    let folder = &folders[0];
    let meta = folder.meta.as_ref().unwrap();

    let edits = Edits::from_meta(&meta.image("a.png").unwrap());
    assert_eq!(edits.rotation, 1);
    assert!(edits.crop.is_some());
    assert_eq!(edits.unsupported, ["enhance"]);

    let photo = folder
        .photos
        .iter()
        .find(|p| p.file_name == "a.png")
        .unwrap();
    let img = render::render(&photo.path, &edits).unwrap();
    // Right half is 20x20 and all blue; rotating keeps both.
    assert_eq!(img.dimensions(), (20, 20));
    assert!(img.to_rgb8().pixels().all(|p| *p == BLUE));

    // A photo with no ini entry renders untouched.
    assert!(meta.image("B.PNG").is_none());
    let plain = folder
        .photos
        .iter()
        .find(|p| p.file_name == "B.PNG")
        .unwrap();
    let img = render::render(&plain.path, &Edits::default()).unwrap();
    assert_eq!(img.dimensions(), (40, 20));
}

#[test]
fn rotation_direction_is_clockwise() {
    let tmp = TempDir::new("rotate");
    let path = tmp.0.join("p.png");
    write_test_image(&path);
    let edits = Edits {
        rotation: 1,
        ..Edits::default()
    };
    let img = render::render(&path, &edits).unwrap().to_rgb8();
    // The left (red) half ends up on top.
    assert_eq!(img.dimensions(), (20, 40));
    assert_eq!(*img.get_pixel(10, 5), RED);
    assert_eq!(*img.get_pixel(10, 35), BLUE);
}

#[test]
fn thumbnails_are_cached_and_keyed_by_edits() {
    let tmp = TempDir::new("thumbs");
    build_library(&tmp.0);
    let folders = scan(&tmp.0);
    let photo = &folders[0].photos[0];
    let cache = ThumbCache::new(tmp.0.join("cache"), 10);

    let plain = Edits::default();
    let first = cache.get(photo, &plain).unwrap();
    assert_eq!(image::open(&first).unwrap().dimensions(), (10, 5));

    // Second request is served from disk: same path, file not rewritten.
    let written = std::fs::metadata(&first).unwrap().modified().unwrap();
    assert_eq!(cache.get(photo, &plain).unwrap(), first);
    assert_eq!(
        std::fs::metadata(&first).unwrap().modified().unwrap(),
        written
    );

    // Different edits give a different thumbnail.
    let rotated = Edits {
        rotation: 1,
        ..Edits::default()
    };
    let second = cache.get(photo, &rotated).unwrap();
    assert_ne!(second, first);
    assert_eq!(image::open(&second).unwrap().dimensions(), (5, 10));

    // A file that is not an image is an error, and leaves nothing behind.
    let bogus = tmp.0.join("bogus.jpg");
    std::fs::write(&bogus, "nope").unwrap();
    let fake = mosaic_library::Photo {
        path: bogus,
        ..photo.clone()
    };
    assert!(cache.get(&fake, &plain).is_err());
}
