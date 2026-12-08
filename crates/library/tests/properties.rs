//! What the Properties panel lists, of files made up here: a camera's
//! JPEG, a picture no camera made, a RAW file and a video.

use std::path::PathBuf;

use image::{ImageBuffer, Rgb, RgbImage};
use mosaic_library::fixtures::{self, Raw};
use mosaic_library::properties::{self, Field, Value};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mosaic-properties-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

#[test]
fn a_cameras_jpeg_says_what_picasa_listed_in_picasas_order() {
    let dir = temp_dir("jpeg");
    let path = dir.join("DSCN0158.JPG");
    let picture = RgbImage::from_pixel(64, 48, Rgb([90, 120, 150]));
    std::fs::write(&path, fixtures::camera_jpeg(&picture)).unwrap();
    let read = properties::read(&path).unwrap();
    let changed = std::fs::metadata(&path).unwrap().modified().unwrap();
    let size = std::fs::metadata(&path).unwrap().len();

    // As the panel of this camera reads in a screenshot of Picasa 3.9,
    // down to the exposure program.
    let expected = [
        (Field::Location, text(&dir.display().to_string())),
        (Field::FileSize, Value::Bytes(size)),
        (Field::Dimensions, Value::Pixels(64, 48)),
        (Field::CameraMake, text("NIKON")),
        (Field::CameraModel, text("COOLPIX S210")),
        (Field::CameraDate, text("2012:07:03 19:47:52")),
        (Field::DigitizedDate, text("2012:07:03 19:47:52")),
        (Field::ModifiedDate, text("2012:07:03 19:47:52")),
        (Field::FileDate, Value::Time(changed)),
        (Field::Orientation, Value::Term("orientation.normal")),
        (Field::Flash, Value::Term("flash.not_used")),
        (Field::FocalLength, text("6.3mm")),
        (Field::FocalLength35, text("38mm")),
        (Field::ExposureTime, text("0.00375657s (1/266)")),
        (Field::FNumber, text("f/3.1")),
        (Field::Iso, text("64")),
        (Field::WhiteBalance, Value::Term("white_balance.auto")),
        (Field::MeteringMode, Value::Term("metering.matrix")),
        (Field::ExposureProgram, Value::Term("program.program")),
        (Field::ExposureBias, text("+0.33")),
        (Field::ExposureMode, Value::Term("exposure_mode.auto")),
        (Field::MaxAperture, text("f/3.1")),
        (Field::Latitude, text("41.403389° N")),
        (Field::Longitude, text("2.174000° E")),
        (Field::Altitude, text("12.5m")),
        (Field::JpegQuality, text("90 (444)")),
        (Field::UniqueId, text("0cb4bf9198ffbee1ab4c5616d866583e")),
        (Field::XResolution, text("300")),
        (Field::YResolution, text("300")),
        (Field::ResolutionUnit, Value::Term("unit.inches")),
        (Field::Software, text("COOLPIX S210 V1.0")),
        (Field::ColorSpace, text("sRGB")),
    ];
    let rows: Vec<_> = read
        .rows
        .iter()
        .map(|r| (r.field, r.value.clone()))
        .collect();
    assert_eq!(rows, expected);

    // And the line under its histogram.
    let camera = &read.camera;
    assert_eq!(camera.name.as_deref(), Some("NIKON COOLPIX S210"));
    assert_eq!(camera.focal_length.as_deref(), Some("6.3mm"));
    assert_eq!(camera.focal_length_35.as_deref(), Some("38mm"));
    assert_eq!(camera.exposure.as_deref(), Some("1/266s"));
    assert_eq!(camera.aperture.as_deref(), Some("f/3.1"));
    assert_eq!(camera.iso.as_deref(), Some("64"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_picture_no_camera_made_lists_only_what_the_file_has() {
    let dir = temp_dir("plain");
    let png = dir.join("drawing.png");
    RgbImage::from_pixel(30, 20, Rgb([1, 2, 3]))
        .save(&png)
        .unwrap();
    let read = properties::read(&png).unwrap();
    let fields: Vec<_> = read.rows.iter().map(|row| row.field).collect();
    assert_eq!(
        fields,
        [
            Field::Location,
            Field::FileSize,
            Field::Dimensions,
            Field::FileDate
        ]
    );
    assert_eq!(read.get(Field::Dimensions), Some(&Value::Pixels(30, 20)));
    assert!(read.camera.is_empty());

    // A JPEG without EXIF still says how it was written.
    let jpeg = dir.join("scan.jpg");
    RgbImage::from_pixel(30, 20, Rgb([1, 2, 3]))
        .save(&jpeg)
        .unwrap();
    let read = properties::read(&jpeg).unwrap();
    assert!(matches!(read.get(Field::JpegQuality), Some(Value::Text(q)) if q.ends_with("(444)")));
    assert_eq!(read.get(Field::CameraModel), None);

    // A file that is no picture at all has a place, a size and a date.
    let broken = dir.join("broken.jpg");
    std::fs::write(&broken, b"not a picture").unwrap();
    let read = properties::read(&broken).unwrap();
    let fields: Vec<_> = read.rows.iter().map(|row| row.field).collect();
    assert_eq!(fields, [Field::Location, Field::FileSize, Field::FileDate]);
    assert!(properties::read(&dir.join("gone.jpg")).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_raw_file_says_what_its_camera_recorded() {
    let dir = temp_dir("raw");
    let path = dir.join("IMG_0001.dng");
    let sensor = ImageBuffer::from_pixel(64, 48, Rgb([9000u16, 9000, 9000]));
    let preview = RgbImage::from_pixel(64, 48, Rgb([120, 120, 120]));
    let raw = Raw {
        sensor: &sensor,
        preview: Some(&preview),
        orientation: 6,
        taken: "2019:08:03 17:20:05",
    };
    std::fs::write(&path, fixtures::dng(&raw)).unwrap();
    let read = properties::read(&path).unwrap();
    assert_eq!(read.get(Field::CameraMake), Some(&text("Mosaic")));
    assert_eq!(read.get(Field::CameraModel), Some(&text("Test Camera")));
    assert_eq!(
        read.get(Field::CameraDate),
        Some(&text("2019:08:03 17:20:05"))
    );
    assert_eq!(
        read.get(Field::Orientation),
        Some(&Value::Term("orientation.rotated_90"))
    );
    // Upright, as everything else says of a RAW file.
    assert_eq!(read.get(Field::Dimensions), Some(&Value::Pixels(48, 64)));
    // The quality is of a JPEG, which this is not, whatever is inside it.
    assert_eq!(read.get(Field::JpegQuality), None);
    assert_eq!(read.camera.name.as_deref(), Some("Mosaic Test Camera"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_video_says_what_its_file_says() {
    let dir = temp_dir("video");
    let path = dir.join("clip.mp4");
    std::fs::write(&path, fixtures::quicktime(1_500_000_000, false)).unwrap();
    let read = properties::read(&path).unwrap();
    let fields: Vec<_> = read.rows.iter().map(|row| row.field).collect();
    assert_eq!(
        fields,
        [
            Field::Location,
            Field::FileSize,
            Field::Dimensions,
            Field::Duration,
            Field::CameraDate,
            Field::FileDate
        ]
    );
    assert_eq!(
        read.get(Field::Dimensions),
        Some(&Value::Pixels(1920, 1080))
    );
    assert_eq!(read.get(Field::Duration), Some(&Value::Seconds(12.5)));
    assert!(read.camera.is_empty());

    // One of a kind that is not read is still a file.
    let other = dir.join("clip.mkv");
    std::fs::write(&other, b"matroska").unwrap();
    let read = properties::read(&other).unwrap();
    let fields: Vec<_> = read.rows.iter().map(|row| row.field).collect();
    assert_eq!(fields, [Field::Location, Field::FileSize, Field::FileDate]);
    std::fs::remove_dir_all(dir).unwrap();
}
