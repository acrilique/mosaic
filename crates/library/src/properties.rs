//! What Picasa's Properties panel listed of a file: where it is and how
//! large, then what the camera recorded in it, in Picasa's order and
//! with Picasa's way of writing each value. A value that is a word
//! ("Normal", "Not Used") is given as the name of the word, for the app
//! to say in the user's language.

use std::io::{self, Cursor};
use std::path::Path;
use std::time::SystemTime;

use exif::{Context, Exif, In, Tag, Value as Raw};

/// A line of the panel, in the order the panel has them. Down to the
/// exposure program the order is Picasa's; after it, it is ours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Location,
    FileSize,
    Dimensions,
    Duration,
    CameraMake,
    CameraModel,
    CameraDate,
    DigitizedDate,
    ModifiedDate,
    FileDate,
    Orientation,
    Flash,
    FocalLength,
    FocalLength35,
    ExposureTime,
    FNumber,
    Iso,
    WhiteBalance,
    MeteringMode,
    ExposureProgram,
    ExposureBias,
    ExposureMode,
    MaxAperture,
    Lens,
    Latitude,
    Longitude,
    Altitude,
    JpegQuality,
    UniqueId,
    XResolution,
    YResolution,
    ResolutionUnit,
    Software,
    ColorSpace,
    Artist,
    Copyright,
}

impl Field {
    pub const ALL: [Field; 36] = [
        Field::Location,
        Field::FileSize,
        Field::Dimensions,
        Field::Duration,
        Field::CameraMake,
        Field::CameraModel,
        Field::CameraDate,
        Field::DigitizedDate,
        Field::ModifiedDate,
        Field::FileDate,
        Field::Orientation,
        Field::Flash,
        Field::FocalLength,
        Field::FocalLength35,
        Field::ExposureTime,
        Field::FNumber,
        Field::Iso,
        Field::WhiteBalance,
        Field::MeteringMode,
        Field::ExposureProgram,
        Field::ExposureBias,
        Field::ExposureMode,
        Field::MaxAperture,
        Field::Lens,
        Field::Latitude,
        Field::Longitude,
        Field::Altitude,
        Field::JpegQuality,
        Field::UniqueId,
        Field::XResolution,
        Field::YResolution,
        Field::ResolutionUnit,
        Field::Software,
        Field::ColorSpace,
        Field::Artist,
        Field::Copyright,
    ];

