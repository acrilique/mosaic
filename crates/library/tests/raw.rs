//! Camera RAW files, on ones made up here: what is read of them, where
//! their picture comes from, and that nothing ever writes into one.

use std::path::{Path, PathBuf};

use image::{GenericImageView as _, ImageBuffer, Rgb, RgbImage};
use mosaic_library::fixtures::{self, Raw};
use mosaic_library::raw::{self, Want};
use mosaic_library::{Edits, Photo, ThumbCache, detect, export, metadata, render, save, scan};

type Sensor = ImageBuffer<Rgb<u16>, Vec<u16>>;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mosaic-raw-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What the sensor saw: blue sky over a dark field, darker than a
/// camera would show it.
fn scene(width: u32, height: u32) -> Sensor {
    ImageBuffer::from_fn(width, height, |_, y| {
        if y < height / 2 {
            Rgb([6000, 9000, 20000])
        } else {
            Rgb([3000, 8000, 2000])
        }
    })
}

/// The picture the camera made of it: the same, light and vivid.
fn camera_picture(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |_, y| {
        if y < height / 2 {
            Rgb([110, 160, 240])
        } else {
            Rgb([70, 150, 50])
        }
    })
}

fn near(pixel: Rgb<u8>, colour: [u8; 3], by: u8) -> bool {
    pixel.0.iter().zip(colour).all(|(a, b)| a.abs_diff(b) <= by)
}

fn photo(path: &Path) -> Photo {
    let meta = std::fs::metadata(path).unwrap();
    Photo {
        path: path.to_owned(),
        file_name: path.file_name().unwrap().to_string_lossy().into_owned(),
        modified: meta.modified().unwrap(),
        size: meta.len(),
        original: None,
        embedded: None,
    }
}

#[test]
fn the_cameras_own_picture_is_the_photo_when_it_is_whole() {
    let sensor = scene(320, 240);
    let preview = camera_picture(320, 240);
    let file = fixtures::dng(&Raw {
        sensor: &sensor,
        preview: Some(&preview),
        orientation: 6,
        taken: "2019:08:03 17:20:05",
    });
    let info = raw::inspect(&file);
    assert_eq!(info.preview.as_ref().map(|p| p.size), Some((320, 240)));
    assert_eq!(info.orientation, 6);
    assert_eq!(
        info.taken.map(|t| t.to_string()).as_deref(),
        Some("2019-08-03 17:20:05")
    );

    let dir = temp_dir("whole");
    let path = dir.join("IMG_0001.DNG");
    std::fs::write(&path, &file).unwrap();
    assert!(scan::is_photo(&path) && raw::is_raw(&path));
    assert_eq!(
        metadata::read(&path)
            .unwrap()
            .taken
            .map(|t| t.to_string())
            .as_deref(),
        Some("2019-08-03 17:20:05")
    );
    assert!(!metadata::can_embed(&path));
    // Upright: the camera was held on its side.
    assert_eq!(render::dimensions(&path), Some((240, 320)));
    let picture = render::load_oriented(&path).unwrap().to_rgb8();
    assert_eq!(picture.dimensions(), (240, 320));
    // The sky is where the top of the sensor was: on the right.
    assert!(near(*picture.get_pixel(200, 160), [110, 160, 240], 12));
    assert!(near(*picture.get_pixel(40, 160), [70, 150, 50], 12));

    let working = mosaic_library::Working::load(&path, 100).unwrap();
    assert_eq!(working.full_size, (240, 320));
    assert_eq!(working.orientation, 6);
    assert_eq!(working.image.dimensions(), (75, 100));
    assert!((working.scale - 100.0 / 320.0).abs() < 0.01);

    // What looks for faces is shown the same picture, the same way up.
    let bytes = std::fs::read(&path).unwrap();
    let (small, orientation) = detect::load_small(detect::File::of(&path, &bytes), 160).unwrap();
    assert_eq!((small.dimensions(), orientation), ((120, 160), 6));
    assert!(near(*small.get_pixel(100, 80), [110, 160, 240], 12));

    let cache = ThumbCache::new(dir.join("cache"), 64);
    let thumb = cache.get(&photo(&path), &Edits::default()).unwrap();
    assert_eq!(image::image_dimensions(thumb).unwrap(), (48, 64));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(feature = "raw-develop")]
