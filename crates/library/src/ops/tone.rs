//! Basic Fixes and Tuning: I'm Feeling Lucky, fill light, highlights,
//! shadows, the neutral colour picker and colour temperature.
//!
//! Picasa does all of this in integers, and so does this, so that a photo
//! looks the same here as it did there. The arithmetic is the one published
//! in the reverse-engineering notes at
//! <https://github.com/jialiang/google-picasa-analysis>, including Picasa's
//! quirks (the off-centre sampling window of I'm Feeling Lucky, for one).
//! Only the half-step of random dither Picasa adds to highlights and
//! shadows is left out: it is different on every run even there.

use image::RgbImage;

use super::clamp;

/// I'm Feeling Lucky: stretches each channel between a black and a white
/// point found from its histogram, pulling the three a little together so a
/// colour cast is reduced but not removed.
pub fn lucky(img: &mut RgbImage) {
    /// How far each channel's end points move towards the others'.
    const PULL: f32 = 0.3;
    let (width, height) = (img.width() as usize, img.height() as usize);
    if width == 0 || height == 0 {
        return;
    }
    let rows = height * 5 / 100..height * 95 / 100;
    let columns = width * 95 / 100 - width * 5 / 100;
    let mut counts = [[0u64; 256]; 3];
    let data = img.as_raw();
    for y in rows {
        let row = &data[y * width * 3..(y * width + columns) * 3];
        for pixel in row.as_chunks::<3>().0 {
            for (channel, &value) in pixel.iter().enumerate() {
                counts[channel][usize::from(value)] += 1;
            }
        }
    }
    let threshold = ((width * height) as u64 / 200).max(1);
    // A window with no pixels (a very small picture) has nothing to measure.
    if counts[0].iter().sum::<u64>() < threshold {
        return;
    }
    let mut blacks = [0i64; 3];
    let mut whites = [0i64; 3];
    for channel in 0..3 {
        let (mut index, mut total) = (0usize, 0);
        while total < threshold {
            total += counts[channel][index];
            index += 1;
        }
        blacks[channel] = index as i64 - 1;
        let (mut index, mut total) = (255i64, 0);
        while total < threshold {
            total += counts[channel][index as usize];
            index -= 1;
        }
        whites[channel] = index + 1;
    }
    let highest = *whites.iter().max().unwrap_or(&255);
    let lowest = *blacks.iter().min().unwrap_or(&0);
    let mut curves = [[0u8; 256]; 3];
    for channel in 0..3 {
        let white = (whites[channel] as f32 + (highest - whites[channel]) as f32 * PULL) as i64;
        let black = (blacks[channel] as f32 + (lowest - blacks[channel]) as f32 * PULL) as i64;
        // Picasa turns a flat picture black here; leaving it alone is kinder.
        if white <= black {
            return;
        }
        let gain = (255 << 16) / (white - black);
        for (value, out) in curves[channel].iter_mut().enumerate() {
            *out = clamp(((value as i64 - black) * gain) >> 16);
        }
    }
    apply_curves(img, &curves);
}

fn apply_curves(img: &mut RgbImage, curves: &[[u8; 256]; 3]) {
    for pixel in img.as_chunks_mut::<3>().0 {
        for (channel, value) in pixel.iter_mut().enumerate() {
            *value = curves[channel][usize::from(*value)];
        }
    }
}

/// A lift of the shadows that fades out as a pixel gets brighter, so the
/// highlights stay where they are.
pub fn fill_light(img: &mut RgbImage, amount: f32) {
    if amount == 0.0 {
        return;
    }
    let amount = f64::from(amount.clamp(0.0, 1.0));
    let gain = 1.0 / ((1.0 - amount) * 0.7 + 0.3);
    let exponent = 1.0 / (gain * 0.7 + 0.3);
    let mut curve = [0i64; 256];
    for (level, out) in curve.iter_mut().enumerate() {
        let lifted = (level as f64 * gain / 255.0).powf(exponent).min(256.0);
        *out = (lifted * 255.0).round_ties_even() as i64;
    }
    for pixel in img.as_chunks_mut::<3>().0 {
        let [red, green, blue] = pixel.map(i64::from);
        let luminance = (blue + 2 * green + red) >> 2;
        let weight = 0xff00 - luminance * 256;
        for value in pixel {
            let c = i64::from(*value);
            *value = clamp(c + (((curve[c as usize] - c) * weight) >> 16));
        }
    }
}

