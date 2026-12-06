//! Picasa's first Effects tab: the twelve effects it computes itself.
//!
//! The arithmetic follows what was read out of Picasa 3.9 and published in
//! <https://github.com/jialiang/google-picasa-analysis> and the notes of the
//! `PicasaPy` project, down to the integer rounding. Where those notes leave a
//! gap the function says so.

use image::RgbImage;

use super::blur::{soften, spline_blur};
use super::{clamp, tone};

/// Rec. 601 brightness, the weighting most of Picasa's effects use.
fn luma([r, g, b]: [i64; 3]) -> i64 {
    (77 * r + 151 * g + 28 * b) >> 8
}

/// Moves every channel `weight`/256 of the way to the pixel's grey.
fn desaturate(img: &mut RgbImage, weight: i64) {
    for pixel in img.as_chunks_mut::<3>().0 {
        let grey = luma(pixel.map(i64::from));
        for value in pixel {
            let c = i64::from(*value);
            *value = clamp(c + (((grey - c) * weight) >> 8));
        }
    }
}

pub fn black_and_white(img: &mut RgbImage) {
    desaturate(img, 256);
}

/// Grey, with the blacks lifted, coloured by overlaying a fixed brown.
pub fn sepia(img: &mut RgbImage) {
    const BROWN: [i64; 3] = [155, 125, 99];
    let mut table = [[0u8; 3]; 256];
    for (grey, out) in table.iter_mut().enumerate() {
        let base = 255 - (((255 - grey as i64) * 218) >> 8);
        *out = BROWN.map(|tint| {
            clamp(if base < 128 {
                (2 * base * tint) >> 8
            } else {
                255 - ((2 * (255 - base) * (255 - tint)) >> 8)
            })
        });
    }
    for pixel in img.as_chunks_mut::<3>().0 {
        *pixel = table[luma(pixel.map(i64::from)) as usize];
    }
}

/// Picasa's Warmify is a fixed table of three curves. These are that table
/// at every 32nd level; the levels between are interpolated, which lands
/// within a level of the original.
const WARM: [[f32; 9]; 3] = [
    [0., 41., 79., 112., 139., 163., 187., 214., 242.],
    [0., 29., 60., 88., 113., 138., 168., 200., 232.],
    [0., 21., 44., 69., 97., 128., 162., 198., 234.],
];

pub fn warmify(img: &mut RgbImage) {
    let mut curves = [[0u8; 256]; 3];
    for (channel, curve) in curves.iter_mut().enumerate() {
        let points = &WARM[channel];
        let point = |i: isize| points[i.clamp(0, 8) as usize];
        for (level, out) in curve.iter_mut().enumerate() {
            // The last span is 31 levels wide, not 32.
            let (span, t) = if level >= 224 {
                (7, (level - 224) as f32 / 31.0)
            } else {
                (level / 32, (level % 32) as f32 / 32.0)
            };
            let i = span as isize;
            let (p0, p1, p2, p3) = (point(i - 1), point(i), point(i + 1), point(i + 2));
            // Catmull-Rom through the neighbouring points.
            let value = 0.5
                * (2.0 * p1
                    + (p2 - p0) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t
                    + (3.0 * p1 - p0 - 3.0 * p2 + p3) * t * t * t);
            *out = clamp(value.round() as i64);
        }
    }
    for pixel in img.as_chunks_mut::<3>().0 {
        for (channel, value) in pixel.iter_mut().enumerate() {
            *value = curves[channel][usize::from(*value)];
        }
    }
}

/// A small generator of our own: Picasa seeds its noise from the C library's
/// `rand`, so its grain is different on every run and cannot be matched
/// grain for grain anyway.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> [i64; 3] {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let [a, b, c, ..] = self.0.to_le_bytes();
        [a, b, c].map(i64::from)
    }
}

