use std::path::{Path, PathBuf};

use image::{GenericImageView, Rgb, RgbImage};
use mosaic_library::{Edits, ThumbCache, render, scan};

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

/// PNG, so colours are exact.
fn write_test_image(path: &Path) {
    RgbImage::from_fn(40, 20, |x, _| if x < 20 { RED } else { BLUE })
        .save(path)
        .unwrap();
}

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
    // Without regard to case, as Picasa listed them.
    assert_eq!(names, ["a.png", "B.PNG"]);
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
    assert!(edits.crop().is_some());
    assert_eq!(edits.unsupported, Vec::<String>::new());

    let photo = folder
        .photos
        .iter()
        .find(|p| p.file_name == "a.png")
        .unwrap();
    let img = render::render(&photo.path, &edits).unwrap();
    assert_eq!(img.dimensions(), (20, 20));
    // I'm Feeling Lucky has nothing to stretch in a flat colour, but
    // Picasa's integer arithmetic still costs it one level.
    assert!(img.to_rgb8().pixels().all(|p| p.0 == [0, 0, 254]));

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

    let written = std::fs::metadata(&first).unwrap().modified().unwrap();
    assert_eq!(cache.get(photo, &plain).unwrap(), first);
    assert_eq!(
        std::fs::metadata(&first).unwrap().modified().unwrap(),
        written
    );

    let rotated = Edits {
        rotation: 1,
        ..Edits::default()
    };
    let second = cache.get(photo, &rotated).unwrap();
    assert_ne!(second, first);
    assert_eq!(image::open(&second).unwrap().dimensions(), (5, 10));

    let bogus = tmp.0.join("bogus.jpg");
    std::fs::write(&bogus, "nope").unwrap();
    let fake = mosaic_library::Photo {
        path: bogus,
        ..photo.clone()
    };
    assert!(cache.get(&fake, &plain).is_err());
}

#[test]
fn the_last_crop_counts_and_effects_follow_the_list() {
    let tmp = TempDir::new("chain");
    let path = tmp.0.join("p.png");
    write_test_image(&path);
    // Cropped to the left half, greyed, then cropped again to the right
    // half: Picasa keeps both crops in the list and uses only the last.
    let meta = picasa_format::FolderMeta::parse(
        b"[p.png]\r\nfilters=crop64=1,7fffffff;bw=1;crop64=1,80000000ffffffff;\r\n",
    );
    let edits = Edits::from_meta(&meta.image("p.png").unwrap());
    assert_eq!(edits.output_size(40, 20), (20, 20));
    let img = render::render(&path, &edits).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (20, 20));
    // Pure blue is this dark a grey.
    assert!(img.pixels().all(|p| p.0 == [27, 27, 27]));

    let whole = render::render(&path, &edits.uncropped()).unwrap();
    assert_eq!(whole.dimensions(), (40, 20));
}

#[test]
fn save_keeps_the_original_and_revert_brings_it_back() {
    use mosaic_library::save;

    let tmp = TempDir::new("save");
    let path = tmp.0.join("p.png");
    write_test_image(&path);
    let before = std::fs::read(&path).unwrap();
    let ini = "[p.png]\r\nstar=yes\r\nrotate=rotate(1)\r\nfilters=crop64=1,80000000ffffffff;\r\ncrop=rect64(80000000ffffffff)\r\nredo=bw=1;\r\n";
    std::fs::write(tmp.0.join(".picasa.ini"), ini).unwrap();

    assert!(save::save(&tmp.0, "p.png").unwrap());
    let saved = image::open(&path).unwrap();
    assert_eq!(saved.dimensions(), (20, 20));
    assert!(saved.to_rgb8().pixels().all(|p| *p == BLUE));
    let kept = tmp.0.join(".picasaoriginals");
    assert_eq!(std::fs::read(kept.join("p.png")).unwrap(), before);
    assert_eq!(
        std::fs::read_to_string(tmp.0.join(".picasa.ini")).unwrap(),
        "[p.png]\r\nstar=yes\r\n"
    );
    let record = std::fs::read_to_string(kept.join(".picasa.ini")).unwrap();
    assert!(record.starts_with(
        "[p.png]\r\nfilters=crop64=1,80000000ffffffff;\r\ncrop=rect64(80000000ffffffff)\r\nrotate=rotate(1)\r\nmoddate="
    ));
    // Nothing is left to save, so a second Save does not touch the file.
    assert!(!save::save(&tmp.0, "p.png").unwrap());

    save::revert(&tmp.0, "p.png", true).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(!kept.exists());
    assert_eq!(
        std::fs::read_to_string(tmp.0.join(".picasa.ini")).unwrap(),
        "[p.png]\r\nstar=yes\r\nfilters=crop64=1,80000000ffffffff;\r\ncrop=rect64(80000000ffffffff)\r\nrotate=rotate(1)\r\n"
    );
    save::revert(&tmp.0, "p.png", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(tmp.0.join(".picasa.ini")).unwrap(),
        "[p.png]\r\nstar=yes\r\n"
    );
}

#[test]
fn a_photo_with_edits_that_cannot_be_drawn_is_not_saved() {
    let tmp = TempDir::new("unsaved");
    let path = tmp.0.join("p.png");
    write_test_image(&path);
    let before = std::fs::read(&path).unwrap();
    let ini = "[p.png]\r\nfilters=bw=1;autolight=1;\r\n";
    std::fs::write(tmp.0.join(".picasa.ini"), ini).unwrap();

    assert!(mosaic_library::save::save(&tmp.0, "p.png").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(
        std::fs::read_to_string(tmp.0.join(".picasa.ini")).unwrap(),
        ini
    );
    assert!(!tmp.0.join(".picasaoriginals").exists());
}