    /// What the app's texts call it.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Field::Location => "location",
            Field::FileSize => "file_size",
            Field::Dimensions => "dimensions",
            Field::Duration => "duration",
            Field::CameraMake => "camera_make",
            Field::CameraModel => "camera_model",
            Field::CameraDate => "camera_date",
            Field::DigitizedDate => "digitized_date",
            Field::ModifiedDate => "modified_date",
            Field::FileDate => "file_date",
            Field::Orientation => "orientation",
            Field::Flash => "flash",
            Field::FocalLength => "focal_length",
            Field::FocalLength35 => "focal_length_35",
            Field::ExposureTime => "exposure_time",
            Field::FNumber => "f_number",
            Field::Iso => "iso",
            Field::WhiteBalance => "white_balance",
            Field::MeteringMode => "metering_mode",
            Field::ExposureProgram => "exposure_program",
            Field::ExposureBias => "exposure_bias",
            Field::ExposureMode => "exposure_mode",
            Field::MaxAperture => "max_aperture",
            Field::Lens => "lens",
            Field::Latitude => "latitude",
            Field::Longitude => "longitude",
            Field::Altitude => "altitude",
            Field::JpegQuality => "jpeg_quality",
            Field::UniqueId => "unique_id",
            Field::XResolution => "x_resolution",
            Field::YResolution => "y_resolution",
            Field::ResolutionUnit => "resolution_unit",
            Field::Software => "software",
            Field::ColorSpace => "color_space",
            Field::Artist => "artist",
            Field::Copyright => "copyright",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// The same in every language.
    Text(String),
    /// A word, by what the app's texts call it.
    Term(&'static str),
    Bytes(u64),
    Pixels(u32, u32),
    Time(SystemTime),
    Seconds(f32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub field: Field,
    pub value: Value,
}

/// The line under Picasa's histogram: the camera and how it was set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Camera {
    /// Maker and model as one name.
    pub name: Option<String>,
    /// "32.0mm".
    pub focal_length: Option<String>,
    /// "51mm".
    pub focal_length_35: Option<String>,
    /// "1/250s".
    pub exposure: Option<String>,
    /// "f/10.0".
    pub aperture: Option<String>,
    pub iso: Option<String>,
}

impl Camera {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Camera::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Properties {
    pub rows: Vec<Property>,
    pub camera: Camera,
}

impl Properties {
    #[must_use]
    pub fn get(&self, field: Field) -> Option<&Value> {
        let row = self.rows.iter().find(|row| row.field == field)?;
        Some(&row.value)
    }
}

const ORIENTATIONS: [(u32, &str); 8] = [
    (1, "orientation.normal"),
    (2, "orientation.mirrored"),
    (3, "orientation.rotated_180"),
    (4, "orientation.flipped"),
    (5, "orientation.mirrored_270"),
    (6, "orientation.rotated_90"),
    (7, "orientation.mirrored_90"),
    (8, "orientation.rotated_270"),
];
const FLASH: [(u32, &str); 2] = [(0, "flash.not_used"), (1, "flash.used")];
const WHITE_BALANCE: [(u32, &str); 2] = [(0, "white_balance.auto"), (1, "white_balance.manual")];
const METERING: [(u32, &str); 7] = [
    (1, "metering.average"),
    (2, "metering.center_weighted"),
    (3, "metering.spot"),
    (4, "metering.multi_spot"),
    (5, "metering.matrix"),
    (6, "metering.partial"),
    (255, "metering.other_mode"),
];
const PROGRAMS: [(u32, &str); 8] = [
    (1, "program.manual"),
    (2, "program.program"),
    (3, "program.aperture_priority"),
    (4, "program.shutter_priority"),
    (5, "program.creative"),
    (6, "program.action"),
    (7, "program.portrait"),
    (8, "program.landscape"),
];
const EXPOSURE_MODES: [(u32, &str); 3] = [
    (0, "exposure_mode.auto"),
    (1, "exposure_mode.manual"),
    (2, "exposure_mode.bracket"),
];
const UNITS: [(u32, &str); 2] = [(2, "unit.inches"), (3, "unit.centimeters")];
const UNCALIBRATED: &str = "color_space.uncalibrated";

/// Every word a [`Value::Term`] can be.
pub fn terms() -> impl Iterator<Item = &'static str> {
    let tables: [&[(u32, &str)]; 7] = [
        &ORIENTATIONS,
        &FLASH,
        &WHITE_BALANCE,
        &METERING,
        &PROGRAMS,
        &EXPOSURE_MODES,
        &UNITS,
    ];
    let words = tables.into_iter().flatten().map(|(_, term)| *term);
    words.chain([UNCALIBRATED])
}

/// The EXIF of a file, which for some cameras' RAW files is in several
/// pieces.
struct Tags(Vec<Exif>);

impl Tags {
    /// By number where the tag is of the camera's settings: the pieces
    /// of Canon's newer files are each a directory of its own, and a
    /// reader takes the tags of any first directory for a picture's.
    fn field(&self, tag: Tag) -> Option<&exif::Field> {
        let find = |tag: Tag| {
            self.0
                .iter()
                .find_map(|exif| exif.get_field(tag, In::PRIMARY))
        };
        find(tag).or_else(|| {
            let Tag(context, number) = tag;
            (context == Context::Exif).then(|| find(Tag(Context::Tiff, number)))?
        })
    }

    fn text(&self, tag: Tag) -> Option<String> {
        let text = match &self.field(tag)?.value {
            Raw::Ascii(lines) => String::from_utf8_lossy(lines.first()?).into_owned(),
            _ => return None,
        };
        let text = text.trim_matches(['\0', ' ']).to_owned();
        (!text.is_empty()).then_some(text)
    }

    fn number(&self, tag: Tag) -> Option<f64> {
        match &self.field(tag)?.value {
            Raw::Rational(values) => {
                let value = values.first()?;
                (value.denom != 0).then(|| value.to_f64())
            }
            Raw::SRational(values) => {
                let value = values.first()?;
                (value.denom != 0).then(|| value.to_f64())
            }
            Raw::Float(values) => values.first().map(|v| f64::from(*v)),
            Raw::Double(values) => values.first().copied(),
            other => other.get_uint(0).map(f64::from),
        }
    }

    fn whole(&self, tag: Tag) -> Option<u32> {
        self.field(tag)?.value.get_uint(0)
    }

