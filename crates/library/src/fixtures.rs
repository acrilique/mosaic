//! Files made up for tests, here and in the app: small enough to be
//! written each time, so that no camera's file has to be kept with the
//! sources.

use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;

/// One entry of a TIFF directory: its tag, the kind of its values, how
/// many they are, and their bytes.
pub(crate) struct Entry(u16, u16, u32, Vec<u8>);

pub(crate) fn shorts(tag: u16, values: &[u16]) -> Entry {
    let bytes = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    Entry(tag, 3, u32::try_from(values.len()).unwrap_or(0), bytes)
}

fn longs(tag: u16, values: &[u32]) -> Entry {
    let bytes = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    Entry(tag, 4, u32::try_from(values.len()).unwrap_or(0), bytes)
}

pub(crate) fn text(tag: u16, value: &str) -> Entry {
    let mut bytes = value.as_bytes().to_vec();
    bytes.push(0);
    Entry(tag, 2, u32::try_from(bytes.len()).unwrap_or(0), bytes)
}

/// Fractions as EXIF writes them: one number over another.
pub(crate) fn rationals(tag: u16, values: &[(u32, u32)]) -> Entry {
    let bytes = values
        .iter()
        .flat_map(|(over, under)| [over.to_le_bytes(), under.to_le_bytes()].concat())
        .collect();
    Entry(tag, 5, u32::try_from(values.len()).unwrap_or(0), bytes)
}

/// Whole numbers over ten thousand, signed or not.
fn fractions(tag: u16, kind: u16, values: &[i32]) -> Entry {
    let bytes = values
        .iter()
        .flat_map(|v| [v.to_le_bytes(), 10_000i32.to_le_bytes()].concat())
        .collect();
    Entry(tag, kind, u32::try_from(values.len()).unwrap_or(0), bytes)
}

/// Appends a directory to `file`, with the values too long for their
/// entry after it, and says where it starts. `patch` names the entries
/// whose value is the place of something written later.
pub(crate) fn directory(file: &mut Vec<u8>, mut entries: Vec<Entry>) -> usize {
    entries.sort_by_key(|entry| entry.0);
    let start = file.len();
    let mut after = start + 2 + entries.len() * 12 + 4;
    let mut table = u16::try_from(entries.len())
        .unwrap_or(0)
        .to_le_bytes()
        .to_vec();
    let mut values = Vec::new();
    for Entry(tag, kind, count, bytes) in entries {
        table.extend(tag.to_le_bytes());
        table.extend(kind.to_le_bytes());
        table.extend(count.to_le_bytes());
        if bytes.len() <= 4 {
            let mut inline = bytes;
            inline.resize(4, 0);
            table.extend(inline);
        } else {
            table.extend(u32::try_from(after).unwrap_or(0).to_le_bytes());
            after += bytes.len() + bytes.len() % 2;
            values.extend(&bytes);
            if bytes.len() % 2 == 1 {
                values.push(0);
            }
        }
    }
    table.extend(0u32.to_le_bytes());
    file.extend(table);
    file.extend(values);
    start
}

/// What a RAW file made by [`dng`] holds.
pub struct Raw<'a> {
    /// What the sensor saw: red, green and blue of each of its pixels,
    /// of which it keeps one, as sensors do.
    pub sensor: &'a image::ImageBuffer<image::Rgb<u16>, Vec<u16>>,
    /// The picture the camera made of it, if it left one.
    pub preview: Option<&'a RgbImage>,
    /// The EXIF orientation, 1 to 8.
    pub orientation: u16,
    /// As EXIF writes it: "2019:08:03 17:20:05".
    pub taken: &'a str,
}