/// Highlights lowers the white point and Shadows raises the black point of
/// one straight-line stretch.
pub fn levels(img: &mut RgbImage, highlights: f32, shadows: f32) {
    if highlights == 0.0 && shadows == 0.0 {
        return;
    }
    let white = f64::from((1.0 - highlights).max(0.001));
    let black = f64::from(shadows);
    let scale = if (white - black).abs() < f64::EPSILON {
        1.0
    } else {
        1.0 / (white - black)
    };
    let mut curve = [0u8; 256];
    for (level, out) in curve.iter_mut().enumerate() {
        let full = 65280.0;
        let stretched = ((level as f64 / 255.0 * full - black * full) * scale).round_ties_even();
        *out = clamp(stretched.clamp(0.0, full) as i64 >> 8);
    }
    apply_curves(img, &[curve; 3]);
}

/// The space the white balance scales the channels in. Picasa's own; it is
/// none of the published adaptation matrices.
const BALANCE: [[f64; 3]; 3] = [
    [1.9044, 0.4508, -0.3826],
    [-0.0532, 1.8018, 0.1995],
    [0.0491, -0.3057, 1.8576],
];

fn multiply(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for (row, out_row) in out.iter_mut().enumerate() {
        for (column, cell) in out_row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[row][k] * b[k][column]).sum();
        }
    }
    out
}

fn transform(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|row| (0..3).map(|k| m[row][k] * v[k]).sum())
}

fn inverse(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let cofactor = |r: usize, c: usize| {
        let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
        let (c1, c2) = ((c + 1) % 3, (c + 2) % 3);
        m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
    };
    let determinant: f64 = (0..3).map(|c| m[0][c] * cofactor(0, c)).sum();
    let mut out = [[0.0; 3]; 3];
    for (row, out_row) in out.iter_mut().enumerate() {
        for (column, cell) in out_row.iter_mut().enumerate() {
            *cell = cofactor(column, row) / determinant;
        }
    }
    out
}

/// Makes `picked` a neutral grey of the same brightness, and shifts every
/// other colour along with it.
pub fn white_balance(img: &mut RgbImage, picked: [u8; 3]) {
    let [red, green, blue] = picked.map(|c| i64::from(c.max(1)));
    let grey = ((green * 151 + red * 77 + blue * 28) >> 8) as f64;
    let analysis = inverse(&BALANCE);
    let neutral = transform(&analysis, [grey; 3]);
    let seen = transform(&analysis, [red as f64, green as f64, blue as f64]);
    let mut gains = [[0.0; 3]; 3];
    for channel in 0..3 {
        gains[channel][channel] = neutral[channel] / seen[channel];
    }
    let matrix = multiply(&multiply(&BALANCE, &gains), &analysis);
    let fixed = matrix.map(|row| row.map(|cell| (cell * 65536.0).round_ties_even() as i64));
    for pixel in img.as_chunks_mut::<3>().0 {
        let [r, g, b] = pixel.map(i64::from);
        for (channel, value) in pixel.iter_mut().enumerate() {
            let row = fixed[channel];
            *value = clamp((row[0] * r + row[1] * g + row[2] * b) >> 16);
        }
    }
}

/// The colour of a glowing black body from 2800 K to 10200 K in steps of
/// 100 K (Mitchell Charity's table, 10° observer), which is what Picasa's
/// Color Temperature slider picks from.
#[expect(clippy::unreadable_literal, reason = "colours read best as RRGGBB")]
const BLACKBODY: [u32; 75] = [
    0xffad5e, 0xffb165, 0xffb46b, 0xffb872, 0xffbb78, 0xffbe7e, 0xffc184, 0xffc489, 0xffc78f,
    0xffc994, 0xffcc99, 0xffce9f, 0xffd1a3, 0xffd3a8, 0xffd5ad, 0xffd7b1, 0xffd9b6, 0xffdbba,
    0xffddbe, 0xffdfc2, 0xffe1c6, 0xffe3ca, 0xffe4ce, 0xffe6d2, 0xffe8d5, 0xffe9d9, 0xffebdc,
    0xffece0, 0xffeee3, 0xffefe6, 0xfff0e9, 0xfff2ec, 0xfff3ef, 0xfff4f2, 0xfff5f5, 0xfff6f8,
    0xfff8fb, 0xfff9fd, 0xfef9ff, 0xfcf7ff, 0xf9f6ff, 0xf7f5ff, 0xf5f3ff, 0xf3f2ff, 0xf0f1ff,
    0xeff0ff, 0xedefff, 0xebeeff, 0xe9edff, 0xe7ecff, 0xe6ebff, 0xe4eaff, 0xe3e9ff, 0xe1e8ff,
    0xe0e7ff, 0xdee6ff, 0xdde6ff, 0xdce5ff, 0xdae4ff, 0xd9e3ff, 0xd8e3ff, 0xd7e2ff, 0xd6e1ff,
    0xd4e1ff, 0xd3e0ff, 0xd2dfff, 0xd1dfff, 0xd0deff, 0xcfddff, 0xcfddff, 0xcedcff, 0xcddcff,
    0xccdbff, 0xcbdbff, 0xcadaff,
];

