//! Export Picture to Folder, on photos made here.

use std::path::{Path, PathBuf};

use image::{Rgb, RgbImage, Rgba, RgbaImage};
use mosaic_library::export::{self, Failure, Options, Quality, Size};
use mosaic_library::metadata;

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mosaic-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("photos")).unwrap();
        std::fs::create_dir_all(dir.join("out")).unwrap();
        TempDir(dir)
    }

    fn photos(&self) -> PathBuf {
        self.0.join("photos")
    }

    fn out(&self) -> PathBuf {
        self.0.join("out")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Red on the left and blue on the right, with enough detail for the
/// quality to make a difference to the size of the file.
fn picture(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        let ripple = ((x * 7 + y * 13) % 32) as u8;
        if x < width / 2 {
            Rgb([200 + ripple, 30, 30 + ripple])
        } else {
            Rgb([30, 40 + ripple, 200])
        }
    })
}

fn jpeg(path: &Path, width: u32, height: u32, quality: u8) {
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode_image(&picture(width, height))
        .unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// Gives a JPEG the EXIF of a camera held on its side: the picture is
/// stored lying down, to be turned clockwise, and said to be 1000 wide.
fn hold_sideways(path: &Path) {
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x02\0".to_vec();
    exif.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0");
    exif.extend(b"\x69\x87\x04\0\x01\0\0\0\x26\0\0\0");
    exif.extend(b"\0\0\0\0");
    exif.extend(b"\x01\0\x02\xa0\x04\0\x01\0\0\0\xe8\x03\0\0\0\0\0\0");
    let bytes = std::fs::read(path).unwrap();
    let mut out = bytes[..2].to_vec();
    out.extend([0xff, 0xe1]);
    out.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
    out.extend(exif);
    out.extend(&bytes[2..]);
    std::fs::write(path, out).unwrap();
}

fn exif_number(path: &Path, tag: exif::Tag) -> Option<u32> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let exif = exif::Reader::new().read_from_container(&mut file).ok()?;
    exif.get_field(tag, exif::In::PRIMARY)?.value.get_uint(0)
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn an_untouched_photo_is_copied_and_nothing_is_overwritten() {
    let tmp = TempDir::new("copy");
    let (photos, out) = (tmp.photos(), tmp.out());
    jpeg(&photos.join("a.jpg"), 400, 300, 80);
    let source = std::fs::read(photos.join("a.jpg")).unwrap();

    let first = export::export(&photos, "a.jpg", &out, &Options::default()).unwrap();
    assert!(first.copied);
    assert_eq!(first.path, out.join("a.jpg"));
    assert_eq!(std::fs::read(&first.path).unwrap(), source);

    // The name is taken now: the next ones are numbered, even when what
    // is exported differs, and the first stays as it was.
    let small = Options {
        size: Size::LongestSide(100),
        ..Options::default()
    };
    let second = export::export(&photos, "a.jpg", &out, &small).unwrap();
    let third = export::export(&photos, "a.jpg", &out, &Options::default()).unwrap();
    assert!(!second.copied && third.copied);
    assert_eq!(listing(&out), ["a-1.jpg", "a-2.jpg", "a.jpg"]);
    assert_eq!(std::fs::read(out.join("a.jpg")).unwrap(), source);
    assert_eq!(image::open(&second.path).unwrap().width(), 100);

    // A size the photo already fits in is no reason to write it again.
    let large = Options {
        size: Size::LongestSide(400),
        ..Options::default()
    };
    assert!(
        export::export(&photos, "a.jpg", &out, &large)
            .unwrap()
            .copied
    );
    // Neither is the photo touched, nor an ini made for it.
    assert_eq!(std::fs::read(photos.join("a.jpg")).unwrap(), source);
    assert_eq!(listing(&photos), ["a.jpg"]);
}

#[test]
fn edits_are_drawn_into_the_copy_only() {
    let tmp = TempDir::new("edits");
    let (photos, out) = (tmp.photos(), tmp.out());
    jpeg(&photos.join("a.jpg"), 400, 300, 90);
    jpeg(&photos.join("b.jpg"), 400, 300, 90);
    jpeg(&photos.join("c.jpg"), 400, 300, 90);
    // a: black and white, turned; b: cropped to its left half, which is
    // red; c: an edit that is not drawn here.
    let ini = "[a.jpg]\r\nfilters=bw=1;\r\nrotate=rotate(1)\r\n\
               [b.jpg]\r\nfilters=crop64=1,000000007fffffff;\r\n\
               [c.jpg]\r\nfilters=bw=1;autolight=1;\r\n";
    std::fs::write(photos.join(".picasa.ini"), ini).unwrap();
    let before = std::fs::read(photos.join("a.jpg")).unwrap();

    let all: Vec<PathBuf> = ["a.jpg", "b.jpg", "c.jpg"]
        .iter()
        .map(|name| photos.join(name))
        .collect();
    let to = out.join("made/on the way");
    let report = export::export_all(&all, &to, &Options::default()).unwrap();
    assert_eq!(listing(&to), ["a.jpg", "b.jpg"]);
    assert!(report.exported.iter().all(|exported| !exported.copied));

    let a = image::open(to.join("a.jpg")).unwrap().to_rgb8();
    assert_eq!(a.dimensions(), (300, 400));
    assert!(a.pixels().all(|p| p[0].abs_diff(p[2]) < 8));
    let b = image::open(to.join("b.jpg")).unwrap().to_rgb8();
    assert_eq!(b.dimensions(), (200, 300));
    assert!(b.pixels().all(|p| p[0] > 150 && p[2] < 110));

    // The photo with an edit that cannot be drawn is not exported wrong:
    // it is left out, and said to be.
    let [(skipped, Failure::Unsupported(edits))] = &report.skipped[..] else {
        panic!("{:?}", report.skipped);
    };
    assert_eq!(skipped, &photos.join("c.jpg"));
    assert_eq!(edits, &["autolight"]);

    assert_eq!(std::fs::read(photos.join("a.jpg")).unwrap(), before);
    assert_eq!(
        std::fs::read_to_string(photos.join(".picasa.ini")).unwrap(),
        ini
    );
    assert_eq!(listing(&photos), [".picasa.ini", "a.jpg", "b.jpg", "c.jpg"]);
}

#[test]
fn size_and_metadata_follow_the_new_picture() {
    let tmp = TempDir::new("metadata");
    let (photos, out) = (tmp.photos(), tmp.out());
    let path = photos.join("a.jpg");
    jpeg(&path, 400, 300, 90);
    hold_sideways(&path);
    let tags = ["estiu".to_owned(), "Montgó".to_owned()];
    metadata::write(&path, Some("Excursió"), &tags).unwrap();
    assert_eq!(exif_number(&path, exif::Tag::Orientation), Some(6));

    let options = Options {
        size: Size::LongestSide(200),
        ..Options::default()
    };
    let exported = export::export(&photos, "a.jpg", &out, &options).unwrap();
    // Upright now, so the EXIF must no longer ask for a turn.
    let picture = image::open(&exported.path).unwrap().to_rgb8();
    assert_eq!(picture.dimensions(), (150, 200));
    assert_eq!(exif_number(&exported.path, exif::Tag::Orientation), Some(1));
    assert_eq!(
        exif_number(&exported.path, exif::Tag::PixelXDimension),
        Some(150)
    );
    let kept = metadata::read(&exported.path).unwrap();
    assert_eq!(kept.caption.as_deref(), Some("Excursió"));
    assert_eq!(kept.tags, tags);

    // Never enlarged; with nothing else to do, the copy is the file
    // itself, sideways as the camera wrote it.
    let options = Options {
        size: Size::LongestSide(4096),
        ..Options::default()
    };
    let exported = export::export(&photos, "a.jpg", &out, &options).unwrap();
    assert!(exported.copied);
    assert_eq!(exif_number(&exported.path, exif::Tag::Orientation), Some(6));
}

#[test]
fn quality_is_as_chosen_or_as_the_original() {
    let tmp = TempDir::new("quality");
    let (photos, out) = (tmp.photos(), tmp.out());
    jpeg(&photos.join("a.jpg"), 400, 300, 60);
    let source = std::fs::read(photos.join("a.jpg")).unwrap();
    assert_eq!(export::jpeg_quality(&source), Some(60));
    assert_eq!(export::jpeg_quality(b"GIF89a"), None);

    // Made smaller so that each has to be written again.
    let with = |quality| {
        let options = Options {
            size: Size::LongestSide(320),
            quality,
            ..Options::default()
        };
        let exported = export::export(&photos, "a.jpg", &out, &options).unwrap();
        let bytes = std::fs::read(exported.path).unwrap();
        (export::jpeg_quality(&bytes).unwrap(), bytes.len())
    };
    let (automatic, _) = with(Quality::Automatic);
    let (minimum, smallest) = with(Quality::Minimum);
    let (normal, middling) = with(Quality::Normal);
    let (maximum, largest) = with(Quality::Maximum);
    let (custom, _) = with(Quality::Custom(40));
    assert_eq!(
        (automatic, minimum, normal, maximum, custom),
        (60, 10, 85, 100, 40)
    );
    assert!(smallest < middling && middling < largest);

    // Asking for a quality is asking for the file to be written with it.
    let options = Options {
        quality: Quality::Normal,
        ..Options::default()
    };
    let exported = export::export(&photos, "a.jpg", &out, &options).unwrap();
    assert!(!exported.copied);
    let bytes = std::fs::read(exported.path).unwrap();
    assert_eq!(export::jpeg_quality(&bytes), Some(85));
}

#[test]
fn other_formats_become_jpeg_when_they_are_drawn() {
    let tmp = TempDir::new("formats");
    let (photos, out) = (tmp.photos(), tmp.out());
    // See-through but for a green square in the middle.
    let drawing = RgbaImage::from_fn(200, 100, |x, y| {
        if (80..120).contains(&x) && (30..70).contains(&y) {
            Rgba([0, 160, 0, 255])
        } else {
            Rgba([0, 0, 0, 0])
        }
    });
    drawing.save(photos.join("logo.png")).unwrap();
    std::fs::write(
        photos.join(".picasa.ini"),
        "[logo.png]\r\ncaption=El logotip\r\n",
    )
    .unwrap();
    let source = std::fs::read(photos.join("logo.png")).unwrap();

    // As it is, it stays a PNG.
    let copied = export::export(&photos, "logo.png", &out, &Options::default()).unwrap();
    assert!(copied.copied);
    assert_eq!(std::fs::read(out.join("logo.png")).unwrap(), source);

    let options = Options {
        size: Size::LongestSide(100),
        ..Options::default()
    };
    let exported = export::export(&photos, "logo.png", &out, &options).unwrap();
    assert_eq!(exported.path, out.join("logo.jpg"));
    assert!(exported.converted && !copied.converted);
    let bytes = std::fs::read(&exported.path).unwrap();
    assert!(bytes.starts_with(&[0xff, 0xd8]));
    let picture = image::load_from_memory(&bytes).unwrap().to_rgb8();
    assert_eq!(picture.dimensions(), (100, 50));
    // What was see-through is white, not the black stored under it.
    let corner = picture.get_pixel(3, 3);
    assert!(corner.0.iter().all(|&value| value > 240), "{corner:?}");
    let middle = picture.get_pixel(50, 25);
    assert!(middle[1] > 120 && middle[0] < 60, "{middle:?}");
    // The caption Picasa kept in the ini is in the new file, where it
    // keeps a JPEG's.
    let kept = metadata::read(&exported.path).unwrap();
    assert_eq!(kept.caption.as_deref(), Some("El logotip"));
}

#[test]
fn the_watermark_is_written_in_the_bottom_right_corner() {
    if mosaic_library::text::families().is_empty() {
        // A machine with no fonts at all has nothing to write with.
        return;
    }
    let tmp = TempDir::new("watermark");
    let (photos, out) = (tmp.photos(), tmp.out());
    RgbImage::from_pixel(600, 400, Rgb([40, 90, 160]))
        .save(photos.join("a.png"))
        .unwrap();
    let options = Options {
        watermark: Some("  © Mosaic 2026 ".to_owned()),
        ..Options::default()
    };
    let exported = export::export(&photos, "a.png", &out, &options).unwrap();
    assert!(!exported.copied);
    let picture = image::open(&exported.path).unwrap().to_rgb8();
    let written: Vec<(u32, u32)> = picture
        .enumerate_pixels()
        .filter(|(_, _, p)| p[0] > 200 && p[1] > 200 && p[2] > 200)
        .map(|(x, y, _)| (x, y))
        .collect();
    assert_ne!(written.len(), 0);
    assert!(
        written.iter().all(|&(x, y)| x > 300 && y > 360),
        "{:?}",
        written.first()
    );
    assert!(written.iter().any(|&(x, _)| x > 560));

    // A watermark of nothing but spaces is no watermark.
    let options = Options {
        watermark: Some("   ".to_owned()),
        ..Options::default()
    };
    assert!(
        export::export(&photos, "a.png", &out, &options)
            .unwrap()
            .copied
    );
}

#[test]
fn nothing_is_exported_into_the_folder_the_photos_are_in() {
    let tmp = TempDir::new("own");
    let photos = tmp.photos();
    std::fs::create_dir_all(photos.join("other")).unwrap();
    jpeg(&photos.join("a.jpg"), 40, 30, 80);
    jpeg(&photos.join("other/b.jpg"), 40, 30, 80);
    let both = [photos.join("a.jpg"), photos.join("other/b.jpg")];
    // Smaller, so that a copy would be a new, numbered file.
    let options = Options {
        size: Size::LongestSide(20),
        ..Options::default()
    };

    // The same folder however it is written, and whichever photo is in it.
    let mut spellings = vec![
        photos.clone(),
        PathBuf::from(format!("{}/", photos.display())),
        photos.join("other/.."),
        photos.join("./other"),
    ];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&photos, tmp.0.join("link")).unwrap();
        spellings.push(tmp.0.join("link"));
        spellings.push(tmp.0.join("link/other"));
    }
    for to in &spellings {
        assert!(
            export::in_own_folder(&both, to).is_some(),
            "{}",
            to.display()
        );
        let refused = export::export_all(&both, to, &options).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
    }
    assert!(matches!(
        export::export(&photos, "a.jpg", &spellings[1], &options),
        Err(Failure::Other(_))
    ));
    assert_eq!(listing(&photos), ["a.jpg", "other"]);
    assert_eq!(listing(&photos.join("other")), ["b.jpg"]);

    // A folder inside it is another folder, there yet or not.
    for to in [photos.join("other"), photos.join("new/deeper")] {
        let one = &both[..1];
        assert_eq!(export::in_own_folder(one, &to), None);
        let report = export::export_all(one, &to, &options).unwrap();
        assert_eq!(report.exported.len(), 1);
        assert_eq!(report.exported[0].path, to.join("a.jpg"));
    }
}