/// Noise that is clumped by smoothing, mostly grey, and strongest in the
/// midtones, as on film. `seed` only has to differ between pictures.
pub fn film_grain(img: &mut RgbImage, seed: u64) {
    let (width, height) = (img.width() as usize, img.height() as usize);
    if width == 0 || height == 0 {
        return;
    }
    let mut noise = Noise(seed | 1);
    // Picasa's fixed strength of one half pulls the noise half-way to grey.
    // Kept as bytes: this is as large as the picture.
    let mut field: Vec<[u8; 3]> = (0..width * height)
        .map(|_| noise.next().map(|n| clamp(n + (((127 - n) * 128) >> 8))))
        .collect();
    let blend = |cell: &mut [u8; 3], with: [u8; 3]| {
        for (value, other) in cell.iter_mut().zip(with) {
            *value = ((3 * u16::from(*value) + u16::from(other)) >> 2) as u8;
        }
    };
    for _ in 0..3 {
        // Each pass reads the neighbour as it was before the pass.
        for row in field.chunks_exact_mut(width).take(height - 1) {
            let mut left = row[0];
            for cell in row.iter_mut().skip(1) {
                let before = *cell;
                blend(cell, left);
                left = before;
            }
        }
        for x in 0..width - 1 {
            let mut above = field[x];
            for y in 1..height {
                let cell = &mut field[y * width + x];
                let before = *cell;
                blend(cell, above);
                above = before;
            }
        }
    }
    for (pixel, grain) in img.as_chunks_mut::<3>().0.iter_mut().zip(&field) {
        let fresh = noise.next();
        let mut mixed = [0i64; 3];
        for channel in 0..3 {
            let grain = i64::from(grain[channel]);
            mixed[channel] = fresh[channel] + (((grain - fresh[channel]) * 210) >> 8);
        }
        let grey = luma(mixed);
        for (channel, value) in pixel.iter_mut().enumerate() {
            let n = (mixed[channel] + (((grey - mixed[channel]) * 200) >> 8)).clamp(0, 255);
            let c = i64::from(*value);
            *value = clamp(c + (((160 - (128 - c).abs()) * (n - 128)) >> 8));
        }
    }
}

/// Not only a tint: Picasa runs I'm Feeling Lucky first, then fades the
/// colours by `256 - preservation` and multiplies by the picked colour.
pub fn tint(img: &mut RgbImage, preservation: f32, colour: [u8; 3]) {
    tone::lucky(img);
    let preservation = preservation.clamp(-1.0, 256.0) as i64;
    if preservation != 256 {
        desaturate(img, 256 - preservation);
    }
    let [r, g, b] = colour.map(i64::from);
    let strongest = r.max(g).max(b);
    if strongest == 0 {
        img.fill(0);
        return;
    }
    // A saturated colour also gets the midtones lifted, to keep it bright.
    let spread = ((strongest * 255) as f32 / ((r + g + b) * 85) as f32 - 1.0) * 0.5 + 1.0;
    let mut gamma = [0i64; 256];
    for (level, out) in gamma.iter_mut().enumerate() {
        *out = ((level as f32 / 255.0).powf(1.0 / spread) * 255.0).round() as i64;
    }
    let scale = 65536 / strongest;
    for pixel in img.as_chunks_mut::<3>().0 {
        for (value, tint) in pixel.iter_mut().zip([r, g, b]) {
            *value = clamp((gamma[usize::from(*value)] * tint * scale) >> 16);
        }
    }
}