/// The slider's middle is 6500 K, entry 37 of the table above.
fn blackbody(amount: f32) -> [u8; 3] {
    let index = (f64::from(amount) * 37.0).round_ties_even() as i64 + 37;
    let packed = BLACKBODY[index.clamp(0, BLACKBODY.len() as i64 - 1) as usize];
    let [_, red, green, blue] = packed.to_be_bytes();
    [red, green, blue]
}

/// The neutral colour picker fed with the colour of a light of that
/// temperature. Picasa skips it at exactly 0, so the first step away from
/// the middle is a small jump there too.
pub fn temperature(img: &mut RgbImage, amount: f32) {
    if amount != 0.0 {
        white_balance(img, blackbody(amount.clamp(-1.0, 1.0)));
    }
}

/// The colour temperature of the tuning Picasa 2 wrote (`finetune`): red up
/// and blue down, most in the midtones. Only its shape is known, not its
/// strength, so this is close rather than exact.
pub fn temperature_v1(img: &mut RgbImage, amount: f32) {
    if amount == 0.0 {
        return;
    }
    let amount = f64::from(amount.clamp(-0.5, 0.5));
    let mut shift = [0i64; 256];
    for (level, out) in shift.iter_mut().enumerate() {
        let level = level as f64;
        *out = (amount * level * (256.0 - level) / 256.0).round() as i64;
    }
    for pixel in img.as_chunks_mut::<3>().0 {
        let [r, g, b] = pixel.map(usize::from);
        pixel[0] = clamp(r as i64 + shift[r]);
        pixel[1] = clamp(g as i64 + shift[g].abs() / 4);
        pixel[2] = clamp(b as i64 - shift[b]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn ramp() -> RgbImage {
        RgbImage::from_fn(256, 1, |x, _| Rgb([x as u8; 3]))
    }

    fn at(img: &RgbImage, x: u32) -> u8 {
        img.get_pixel(x, 0)[0]
    }

    #[test]
    fn fill_light_lifts_shadows_and_keeps_the_ends() {
        let mut img = ramp();
        fill_light(&mut img, 1.0);
        // The figures Picasa gives for a grey ramp at full strength.
        assert_eq!((at(&img, 0), at(&img, 51), at(&img, 255)), (0, 184, 255));
    }

    #[test]
    fn highlights_and_shadows_move_the_end_points() {
        let mut img = ramp();
        levels(&mut img, 0.48, 0.0);
        assert_eq!((at(&img, 0), at(&img, 133), at(&img, 66)), (0, 255, 126));
        let mut img = ramp();
        levels(&mut img, 0.0, 0.48);
        assert_eq!((at(&img, 122), at(&img, 255)), (0, 255));
    }

    #[test]
    fn white_balance_makes_the_pick_neutral() {
        let mut img = RgbImage::from_pixel(1, 1, Rgb([180, 120, 90]));
        white_balance(&mut img, [180, 120, 90]);
        // Picasa's own answer for this colour, truncation included.
        assert_eq!(img.get_pixel(0, 0).0, [133, 134, 133]);

        let mut grey = RgbImage::from_pixel(1, 1, Rgb([128, 128, 128]));
        temperature(&mut grey, 1.0);
        let [r, _, b] = grey.get_pixel(0, 0).0;
        assert!(r > 128 && b < 128, "warmer: {r} {b}");
        temperature(&mut grey, 0.0);
        assert_eq!(grey.get_pixel(0, 0).0[0], r);
    }

    #[test]
    fn lucky_stretches_a_dull_picture() {
        // Noise between 60 and 180: flat synthetic input is a special case.
        let mut img = RgbImage::from_fn(200, 100, |x, y| {
            let v = 60 + ((x * 7 + y * 13) % 121) as u8;
            Rgb([v, v, v])
        });
        lucky(&mut img);
        let (low, high) = img
            .pixels()
            .fold((255, 0), |(l, h), p| (l.min(p[0]), h.max(p[0])));
        assert!(low < 4 && high > 251, "{low} {high}");

        let mut flat = RgbImage::from_pixel(50, 50, Rgb([90, 90, 90]));
        lucky(&mut flat);
        assert_eq!(flat.get_pixel(10, 10).0, [90, 90, 90]);
    }
}
