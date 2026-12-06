//! Picasa's two blurs. They are different on purpose: sharpening uses a
//! small fixed kernel, everything else a recursive filter whose cost does
//! not grow with the radius.

use image::RgbImage;

/// The cubic B-spline Picasa sharpens against, widened to its fixed radius
/// of 1.5 and scaled to 14 bits.
const SPLINE: [i64; 5] = [538, 4029, 7249, 4029, 538];

fn spline_pass(source: &[u8], out: &mut [u8], count: usize, stride: usize) {
    for index in 0..count {
        let (mut total, mut weights) = (0i64, 0i64);
        for (tap, weight) in SPLINE.iter().enumerate() {
            let Some(at) = (index + tap).checked_sub(2).filter(|&at| at < count) else {
                continue;
            };
            total += weight * i64::from(source[at * stride]);
            weights += weight;
        }
        // At the border the weights that fell outside are shared out.
        let value = if weights == 16383 {
            (total + 255) >> 14
        } else {
            (total + weights / 2) / weights
        };
        out[index * stride] = value.clamp(0, 255) as u8;
    }
}

/// A blurred copy, across first and then down, as Picasa does it.
#[must_use]
pub fn spline_blur(img: &RgbImage) -> RgbImage {
    let (width, height) = (img.width() as usize, img.height() as usize);
    let mut across = img.clone();
    for y in 0..height {
        for channel in 0..3 {
            let start = y * width * 3 + channel;
            let end = (y + 1) * width * 3;
            let line: &mut [u8] = &mut across;
            spline_pass(&img.as_raw()[start..end], &mut line[start..end], width, 3);
        }
    }
    let mut down = across.clone();
    for x in 0..width * 3 {
        let column: &mut [u8] = &mut down;
        spline_pass(&across.as_raw()[x..], &mut column[x..], height, width * 3);
    }
    down
}

/// One run of the recursive filter along a line, there and back, which
/// makes the result symmetric.
fn soften_line(line: &mut [u8], count: usize, stride: usize, coefficient: i64) {
    if count == 0 {
        return;
    }
    // Seven extra bits keep the running value from stalling.
    let mut state = i64::from(line[0]) << 7;
    for index in (0..count).chain((0..count).rev()) {
        let value = &mut line[index * stride];
        state += (((i64::from(*value) << 7) - state) * coefficient) >> 16;
        *value = (state >> 7).clamp(0, 255) as u8;
    }
}

/// Picasa's general blur, in place. `radius` is in pixels; nothing happens
/// at zero.
pub fn soften(img: &mut RgbImage, radius: f32) {
    if radius <= 0.0 {
        return;
    }
    let coefficient = ((1.0 - 0.1f64.powf(1.0 / f64::from(radius))) * 32767.0) as i64;
    let (width, height) = (img.width() as usize, img.height() as usize);
    for row in img.chunks_exact_mut(width * 3) {
        for channel in 0..3 {
            soften_line(&mut row[channel..], width, 3, coefficient);
        }
    }
    for x in 0..width * 3 {
        let data: &mut [u8] = img;
        soften_line(&mut data[x..], height, width * 3, coefficient);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn blurs_spread_an_edge_and_keep_flat_areas() {
        let img = RgbImage::from_fn(40, 6, |x, _| Rgb([if x < 20 { 0 } else { 200 }; 3]));
        let sharp = spline_blur(&img);
        assert_eq!(sharp.get_pixel(0, 0)[0], 0);
        assert_eq!(sharp.get_pixel(39, 5)[0], 200);
        assert!((1..100).contains(&sharp.get_pixel(19, 3)[0]));
        assert_eq!(sharp.get_pixel(15, 3)[0], 0);

        let mut soft = img.clone();
        soften(&mut soft, 4.0);
        assert!(soft.get_pixel(15, 3)[0] > 0);
        let (left, right) = (soft.get_pixel(17, 3)[0], soft.get_pixel(22, 3)[0]);
        assert!(left < right && left > 0 && right < 200, "{left} {right}");
        let mut same = img.clone();
        soften(&mut same, 0.0);
        assert_eq!(same, img);
    }
}