/// Two different effects meeting at zero, as in Picasa: below it a plain
/// fade to grey, above it a power curve on each channel's ratio to the
/// brightness, steeper for blue than for red.
pub fn saturation(img: &mut RgbImage, amount: f32) {
    if amount < 0.0 {
        let keep = ((256.0 * (amount + 1.0)) as i64).max(0);
        for pixel in img.as_chunks_mut::<3>().0 {
            let [r, g, b] = pixel.map(i64::from);
            let grey = (2 * r + 5 * g + b + 4) >> 3;
            for value in pixel {
                *value = clamp(grey + (((i64::from(*value) - grey) * keep) >> 8));
            }
        }
        return;
    }
    let strength = amount * 3.0;
    let mut curves = vec![[0i64; 3]; 2048];
    for (index, out) in curves.iter_mut().enumerate() {
        let ratio = index as f32 / 256.0;
        *out = [0.3, 0.7, 0.9].map(|c| (ratio.powf(1.0 + c * strength) * 256.0).round() as i64);
    }
    for pixel in img.as_chunks_mut::<3>().0 {
        let [r, g, b] = pixel.map(i64::from);
        let grey = (5 * g + b + 2 * r) >> 3;
        if grey == 0 {
            continue;
        }
        let scale = 65535 / grey;
        let mut out = [0i64; 3];
        for (channel, value) in [r, g, b].into_iter().enumerate() {
            let index = ((scale * value) >> 8).min(2047) as usize;
            out[channel] = (curves[index][channel] * grey) >> 8;
        }
        // Too bright is scaled back as a whole, which keeps the hue.
        let brightest = out[0].max(out[1]).max(out[2]);
        if brightest > 255 {
            let back = 65280 / brightest;
            out = out.map(|value| (back * value) >> 8);
        }
        *pixel = out.map(clamp);
    }
}

/// Unsharp mask with Picasa's fixed radius of 1.5.
pub fn sharpen(img: &mut RgbImage, amount: f32) {
    let strength = (512.0 * amount) as i64;
    if strength == 0 {
        return;
    }
    let blurred = spline_blur(img);
    for (value, blurred) in img.iter_mut().zip(blurred.iter()) {
        let c = i64::from(*value);
        *value = clamp(c + (((c - i64::from(*blurred)) * strength) >> 8));
    }
}

/// A blurred copy of the highlights, screened back over the picture.
/// `radius` is in pixels of the picture this is drawn on.
pub fn glow(img: &mut RgbImage, intensity: f32, radius: f32) {
    let weight = ((256.0 * intensity.clamp(-1.0, 1.0)) as i64).abs().min(256);
    let mut bright = img.clone();
    let mut square = [0u8; 256];
    for (level, out) in square.iter_mut().enumerate() {
        let unit = level as f32 / 255.0;
        *out = clamp((255.0 * unit * unit).round_ties_even() as i64);
    }
    for value in bright.iter_mut() {
        *value = square[usize::from(*value)];
    }
    soften(&mut bright, radius.clamp(0.0, 250.0));
    for (value, blurred) in img.iter_mut().zip(bright.iter()) {
        let (original, blurred) = (i64::from(*value), i64::from(*blurred));
        let screened = 255 - (((255 - blurred) * (255 - original)) >> 8);
        *value = clamp(screened + (((original - screened) * (256 - weight)) >> 8));
    }
}

/// How strongly a round effect holds at each distance from its centre:
/// 255 in the middle, falling smoothly to 0 at the rim, looked up by
/// squared distance so that no pixel needs a square root.
struct Disc {
    centre: (i64, i64),
    shift: u32,
    table: [i64; 1024],
}

impl Disc {
    fn new(img: &RgbImage, x: f32, y: f32, size: f32, sharpness: f32) -> Self {
        let (width, height) = (img.width() as f32, img.height() as f32);
        let radius = width.min(height) / 2.0 * (size + 1.0);
        let mut squared = radius * radius;
        let mut shift = 0;
        while squared > 1024.0 {
            squared *= 0.5;
            shift += 1;
        }
        let steepness = 1.0 / (1.0 - 0.99 * sharpness.clamp(0.0, 1.0));
        let mut table = [0i64; 1024];
        if squared > 0.0 {
            for (index, out) in table.iter_mut().enumerate() {
                let distance = (index as f32 / squared).sqrt();
                let v = 1.0 - (0.5 + steepness * (distance - 0.5)).clamp(0.0, 1.0);
                *out = ((3.0 - 2.0 * v) * v * v * 255.0) as i64;
            }
        }
        Disc {
            centre: ((width * x).round() as i64, (height * y).round() as i64),
            shift,
            table,
        }
    }