#[test]
fn a_small_picture_of_the_cameras_gives_way_to_the_sensor_and_lends_its_tones() {
    let sensor = scene(800, 600);
    let preview = camera_picture(520, 390);
    let file = fixtures::dng(&Raw {
        sensor: &sensor,
        preview: Some(&preview),
        orientation: 1,
        taken: "2019:08:03 17:20:05",
    });
    // Small things are read from the camera's picture, which is quick.
    let quick = raw::load(&file, Want::Quick(256)).unwrap();
    assert!(quick.image.width() <= 520 && quick.image.width() >= 256);
    assert_eq!(quick.full_size, (800, 600));
    let enough = raw::load(&file, Want::Pixels(500)).unwrap();
    assert_eq!(enough.image.dimensions(), (520, 390));
    assert_eq!(enough.full_size, (800, 600));

    // What it has no pixels for is developed, and looks like it.
    for want in [Want::Pixels(700), Want::Full] {
        let developed = raw::load(&file, want).unwrap();
        assert_eq!(developed.image.dimensions(), (800, 600), "{want:?}");
        let picture = developed.image.to_rgb8();
        assert!(near(*picture.get_pixel(400, 100), [110, 160, 240], 14));
        assert!(near(*picture.get_pixel(400, 500), [70, 150, 50], 14));
    }

    // Without a picture of the camera's there is only the sensor, which
    // is darker than a camera shows it.
    let bare = fixtures::dng(&Raw {
        sensor: &sensor,
        preview: None,
        orientation: 1,
        taken: "2019:08:03 17:20:05",
    });
    assert_eq!(raw::inspect(&bare).preview, None);
    let developed = raw::load(&bare, Want::Quick(256)).unwrap().image.to_rgb8();
    assert_eq!(developed.dimensions(), (800, 600));
    let sky = developed.get_pixel(400, 100).0;
    assert!(sky[2] > sky[0] && sky[2] > 90, "{sky:?}");

    // A camera set to another shape than its sensor's: the photo has
    // the shape the camera gave it.
    let wide = camera_picture(520, 292);
    let file = fixtures::dng(&Raw {
        sensor: &sensor,
        preview: Some(&wide),
        orientation: 1,
        taken: "2019:08:03 17:20:05",
    });
    let developed = raw::load(&file, Want::Full).unwrap();
    assert_eq!(developed.image.dimensions(), (800, 449));
    assert_eq!(
        raw::load(&file, Want::Quick(256)).unwrap().full_size,
        (800, 449)
    );
}

#[test]
fn a_damaged_file_is_survived() {
    let sensor = scene(64, 48);
    let preview = camera_picture(64, 48);
    let file = fixtures::dng(&Raw {
        sensor: &sensor,
        preview: Some(&preview),
        orientation: 1,
        taken: "2019:08:03 17:20:05",
    });
    // Cards fail and copies are cut short: none of it may stop a scan.
    for end in (0..file.len()).step_by(7) {
        let _ = raw::inspect(&file[..end]);
    }
    for end in [0, 8, 100, file.len() / 2, file.len() - 3] {
        let _ = raw::load(&file[..end], Want::Full);
    }
    let mut scrambled = file.clone();
    for at in (file.len() - 400..file.len()).step_by(3) {
        scrambled[at] = scrambled[at].wrapping_mul(31).wrapping_add(7);
    }
    let _ = raw::inspect(&scrambled);
    let _ = raw::load(&scrambled, Want::Full);
    assert!(raw::load(b"not a camera's file at all", Want::Full).is_err());
}