/// A RAW file in Adobe's format, as a camera that writes it would make
/// one: the sensor's data unpacked, and before it the camera's picture.
///
/// # Panics
///
/// If the camera's picture cannot be written as a JPEG, which a picture
/// with pixels can.
#[must_use]
pub fn dng(raw: &Raw<'_>) -> Vec<u8> {
    let (width, height) = raw.sensor.dimensions();
    let mut data = Vec::with_capacity(width as usize * height as usize * 2);
    for (x, y, pixel) in raw.sensor.enumerate_pixels() {
        // Red and green on the even rows, green and blue on the odd.
        let colour = match (x % 2, y % 2) {
            (0, 0) => 0,
            (1, 1) => 2,
            _ => 1,
        };
        data.extend(pixel.0[colour].to_le_bytes());
    }
    let mut jpeg = Vec::new();
    if let Some(preview) = raw.preview {
        JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(preview)
            .expect("a picture that can be written as a JPEG");
    }

    let mut file = b"II*\x00\x00\x00\x00\x00".to_vec();
    let data_at = file.len();
    file.extend(&data);
    let jpeg_at = file.len();
    file.extend(&jpeg);
    if file.len() % 2 == 1 {
        file.push(0);
    }
    let exif = directory(&mut file, vec![text(0x9003, raw.taken)]);
    let sensor = vec![
        longs(254, &[0]),
        longs(256, &[width]),
        longs(257, &[height]),
        shorts(258, &[16]),
        shorts(259, &[1]),
        shorts(262, &[32803]),
        longs(273, &[u32::try_from(data_at).unwrap_or(0)]),
        shorts(277, &[1]),
        longs(278, &[height]),
        longs(279, &[u32::try_from(data.len()).unwrap_or(0)]),
        shorts(33421, &[2, 2]),
        Entry(33422, 1, 4, vec![0, 1, 1, 2]),
        longs(50717, &[65535]),
    ];
    let camera = vec![
        text(271, "Mosaic"),
        text(272, "Test Camera"),
        shorts(274, &[raw.orientation]),
        longs(34665, &[u32::try_from(exif).unwrap_or(0)]),
        Entry(50706, 1, 4, vec![1, 4, 0, 0]),
        text(50708, "Mosaic Test Camera"),
        // From XYZ to the colours of an ordinary screen: a sensor that
        // sees as a screen shows.
        fractions(
            50721,
            10,
            &[32406, -15372, -4986, -9689, 18758, 415, 557, -2040, 10570],
        ),
        fractions(50728, 5, &[10_000, 10_000, 10_000]),
        shorts(50778, &[21]),
    ];
    let first = if let Some(preview) = raw.preview {
        let sensor = directory(&mut file, sensor);
        let mut entries = camera;
        entries.extend([
            longs(254, &[1]),
            longs(256, &[preview.width()]),
            longs(257, &[preview.height()]),
            shorts(258, &[8, 8, 8]),
            shorts(259, &[7]),
            shorts(262, &[6]),
            longs(273, &[u32::try_from(jpeg_at).unwrap_or(0)]),
            shorts(277, &[3]),
            longs(278, &[preview.height()]),
            longs(279, &[u32::try_from(jpeg.len()).unwrap_or(0)]),
            longs(330, &[u32::try_from(sensor).unwrap_or(0)]),
        ]);
        directory(&mut file, entries)
    } else {
        let mut entries = camera;
        entries.extend(sensor);
        directory(&mut file, entries)
    };
    file[4..8].copy_from_slice(&u32::try_from(first).unwrap_or(0).to_le_bytes());
    file
}