    /// `None` outside the disc.
    fn weight(&self, x: usize, y: usize) -> Option<i64> {
        let (dx, dy) = (x as i64 - self.centre.0, y as i64 - self.centre.1);
        let index = (dx * dx + dy * dy) >> self.shift;
        self.table.get(index as usize).copied()
    }
}

/// Soft Focus: sharp around the chosen point, blurred away from it. The
/// blur is tied to the picture's width, so it looks the same at any size.
pub fn soft_focus(img: &mut RgbImage, x: f32, y: f32, size: f32, amount: f32) {
    let width = img.width() as usize;
    let mut blurred = img.clone();
    soften(&mut blurred, width as f32 * 0.01 * (amount + 1.0) + 0.001);
    let disc = Disc::new(img, x, y, size, 0.0);
    for (index, (pixel, blurred)) in img
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(blurred.as_chunks::<3>().0)
        .enumerate()
    {
        let Some(weight) = disc.weight(index % width, index / width) else {
            *pixel = *blurred;
            continue;
        };
        for (value, blurred) in pixel.iter_mut().zip(blurred) {
            let (sharp, soft) = (i64::from(*value), i64::from(*blurred));
            *value = clamp(soft + (((sharp - soft) * weight) >> 8));
        }
    }
}

/// Focal B&W: colour around the chosen point, grey away from it.
pub fn focal_black_and_white(img: &mut RgbImage, x: f32, y: f32, size: f32, sharpness: f32) {
    let width = img.width() as usize;
    let disc = Disc::new(img, x, y, size, sharpness.max(0.0).sqrt());
    for (index, pixel) in img.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let grey = luma(pixel.map(i64::from));
        match disc.weight(index % width, index / width) {
            Some(weight) => {
                for value in pixel {
                    let c = i64::from(*value);
                    *value = clamp(c + (((grey - c) * (256 - weight)) >> 8));
                }
            }
            None => *pixel = [clamp(grey); 3],
        }
    }
}

/// Filtered B&W: black and white as if shot through a coloured filter, with
/// a contrast lift that is stronger the more the filter darkened the scene.
pub fn filtered_black_and_white(img: &mut RgbImage, colour: [u8; 3]) {
    let colour = if colour == [0; 3] { [255; 3] } else { colour };
    let total: f32 = colour.iter().map(|&c| f32::from(c) / 255.0).sum();
    let weights = colour.map(|c| (256.0 * (f32::from(c) / 255.0 / total)) as i64);
    let mut histogram = [0i64; 256];
    let (mut natural, mut filtered) = (0i64, 0i64);
    let greys: Vec<i64> = img
        .as_chunks::<3>()
        .0
        .iter()
        .map(|pixel| {
            let [r, g, b] = pixel.map(i64::from);
            let grey = (weights[0] * r + weights[1] * g + weights[2] * b).clamp(0, 0xffff);
            natural += (2 * r + 5 * g + b + 4) >> 3;
            filtered += grey >> 8;
            histogram[(grey >> 8) as usize] += 1;
            grey
        })
        .collect();
    let midtones: i64 = histogram
        .iter()
        .enumerate()
        .map(|(level, count)| count * (((256 - level as i64) * level as i64) >> 6))
        .sum();
    let lift = if midtones == 0 {
        0
    } else {
        (256.0 * ((natural - filtered) as f32 / midtones as f32).clamp(-1.0, 1.0)) as i64
    };
    for (pixel, grey) in img.as_chunks_mut::<3>().0.iter_mut().zip(greys) {
        let lifted = grey + (((((0xffff - grey) * grey) >> 14) * lift) >> 8);
        *pixel = [clamp(lifted.clamp(0, 0xffff) >> 8); 3];
    }
}