    fn term(&self, tag: Tag, table: &[(u32, &'static str)]) -> Option<Value> {
        let code = self.whole(tag)?;
        let found = table.iter().find(|(known, _)| *known == code);
        found.map(|(_, term)| Value::Term(term))
    }

    /// Degrees, minutes and seconds as degrees, with the side of the
    /// equator or of Greenwich they are on.
    fn degrees(&self, tag: Tag, side: Tag) -> Option<String> {
        let Raw::Rational(parts) = &self.field(tag)?.value else {
            return None;
        };
        let part = |at: usize| {
            parts
                .get(at)
                .filter(|p| p.denom != 0)
                .map(exif::Rational::to_f64)
        };
        let degrees = part(0)? + part(1).unwrap_or(0.) / 60. + part(2).unwrap_or(0.) / 3600.;
        let side = self.text(side).unwrap_or_default();
        Some(format!("{degrees:.6}° {side}").trim_end().to_owned())
    }
}

/// A number without the zeros a fixed count of decimals leaves behind.
fn trimmed(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

/// As C's `%g` writes a number: six digits that count.
fn six_digits(value: f64) -> String {
    if value <= 0. {
        return "0".to_owned();
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and 12, by the clamp"
    )]
    let decimals = (5. - value.log10().floor()).clamp(0., 12.) as usize;
    trimmed(&format!("{value:.decimals$}")).to_owned()
}

/// The exposure time as a fraction of a second, which is how cameras
/// show it.
fn fraction(seconds: f64) -> Option<String> {
    (seconds > 0. && seconds < 1.).then(|| format!("1/{:.0}", 1. / seconds))
}

/// Picasa's panel: "0.00375657s (1/266)".
#[must_use]
pub fn exposure_time(seconds: f64) -> String {
    let plain = six_digits(seconds);
    match fraction(seconds) {
        Some(fraction) => format!("{plain}s ({fraction})"),
        None => format!("{plain}s"),
    }
}

/// Picasa's histogram box: "1/266s".
#[must_use]
pub fn shutter(seconds: f64) -> String {
    match fraction(seconds) {
        Some(fraction) => format!("{fraction}s"),
        None => format!("{}s", trimmed(&format!("{seconds:.1}"))),
    }
}

/// "f/3.1", and "f/10.0".
#[must_use]
pub fn f_number(number: f64) -> String {
    format!("f/{number:.1}")
}

/// "6.4mm" and "55mm", as the panel has them.
#[must_use]
pub fn millimetres(length: f64) -> String {
    format!("{}mm", trimmed(&format!("{length:.1}")))
}

/// "+0.33", "-1" and "0".
#[must_use]
pub fn exposure_bias(steps: f64) -> String {
    if steps.abs() < 0.005 {
        return "0".to_owned();
    }
    trimmed(&format!("{steps:+.2}")).to_owned()
}

/// Maker and model as the histogram box names a camera: "NIKON COOLPIX
/// S210", but "Canon EOS DIGITAL REBEL" once, since Canon's model says
/// Canon again.
fn camera_name(make: Option<&str>, model: Option<&str>) -> Option<String> {
    match (make, model) {
        (Some(make), Some(model)) => {
            let first = make.split_whitespace().next().unwrap_or(make);
            let repeated = model
                .to_ascii_lowercase()
                .starts_with(&first.to_ascii_lowercase());
            Some(if repeated {
                model.to_owned()
            } else {
                format!("{make} {model}")
            })
        }
        (one, other) => one.or(other).map(str::to_owned),
    }
}

/// The EXIF of a TIFF, whole or cut short, as far as it can be read.
fn read_tiff(data: Vec<u8>) -> Option<Exif> {
    let mut reader = exif::Reader::new();
    reader.continue_on_error(true);
    let read = reader.read_raw(data);
    read.or_else(|error| error.distill_partial_result(|_| {}))
        .ok()
}

fn read_container(data: &[u8]) -> Option<Exif> {
    let mut reader = exif::Reader::new();
    reader.continue_on_error(true);
    let read = reader.read_from_container(&mut Cursor::new(data));
    read.or_else(|error| error.distill_partial_result(|_| {}))
        .ok()
}

/// The directories Canon's newer RAW files keep in boxes of their own.
fn canon_boxes(data: &[u8]) -> Vec<Exif> {
    /// Where those boxes are: before the pictures, which are megabytes.
    const HEAD: usize = 1 << 20;
    let head = &data[..data.len().min(HEAD)];
    let boxed = |name: &[u8]| {
        let at = head.windows(4).position(|window| window == name)?;
        let size = u32::from_be_bytes(*data.get(at.checked_sub(4)?..)?.first_chunk::<4>()?);
        let end = (at - 4).checked_add(size as usize)?.min(data.len());
        read_tiff(data.get(at + 4..end)?.to_vec())
    };
    [b"CMT1", b"CMT2"]
        .into_iter()
        .filter_map(|name| boxed(name))
        .collect()
}

/// `again` reads the file once more. A camera's file is tens of
/// megabytes and the reader keeps the one it is given, so it is handed
/// over rather than copied, and wanted back only if it could not be read.
fn raw_tags(mut data: Vec<u8>, again: impl FnOnce() -> Option<Vec<u8>>) -> Tags {
    if data.get(4..8) == Some(b"ftyp") {
        return Tags(canon_boxes(&data));
    }
    // Fuji's is no TIFF: what it says is in the camera's picture.
    let from_picture = |data: &[u8]| {
        let preview = crate::raw::inspect(data).preview?;
        read_container(data.get(preview.start..)?)
    };
    if !(data.starts_with(b"II") || data.starts_with(b"MM")) {
        return Tags(from_picture(&data).into_iter().collect());
    }
    // Olympus and Panasonic write a TIFF under a number of their own.
    if matches!(data.get(..4), Some(b"IIRO" | b"IIRS" | b"IIU\0")) {
        data[2..4].copy_from_slice(&[42, 0]);
    }
    let found = read_tiff(data).or_else(|| from_picture(&again()?));
    Tags(found.into_iter().collect())
}

/// How a JPEG keeps its colours, as Picasa wrote it beside the quality:
/// 444 when each pixel has its own, 422 and 420 when neighbours share.
fn subsampling(jpeg: &[u8]) -> Option<&'static str> {
    let mut at = 2;
    loop {
        let head = jpeg.get(at..at + 4)?;
        let (marker, length) = (head[1], usize::from(u16::from_be_bytes([head[2], head[3]])));
        if head[0] != 0xff || marker == 0xda {
            return None;
        }
        if matches!(marker, 0xc0..=0xc2) {
            let frame = jpeg.get(at + 4..at + 2 + length)?;
            // Three bytes for each of the picture's parts, after six
            // for its size: the second says how finely it is kept.
            return match (frame.get(5)?, frame.get(7)?) {
                (1, _) => None,
                (_, 0x11) => Some("444"),
                (_, 0x21) => Some("422"),
                (_, 0x22) => Some("420"),
                _ => None,
            };
        }
        at += 2 + length;
    }
}

/// The lines the camera's part of a file gives, with those of the file
/// itself that Picasa had among them.
fn camera_rows(
    tags: &Tags,
    changed: SystemTime,
    quality: Option<String>,
    rows: &mut Vec<Property>,
) -> Camera {
    let mut add = |field: Field, value: Option<Value>| {
        rows.extend(value.map(|value| Property { field, value }));
    };
    let text = |tag: Tag| tags.text(tag).map(Value::Text);
    let make = tags.text(Tag::Make);
    let model = tags.text(Tag::Model);
    let focal = tags.number(Tag::FocalLength).filter(|f| *f > 0.);
    let focal_35 = tags.whole(Tag::FocalLengthIn35mmFilm).filter(|f| *f > 0);
    let time = tags.number(Tag::ExposureTime).filter(|t| *t > 0.);
    let aperture = tags.number(Tag::FNumber).filter(|f| *f > 0.);
    let iso = tags.whole(Tag::PhotographicSensitivity);

    add(Field::CameraMake, make.clone().map(Value::Text));
    add(Field::CameraModel, model.clone().map(Value::Text));
    add(Field::CameraDate, text(Tag::DateTimeOriginal));
    add(Field::DigitizedDate, text(Tag::DateTimeDigitized));
    add(Field::ModifiedDate, text(Tag::DateTime));
    add(Field::FileDate, Some(Value::Time(changed)));
    add(
        Field::Orientation,
        tags.term(Tag::Orientation, &ORIENTATIONS),
    );
    let flash = tags.whole(Tag::Flash).map(|flash| flash & 1);
    let flash = flash.and_then(|fired| FLASH.iter().find(|(known, _)| *known == fired));
    add(Field::Flash, flash.map(|(_, term)| Value::Term(term)));
    add(Field::FocalLength, focal.map(millimetres).map(Value::Text));
    let equivalent = focal_35.map(|f| format!("{f}mm"));
    add(Field::FocalLength35, equivalent.clone().map(Value::Text));
    add(
        Field::ExposureTime,
        time.map(exposure_time).map(Value::Text),
    );
    add(Field::FNumber, aperture.map(f_number).map(Value::Text));
    add(Field::Iso, iso.map(|iso| Value::Text(iso.to_string())));
    add(
        Field::WhiteBalance,
        tags.term(Tag::WhiteBalance, &WHITE_BALANCE),
    );
    add(Field::MeteringMode, tags.term(Tag::MeteringMode, &METERING));
    add(
        Field::ExposureProgram,
        tags.term(Tag::ExposureProgram, &PROGRAMS),
    );
    let bias = tags.number(Tag::ExposureBiasValue);
    add(
        Field::ExposureBias,
        bias.map(exposure_bias).map(Value::Text),
    );
    add(
        Field::ExposureMode,
        tags.term(Tag::ExposureMode, &EXPOSURE_MODES),
    );
    // Written as the exponent of a power of the square root of two.
    let widest = tags.number(Tag::MaxApertureValue);
    let widest = widest.map(|apex| f_number(2f64.powf(apex / 2.)));
    add(Field::MaxAperture, widest.map(Value::Text));
    add(Field::Lens, text(Tag::LensModel));
    let place = |tag, side| tags.degrees(tag, side).map(Value::Text);
    add(
        Field::Latitude,
        place(Tag::GPSLatitude, Tag::GPSLatitudeRef),
    );
    add(
        Field::Longitude,
        place(Tag::GPSLongitude, Tag::GPSLongitudeRef),
    );
    let below = tags.whole(Tag::GPSAltitudeRef) == Some(1);
    let height = tags.number(Tag::GPSAltitude);
    let height = height.map(|metres| if below { -metres } else { metres });
    let height = height.map(|metres| format!("{}m", trimmed(&format!("{metres:.1}"))));
    add(Field::Altitude, height.map(Value::Text));
    add(Field::JpegQuality, quality.map(Value::Text));
    add(Field::UniqueId, text(Tag::ImageUniqueID));
    let dots = |tag| tags.number(tag).map(six_digits).map(Value::Text);
    add(Field::XResolution, dots(Tag::XResolution));
    add(Field::YResolution, dots(Tag::YResolution));
    add(
        Field::ResolutionUnit,
        tags.term(Tag::ResolutionUnit, &UNITS),
    );
    add(Field::Software, text(Tag::Software));
    let colours = tags.whole(Tag::ColorSpace).and_then(|space| match space {
        1 => Some(Value::Text("sRGB".to_owned())),
        2 => Some(Value::Text("Adobe RGB".to_owned())),
        0xffff => Some(Value::Term(UNCALIBRATED)),
        _ => None,
    });
    add(Field::ColorSpace, colours);
    add(Field::Artist, text(Tag::Artist));
    add(Field::Copyright, text(Tag::Copyright));

    Camera {
        name: camera_name(make.as_deref(), model.as_deref()),
        focal_length: focal.map(|f| format!("{f:.1}mm")),
        focal_length_35: equivalent,
        exposure: time.map(shutter),
        aperture: aperture.map(f_number),
        iso: iso.map(|iso| iso.to_string()),
    }
}

/// Reads what the panel lists of a file. A file the camera's part of
/// cannot be read of still has a place, a size and a date.
pub fn read(path: &Path) -> io::Result<Properties> {
    let file = std::fs::metadata(path)?;
    let folder = path.parent().unwrap_or(Path::new(""));
    let mut rows = vec![
        Property {
            field: Field::Location,
            value: Value::Text(folder.display().to_string()),
        },
        Property {
            field: Field::FileSize,
            value: Value::Bytes(file.len()),
        },
    ];
    let add = |field: Field, value: Option<Value>, rows: &mut Vec<Property>| {
        rows.extend(value.map(|value| Property { field, value }));
    };
    let changed = file.modified()?;
    if crate::video::is_video(path) {
        // Never read whole: a video can be larger than the memory.
        let facts = crate::video::facts(path).unwrap_or_default();
        let pixels = facts
            .size
            .map(|(width, height)| Value::Pixels(width, height));
        add(Field::Dimensions, pixels, &mut rows);
        add(
            Field::Duration,
            facts.seconds.map(Value::Seconds),
            &mut rows,
        );
        let made = facts.taken.map(|taken| taken.format("%Y:%m:%d %H:%M:%S"));
        let made = made.map(|made| Value::Text(made.to_string()));
        add(Field::CameraDate, made, &mut rows);
        add(Field::FileDate, Some(Value::Time(changed)), &mut rows);
        let camera = Camera::default();
        return Ok(Properties { rows, camera });
    }
    let pixels = crate::render::dimensions(path);
    let pixels = pixels.map(|(width, height)| Value::Pixels(width, height));
    add(Field::Dimensions, pixels, &mut rows);
    let data = std::fs::read(path)?;
    let quality = crate::export::jpeg_quality(&data).map(|quality| match subsampling(&data) {
        Some(colours) => format!("{quality} ({colours})"),
        None => quality.to_string(),
    });
    let tags = if crate::raw::is_raw(path) {
        raw_tags(data, || std::fs::read(path).ok())
    } else {
        Tags(read_container(&data).into_iter().collect())
    };
    let camera = camera_rows(&tags, changed, quality, &mut rows);
    Ok(Properties { rows, camera })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn values_are_written_as_picasa_wrote_them() {
        // The panel of a Coolpix S210, as a screenshot of Picasa 3.9 has it.
        assert_eq!(exposure_time(10. / 2662.), "0.00375657s (1/266)");
        assert_eq!(exposure_time(1. / 250.), "0.004s (1/250)");
        assert_eq!(exposure_time(2.5), "2.5s");
        assert_eq!(exposure_time(30.), "30s");
        assert_eq!(f_number(3.1), "f/3.1");
        assert_eq!(f_number(10.), "f/10.0");
        assert_eq!(millimetres(6.3), "6.3mm");
        assert_eq!(millimetres(55.), "55mm");
        // And its histogram box.
        assert_eq!(shutter(10. / 2662.), "1/266s");
        assert_eq!(shutter(1. / 250.), "1/250s");
        assert_eq!(shutter(2.), "2s");
        assert_eq!(shutter(2.5), "2.5s");
        assert_eq!(exposure_bias(0.), "0");
        assert_eq!(exposure_bias(1. / 3.), "+0.33");
        assert_eq!(exposure_bias(-1.), "-1");
        assert_eq!(exposure_bias(-0.5), "-0.5");
    }

    #[test]
    fn a_camera_is_named_once() {
        let name = |make, model| camera_name(Some(make), Some(model));
        assert_eq!(
            name("NIKON", "COOLPIX S210").as_deref(),
            Some("NIKON COOLPIX S210")
        );
        assert_eq!(
            name("Canon", "Canon EOS DIGITAL REBEL").as_deref(),
            Some("Canon EOS DIGITAL REBEL")
        );
        assert_eq!(
            name("NIKON CORPORATION", "NIKON D50").as_deref(),
            Some("NIKON D50")
        );
        assert_eq!(camera_name(None, Some("C945")).as_deref(), Some("C945"));
        assert_eq!(camera_name(None, None), None);
    }

    #[test]
    fn every_field_has_its_own_name_and_place() {
        let mut keys: Vec<_> = Field::ALL.iter().map(|field| field.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Field::ALL.len());
        let mut words: Vec<_> = terms().collect();
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), terms().count());
    }

