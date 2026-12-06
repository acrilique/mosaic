use image::RgbImage;

/// Picasa's Straighten: turns the picture about its centre and enlarges it
/// just enough that no empty corner shows, so the size stays the same.
/// `amount` is the stored value, -1 to 1, a fifth of a radian at the ends;
/// positive turns the contents anticlockwise.
/// The turn [`straighten`] makes: the sine and cosine of its angle, and how
/// much smaller than the picture the part of it that is kept is.
#[must_use]
pub fn straighten_turn(width: u32, height: u32, amount: f32) -> (f64, f64, f64) {
    let angle = f64::from(amount) * 0.2;
    let (sin, cos) = angle.sin_cos();
    let (half_width, half_height) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
    // How far the turned frame's corners reach decides how much to enlarge.
    let mut scale = 1.0f64;
    for corner in [(half_width, half_height), (half_width, -half_height)] {
        let x = corner.0 * cos - corner.1 * sin;
        let y = corner.0 * sin + corner.1 * cos;
        scale = scale.min(half_width / x.abs()).min(half_height / y.abs());
    }
    (sin, cos, scale)
}

#[must_use]
pub fn straighten(img: &RgbImage, amount: f32) -> RgbImage {
    let (width, height) = (img.width(), img.height());
    if amount == 0.0 || width == 0 || height == 0 {
        return img.clone();
    }
    let (sin, cos, scale) = straighten_turn(width, height, amount);
    let (half_width, half_height) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
    let data = img.as_raw();
    let stride = width as usize * 3;
    let sample = |x: i64, y: i64, channel: usize| {
        let x = x.clamp(0, i64::from(width) - 1) as usize;
        let y = y.clamp(0, i64::from(height) - 1) as usize;
        f64::from(data[y * stride + x * 3 + channel])
    };
    RgbImage::from_fn(width, height, |x, y| {
        // From the middle of the pixel being drawn to a place in the source.
        let dx = (f64::from(x) + 0.5 - half_width) * scale;
        let dy = (f64::from(y) + 0.5 - half_height) * scale;
        let source_x = dx * cos - dy * sin + half_width - 0.5;
        let source_y = dx * sin + dy * cos + half_height - 0.5;
        let (x0, y0) = (source_x.floor(), source_y.floor());
        let (fx, fy) = (source_x - x0, source_y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        image::Rgb([0, 1, 2].map(|channel| {
            let top = sample(x0, y0, channel) * (1.0 - fx) + sample(x0 + 1, y0, channel) * fx;
            let bottom =
                sample(x0, y0 + 1, channel) * (1.0 - fx) + sample(x0 + 1, y0 + 1, channel) * fx;
            (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn straighten_turns_about_the_centre_and_fills_the_frame() {
        // Left half dark, right half light: after an anticlockwise turn the
        // dividing line leans, so the top is darker on the right of centre.
        let img = RgbImage::from_fn(96, 64, |x, _| Rgb([if x < 48 { 20 } else { 220 }; 3]));
        let turned = straighten(&img, 1.0);
        assert_eq!(turned.dimensions(), (96, 64));
        assert_eq!(turned.get_pixel(2, 32)[0], 20);
        assert_eq!(turned.get_pixel(93, 32)[0], 220);
        let (top, bottom) = (turned.get_pixel(50, 4)[0], turned.get_pixel(50, 60)[0]);
        assert!(top != bottom, "the edge leans: {top} {bottom}");
        assert_eq!(straighten(&img, 0.0), img);
    }
}