/// Graduated Tint: the colour (and some darkening) over the top of the
/// view, fading out towards the bottom, like a graduated filter on a lens.
///
/// Picasa's exact blend here is not published, only the S-shaped fade and
/// the slider ranges, so this is a likeness: `y` is where the fade sits,
/// `x` tilts it by up to 15 degrees, `feather` is how wide it is and
/// `shade` how much the tinted part is darkened.
pub fn graduated_tint(
    img: &mut RgbImage,
    (x, y): (f32, f32),
    feather: f32,
    shade: f32,
    colour: [u8; 3],
    quarter_turns: u8,
) {
    let (width, height) = (img.width() as f32, img.height() as f32);
    // "Up" is the top of the picture as shown, which a pending rotation
    // moves to one of the stored picture's sides.
    let (extent, down): (f32, (f32, f32)) = match quarter_turns % 4 {
        0 => (height, (0.0, 1.0)),
        1 => (width, (1.0, 0.0)),
        2 => (height, (0.0, -1.0)),
        _ => (width, (-1.0, 0.0)),
    };
    let angle = ((x - 0.5) * 30.0).to_radians();
    let direction = (
        down.0 * angle.cos() - down.1 * angle.sin(),
        down.0 * angle.sin() + down.1 * angle.cos(),
    );
    let centre = (
        width / 2.0 + down.0 * (y - 0.5) * extent,
        height / 2.0 + down.1 * (y - 0.5) * extent,
    );
    let reach = feather.clamp(0.001, 1.0) * extent;
    let tinted = colour.map(|c| f32::from(c) / 255.0 * (1.0 - shade.clamp(0.0, 1.0)));
    let row_length = img.width() as usize;
    for (index, pixel) in img.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let (px, py) = ((index % row_length) as f32, (index / row_length) as f32);
        let along = ((px - centre.0) * direction.0 + (py - centre.1) * direction.1) / reach;
        let strength = fade(along).clamp(0.0, 1.0);
        if strength <= 0.0 {
            continue;
        }
        for (value, tint) in pixel.iter_mut().zip(tinted) {
            let factor = 1.0 + (tint - 1.0) * strength;
            *value = clamp((f32::from(*value) * factor).round() as i64);
        }
    }
}