#[test]
fn saving_and_exporting_write_a_jpeg_and_leave_the_raw_file_alone() {
    let dir = temp_dir("save");
    let folder = dir.join("fotos");
    std::fs::create_dir_all(&folder).unwrap();
    let sensor = scene(320, 240);
    let preview = camera_picture(320, 240);
    let file = fixtures::dng(&Raw {
        sensor: &sensor,
        preview: Some(&preview),
        orientation: 1,
        taken: "2019:08:03 17:20:05",
    });
    let raw_path = folder.join("IMG_0001.dng");
    std::fs::write(&raw_path, &file).unwrap();
    let ini = "[IMG_0001.dng]\r\ncaption=Al port\r\nfilters=bw=1;\r\nrotate=rotate(1)\r\n";
    std::fs::write(folder.join(".picasa.ini"), ini).unwrap();

    assert!(save::save(&folder, "IMG_0001.dng").unwrap());
    assert_eq!(std::fs::read(&raw_path).unwrap(), file);
    assert_eq!(
        std::fs::read_to_string(folder.join(".picasa.ini")).unwrap(),
        ini
    );
    assert!(!folder.join(".picasaoriginals").exists());
    let saved = folder.join("IMG_0001.jpg");
    let picture = image::open(&saved).unwrap().to_rgb8();
    assert_eq!(picture.dimensions(), (240, 320));
    let pixel = picture.get_pixel(120, 160).0;
    assert!(
        pixel[0].abs_diff(pixel[2]) < 6,
        "black and white: {pixel:?}"
    );
    let said = metadata::read(&saved).unwrap();
    assert_eq!(said.caption.as_deref(), Some("Al port"));
    assert_eq!(
        said.taken.map(|t| t.to_string()).as_deref(),
        Some("2019-08-03 17:20:05")
    );
    // Saved again, it does not take the place of the first.
    assert!(save::save(&folder, "IMG_0001.dng").unwrap());
    assert!(folder.join("IMG_0001-1.jpg").exists());
    assert_eq!(std::fs::read(&raw_path).unwrap(), file);

    // An export is a JPEG too, even when nothing is asked of it.
    let to = dir.join("export");
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(folder.join(".picasa.ini"), "").unwrap();
    let exported =
        export::export(&folder, "IMG_0001.dng", &to, &export::Options::default()).unwrap();
    assert!(!exported.copied && exported.converted);
    assert_eq!(exported.path, to.join("IMG_0001.jpg"));
    assert_eq!(image::image_dimensions(&exported.path).unwrap(), (320, 240));
    assert_eq!(std::fs::read(&raw_path).unwrap(), file);

    // A video is copied as it is, and is not drawn by anything.
    let video = fixtures::quicktime(1_564_845_605, false);
    std::fs::write(folder.join("platja.MOV"), &video).unwrap();
    let exported = export::export(&folder, "platja.MOV", &to, &export::Options::default()).unwrap();
    assert!(exported.copied);
    assert_eq!(std::fs::read(to.join("platja.MOV")).unwrap(), video);
    assert!(render::load_oriented(&folder.join("platja.MOV")).is_err());
    assert_eq!(render::dimensions(&folder.join("platja.MOV")), None);
    std::fs::write(
        folder.join(".picasa.ini"),
        "[platja.MOV]\r\nfilters=bw=1;\r\n",
    )
    .unwrap();
    assert!(save::save(&folder, "platja.MOV").is_err());
    assert_eq!(std::fs::read(folder.join("platja.MOV")).unwrap(), video);

    // All of them are found when the folder is looked through.
    let (found, _) = scan::scan_dir(&folder, None);
    let names: Vec<String> = found
        .unwrap()
        .photos
        .into_iter()
        .map(|p| p.file_name)
        .collect();
    assert_eq!(
        names,
        [
            "IMG_0001-1.jpg",
            "IMG_0001.dng",
            "IMG_0001.jpg",
            "platja.MOV"
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}
