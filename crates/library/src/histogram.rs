//! Picasa's histogram: how many of a picture's pixels have each level
//! of red, of green and of blue, drawn as three shapes over each other.

use image::{DynamicImage, Rgba, RgbaImage};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Histogram {
    pub red: [u32; 256],
    pub green: [u32; 256],
    pub blue: [u32; 256],
}

/// What the three shapes are drawn in, and where all three overlap.
const RED: [u8; 3] = [226, 72, 64];
const GREEN: [u8; 3] = [64, 170, 80];
const BLUE: [u8; 3] = [72, 104, 226];
const ALL: [u8; 3] = [104, 104, 104];

impl Histogram {
    #[must_use]
    pub fn of(picture: &DynamicImage) -> Self {
        let mut counts = Histogram {
            red: [0; 256],
            green: [0; 256],
            blue: [0; 256],
        };
        let mut count = |[red, green, blue]: [u8; 3]| {
            counts.red[usize::from(red)] += 1;
            counts.green[usize::from(green)] += 1;
            counts.blue[usize::from(blue)] += 1;
        };
        // Without a copy for the two forms pictures are drawn from.
        match picture {
            DynamicImage::ImageRgb8(pixels) => {
                pixels.as_chunks::<3>().0.iter().copied().for_each(count);
            }
            DynamicImage::ImageRgba8(pixels) => {
                let pixels = pixels.as_chunks::<4>().0.iter();
                pixels.for_each(|&[red, green, blue, _]| count([red, green, blue]));
            }
            other => {
                let pixels = other.to_rgb8();
                pixels.as_chunks::<3>().0.iter().copied().for_each(count);
            }
        }
        counts
    }

    /// The tallest the shapes are drawn: the fullest level that is
    /// neither black nor white. A sky burnt out, or a black border,
    /// would otherwise leave everything else flat on the floor.
    fn ceiling(&self) -> u32 {
        let inner = |levels: &[u32; 256]| levels[1..255].iter().copied().max().unwrap_or(0);
        let tallest = inner(&self.red)
            .max(inner(&self.green))
            .max(inner(&self.blue));
        let ends = |levels: &[u32; 256]| levels[0].max(levels[255]);
        if tallest == 0 {
            ends(&self.red).max(ends(&self.green)).max(ends(&self.blue))
        } else {
            tallest
        }
    }

    /// The histogram as a picture, clear where no shape is.
    #[must_use]
    pub fn plot(&self, width: u32, height: u32) -> RgbaImage {
        let ceiling = u64::from(self.ceiling().max(1));
        let mut plot = RgbaImage::new(width, height);
        for x in 0..width {
            // The levels this column stands for, averaged.
            let from = (x * 256 / width.max(1)) as usize;
            let to = (((x + 1) * 256).div_ceil(width.max(1)) as usize).clamp(from + 1, 256);
            let tall = |levels: &[u32; 256]| {
                let sum: u64 = levels[from..to].iter().map(|&n| u64::from(n)).sum();
                let mean = sum / (to - from) as u64;
                let rows = mean * u64::from(height) / ceiling;
                // A level some pixels have shows, however few they are.
                let rows = if sum > 0 { rows.max(1) } else { rows };
                u32::try_from(rows.min(u64::from(height))).unwrap_or(height)
            };
            let heights = [tall(&self.red), tall(&self.green), tall(&self.blue)];
            for y in 0..height {
                let above = height - y;
                let inside = heights.map(|tall| tall >= above);
                let colour = match inside {
                    [false, false, false] => continue,
                    [true, true, true] => ALL,
                    _ => {
                        // Shapes over each other show as their colours mixed.
                        let shapes = [RED, GREEN, BLUE];
                        let mixed = shapes.iter().zip(inside).filter(|(_, inside)| *inside);
                        let count: u32 = inside.iter().map(|&inside| u32::from(inside)).sum();
                        let sum = mixed.fold([0u32; 3], |sum, (colour, _)| {
                            [0, 1, 2].map(|at| sum[at] + u32::from(colour[at]))
                        });
                        sum.map(|part| u8::try_from(part / count).unwrap_or(u8::MAX))
                    }
                };
                plot.put_pixel(x, y, Rgba([colour[0], colour[1], colour[2], 255]));
            }
        }
        plot
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    #[test]
    fn counts_every_pixel_once_for_each_colour() {
        let picture = RgbImage::from_fn(4, 2, |x, _| {
            if x < 3 {
                Rgb([200, 100, 0])
            } else {
                Rgb([10, 100, 255])
            }
        });
        let counts = Histogram::of(&DynamicImage::ImageRgb8(picture.clone()));
        assert_eq!((counts.red[200], counts.red[10]), (6, 2));
        assert_eq!(counts.green[100], 8);
        assert_eq!((counts.blue[0], counts.blue[255]), (6, 2));
        assert_eq!(counts.red.iter().sum::<u32>(), 8);
        // The same of a picture that has transparency.
        let clear = DynamicImage::ImageRgb8(picture).to_rgba8();
        assert_eq!(Histogram::of(&DynamicImage::ImageRgba8(clear)), counts);
    }

    #[test]
    fn the_plot_has_each_colour_where_its_levels_are() {
        // Dark red, middling green, light blue, and some grey.
        let picture = RgbImage::from_fn(40, 10, |x, _| match x {
            0..30 => Rgb([32, 128, 224]),
            _ => Rgb([64, 64, 64]),
        });
        let plot = Histogram::of(&DynamicImage::ImageRgb8(picture)).plot(256, 50);
        let at = |x: u32, y: u32| plot.get_pixel(x, y).0;
        assert_eq!(at(32, 49), [RED[0], RED[1], RED[2], 255]);
        assert_eq!(at(128, 49), [GREEN[0], GREEN[1], GREEN[2], 255]);
        assert_eq!(at(224, 49), [BLUE[0], BLUE[1], BLUE[2], 255]);
        // The fullest level reaches the top; one a third as full does not.
        assert_eq!(at(32, 0)[3], 255);
        assert_eq!(at(64, 49), [ALL[0], ALL[1], ALL[2], 255]);
        assert_eq!(at(64, 20)[3], 0);
        assert_eq!(at(100, 49)[3], 0);
    }

    #[test]
    fn burnt_out_white_does_not_flatten_the_rest() {
        let picture = RgbImage::from_fn(100, 10, |x, _| match x {
            0..90 => Rgb([255, 255, 255]),
            _ => Rgb([90, 90, 90]),
        });
        let plot = Histogram::of(&DynamicImage::ImageRgb8(picture)).plot(256, 40);
        assert_eq!(plot.get_pixel(90, 0).0[3], 255);
        assert_eq!(plot.get_pixel(255, 0).0[3], 255);
        // A picture of one colour still shows it.
        let white = RgbImage::from_pixel(8, 8, Rgb([255, 255, 255]));
        let plot = Histogram::of(&DynamicImage::ImageRgb8(white)).plot(256, 40);
        assert_eq!(plot.get_pixel(255, 0).0[3], 255);
    }
}