/// What a camera records beside a picture, as a TIFF: the settings of
/// a Nikon Coolpix S210 whose Properties panel a screenshot of Picasa
/// 3.9 shows, and a place near Barcelona.
#[must_use]
pub fn camera_exif() -> Vec<u8> {
    let mut file = b"II*\x00\x00\x00\x00\x00".to_vec();
    let settings = directory(
        &mut file,
        vec![
            rationals(0x829a, &[(10, 2662)]),
            rationals(0x829d, &[(31, 10)]),
            shorts(0x8822, &[2]),
            shorts(0x8827, &[64]),
            text(0x9003, "2012:07:03 19:47:52"),
            text(0x9004, "2012:07:03 19:47:52"),
            fractions(0x9204, 10, &[3333]),
            rationals(0x9205, &[(33, 10)]),
            shorts(0x9207, &[5]),
            shorts(0x9209, &[16]),
            rationals(0x920a, &[(63, 10)]),
            shorts(0xa001, &[1]),
            shorts(0xa402, &[0]),
            shorts(0xa403, &[0]),
            shorts(0xa405, &[38]),
            text(0xa420, "0cb4bf9198ffbee1ab4c5616d866583e"),
        ],
    );
    let place = directory(
        &mut file,
        vec![
            text(1, "N"),
            rationals(2, &[(41, 1), (24, 1), (1220, 100)]),
            text(3, "E"),
            rationals(4, &[(2, 1), (10, 1), (2640, 100)]),
            Entry(5, 1, 1, vec![0]),
            rationals(6, &[(125, 10)]),
        ],
    );
    let first = directory(
        &mut file,
        vec![
            text(0x010f, "NIKON"),
            text(0x0110, "COOLPIX S210"),
            shorts(0x0112, &[1]),
            rationals(0x011a, &[(300, 1)]),
            rationals(0x011b, &[(300, 1)]),
            shorts(0x0128, &[2]),
            text(0x0131, "COOLPIX S210 V1.0"),
            text(0x0132, "2012:07:03 19:47:52"),
            longs(0x8769, &[u32::try_from(settings).unwrap_or(0)]),
            longs(0x8825, &[u32::try_from(place).unwrap_or(0)]),
        ],
    );
    file[4..8].copy_from_slice(&u32::try_from(first).unwrap_or(0).to_le_bytes());
    file
}

/// A JPEG with that put into it, where a camera puts it.
#[must_use]
pub fn with_exif(jpeg: &[u8], exif: &[u8]) -> Vec<u8> {
    let mut out = jpeg[..2].to_vec();
    out.extend([0xff, 0xe1]);
    out.extend(u16::try_from(exif.len() + 8).unwrap_or(0).to_be_bytes());
    out.extend(b"Exif\0\0");
    out.extend(exif);
    out.extend(&jpeg[2..]);
    out
}

/// A picture as that camera would have written it.
///
/// # Panics
///
/// If the picture cannot be written as a JPEG, which a picture with
/// pixels can.
#[must_use]
pub fn camera_jpeg(picture: &RgbImage) -> Vec<u8> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(picture)
        .expect("a picture that can be written as a JPEG");
    with_exif(&jpeg, &camera_exif())
}

fn boxed(name: [u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(body.len() + 8)
        .unwrap_or(0)
        .to_be_bytes()
        .to_vec();
    out.extend(name);
    out.extend(body);
    out
}

/// A video as a telephone writes it, without its pictures: made at
/// `made` seconds after 1970, 12.5 seconds long, 1920 by 1080, and with
/// `turned` held upright.
#[must_use]
pub fn quicktime(made: i64, turned: bool) -> Vec<u8> {
    let mut header = vec![0u8; 4];
    let since_1904 = u32::try_from(made + 2_082_844_800).unwrap_or(0);
    header.extend(since_1904.to_be_bytes());
    header.extend(since_1904.to_be_bytes());
    header.extend(1000u32.to_be_bytes());
    header.extend(12_500u32.to_be_bytes());
    header.extend([0u8; 80]);

    let mut track = vec![0u8; 40];
    let matrix: [u32; 9] = if turned {
        [0, 0x1_0000, 0, 0xffff_0000, 0, 0, 0, 0, 0x4000_0000]
    } else {
        [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000]
    };
    for value in matrix {
        track.extend(value.to_be_bytes());
    }
    track.extend((1920u32 << 16).to_be_bytes());
    track.extend((1080u32 << 16).to_be_bytes());
    // The sound comes first in some files, and has no size.
    let sound = boxed(*b"trak", &boxed(*b"tkhd", &[0u8; 84]));
    let pictures = boxed(*b"trak", &boxed(*b"tkhd", &track));
    let index = [boxed(*b"mvhd", &header), sound, pictures].concat();

    let mut file = boxed(*b"ftyp", b"isom\0\0\0\0isom");
    file.extend(boxed(*b"mdat", &[7u8; 100]));
    file.extend(boxed(*b"moov", &index));
    file
}