    #[test]
    fn the_pieces_of_a_canon_file_are_read_together() {
        let boxed = |name: &[u8; 4], body: &[u8]| {
            let mut out = u32::try_from(body.len() + 8)
                .unwrap()
                .to_be_bytes()
                .to_vec();
            out.extend(name);
            out.extend(body);
            out
        };
        let piece = |entries| {
            let mut tiff = b"II*\0\x08\0\0\0".to_vec();
            fixtures::directory(&mut tiff, entries);
            tiff
        };
        let camera = piece(vec![fixtures::text(0x0110, "EOS R5")]);
        let settings = piece(vec![
            fixtures::rationals(0x829a, &[(1, 500)]),
            fixtures::shorts(0x8827, &[400]),
        ]);
        let mut file = boxed(b"ftyp", b"crx isom");
        file.extend(boxed(b"CMT1", &camera));
        file.extend(boxed(b"CMT2", &settings));
        let tags = raw_tags(file, || None);
        let mut rows = Vec::new();
        let camera = camera_rows(&tags, SystemTime::UNIX_EPOCH, None, &mut rows);
        assert_eq!(camera.name.as_deref(), Some("EOS R5"));
        assert_eq!(camera.exposure.as_deref(), Some("1/500s"));
        assert_eq!(camera.iso.as_deref(), Some("400"));
    }
}