/// Picasa's fade for the graduated tint: 1 well before the line, 0 well
/// after it, in three cubic pieces.
fn fade(t: f32) -> f32 {
    if t > 1.5 {
        0.0
    } else if t < -1.5 {
        1.0
    } else if t > 0.5 {
        0.5625 - (t * 1.125 + (t * t * t / 6.0 - 0.75 * t * t))
    } else if t > -0.5 {
        0.5 - (t * 0.75 - t * t * t / 3.0)
    } else {
        (-t * t * t / 6.0 - 0.75 * t * t) - t * 1.125 + 0.4375
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn one(colour: [u8; 3]) -> RgbImage {
        RgbImage::from_pixel(1, 1, Rgb(colour))
    }

    fn picture() -> RgbImage {
        RgbImage::from_fn(64, 48, |x, y| {
            Rgb([(x * 4) as u8, (y * 5) as u8, ((x + y) * 2) as u8])
        })
    }

    #[test]
    fn point_effects_match_picasa() {
        let mut img = one([200, 100, 50]);
        black_and_white(&mut img);
        assert_eq!(img.get_pixel(0, 0).0, [124; 3]);

        // Picasa's sepia of mid grey.
        let mut img = one([128; 3]);
        sepia(&mut img);
        assert_eq!(img.get_pixel(0, 0).0, [171, 146, 124]);

        let mut img = one([128; 3]);
        warmify(&mut img);
        assert_eq!(img.get_pixel(0, 0).0, [139, 113, 97]);
        let mut img = one([255; 3]);
        warmify(&mut img);
        assert_eq!(img.get_pixel(0, 0).0, [242, 232, 234]);

        // The worked example in the notes on the negative half.
        let mut img = one([200, 100, 50]);
        saturation(&mut img, -0.5);
        assert_eq!(img.get_pixel(0, 0).0, [159, 109, 84]);
        let mut img = one([200, 100, 50]);
        saturation(&mut img, 0.5);
        let [r, g, b] = img.get_pixel(0, 0).0;
        assert!(r > 200 && b < 50 && g < 100, "{r} {g} {b}");
    }

    #[test]
    fn sharpen_follows_the_published_example() {
        // A step edge gets an overshoot on both sides and flat areas stay.
        let mut img = RgbImage::from_fn(20, 5, |x, _| Rgb([if x < 10 { 90 } else { 100 }; 3]));
        sharpen(&mut img, 0.6);
        assert_eq!(img.get_pixel(2, 2).0, [90; 3]);
        assert_eq!(img.get_pixel(17, 2).0, [100; 3]);
        assert!(img.get_pixel(9, 2)[0] < 90 && img.get_pixel(10, 2)[0] > 100);
    }

    #[test]
    fn round_effects_keep_the_centre() {
        let source = picture();
        let mut img = source.clone();
        focal_black_and_white(&mut img, 0.5, 0.5, 0.0, 0.5);
        let centre = img.get_pixel(32, 24).0;
        let original = source.get_pixel(32, 24).0;
        assert!(centre.iter().zip(original).all(|(a, b)| a.abs_diff(b) <= 1));
        let corner = img.get_pixel(0, 0).0;
        assert!(corner[0] == corner[1] && corner[1] == corner[2]);

        let mut img = source.clone();
        soft_focus(&mut img, 0.5, 0.5, 0.0, 0.0);
        assert!(
            img.get_pixel(32, 24)
                .0
                .iter()
                .zip(original)
                .all(|(a, b)| a.abs_diff(b) <= 2)
        );
        assert_ne!(img.get_pixel(1, 40).0, source.get_pixel(1, 40).0);
    }

    #[test]
    fn the_rest_do_what_their_names_say() {
        let mut img = RgbImage::from_pixel(40, 40, Rgb([128; 3]));
        film_grain(&mut img, 7);
        let values: Vec<u8> = img.pixels().map(|p| p[0]).collect();
        let spread = values.iter().max().unwrap() - values.iter().min().unwrap();
        assert!((4..80).contains(&spread), "{spread}");

        let mut img = picture();
        filtered_black_and_white(&mut img, [255, 0, 0]);
        let pixel = img.get_pixel(60, 2).0;
        assert!(
            pixel[0] == pixel[1] && pixel[0] > 150,
            "red is bright: {pixel:?}"
        );

        let mut img = RgbImage::from_pixel(10, 100, Rgb([200; 3]));
        graduated_tint(&mut img, (0.5, 0.5), 0.25, 0.25, [255, 255, 255], 0);
        assert_eq!(img.get_pixel(5, 0).0, [150; 3]);
        assert_eq!(img.get_pixel(5, 99).0, [200; 3]);
        let mut img = RgbImage::from_pixel(100, 10, Rgb([200; 3]));
        graduated_tint(&mut img, (0.5, 0.5), 0.25, 0.25, [255, 128, 0], 1);
        assert_eq!(img.get_pixel(0, 5).0, [150, 75, 0]);
        assert_eq!(img.get_pixel(99, 5).0, [200; 3]);

        let mut img = picture();
        glow(&mut img, 0.65, 3.0);
        assert!(img.get_pixel(60, 40)[0] >= picture().get_pixel(60, 40)[0]);

        let mut img = one([100, 100, 100]);
        tint(&mut img, 0.0, [255, 0, 0]);
        let [r, g, b] = img.get_pixel(0, 0).0;
        assert!(r > 0 && g == 0 && b == 0);
    }
}
