//! Draws the captions of Picasa's Text tool onto a picture.
//!
//! Fonts are looked up among those installed here by the name Picasa
//! stored; a caption written with a font this computer lacks is drawn in
//! the default sans-serif one.

use std::sync::OnceLock;

use fontdb::{Database, Family, Query, Stretch, Style, Weight};
use image::RgbImage;
use picasa_format::text::Align;
use picasa_format::{TextBlock, TextStyle};
use tiny_skia::{FillRule, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// Width of a full-strength outline, as a fraction of the text's height.
const OUTLINE: f32 = 0.16;

fn fonts() -> &'static Database {
    static FONTS: OnceLock<Database> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts = Database::new();
        fonts.load_system_fonts();
        fonts
    })
}

/// The installed font families, sorted, for a font menu.
#[must_use]
pub fn families() -> Vec<String> {
    let mut names: Vec<String> = fonts()
        .faces()
        .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// The family used when a caption does not name one that is installed.
#[must_use]
pub fn default_family() -> String {
    static DEFAULT: OnceLock<String> = OnceLock::new();
    DEFAULT
        .get_or_init(|| {
            let installed = families();
            // What the system calls its sans-serif font is not always
            // installed, so some common ones are tried after it.
            let system = fonts().family_name(&Family::SansSerif).to_owned();
            let usual = [
                "Arial",
                "DejaVu Sans",
                "Liberation Sans",
                "Noto Sans",
                "Helvetica",
            ];
            let found = std::iter::once(system.as_str())
                .chain(usual)
                .find(|name| installed.iter().any(|family| family == name))
                .map(str::to_owned);
            found
                .or_else(|| installed.first().cloned())
                .unwrap_or(system)
        })
        .clone()
}

fn find(block: &TextBlock) -> Option<fontdb::ID> {
    let fonts = fonts();
    let query = |name: &str| {
        fonts.query(&Query {
            families: &[Family::Name(name)],
            weight: Weight(u16::try_from(block.style.weight).unwrap_or(400)),
            stretch: Stretch::Normal,
            style: if block.style.italic() {
                Style::Italic
            } else {
                Style::Normal
            },
        })
    };
    // Picasa stores full names such as "Arial Bold": try without the
    // trailing words until a family matches.
    let mut name = block.font.as_str();
    loop {
        if let Some(id) = query(name) {
            return Some(id);
        }
        match name.rsplit_once(' ') {
            Some((shorter, _)) => name = shorter,
            None => break,
        }
    }
    query(&default_family())
}

struct Glyphs {
    path: PathBuilder,
    scale: f32,
    x: f32,
    y: f32,
}

impl Glyphs {
    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        // Fonts measure upwards, pictures downwards.
        (self.x + x * self.scale, self.y - y * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for Glyphs {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x1, y1) = self.point(x1, y1);
        let (x, y) = self.point(x, y);
        self.path.quad_to(x1, y1, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x1, y1) = self.point(x1, y1);
        let (x2, y2) = self.point(x2, y2);
        let (x, y) = self.point(x, y);
        self.path.cubic_to(x1, y1, x2, y2, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

/// Runs `with` on the font a caption is drawn in.
fn with_face<T>(block: &TextBlock, with: impl FnOnce(&ttf_parser::Face) -> Option<T>) -> Option<T> {
    let id = find(block)?;
    fonts().with_face_data(id, |data, index| {
        let mut face = ttf_parser::Face::parse(data, index).ok()?;
        #[expect(clippy::cast_precision_loss, reason = "a font weight, 100 to 900")]
        let _ = face.set_variation(
            ttf_parser::Tag::from_bytes(b"wght"),
            block.style.weight as f32,
        );
        with(&face)
    })?
}

/// What it takes to break a caption into lines: all in lines' heights,
/// so that it holds at any size.
pub(crate) struct Setting {
    /// How wide each word is.
    pub widths: Vec<f32>,
    /// How wide the space between two words is.
    pub space: f32,
    /// How far under a line the next one is.
    pub advance: f32,
    /// How far the outline reaches past the letters, on each side.
    pub outline: f32,
}

/// How `words` are set in a caption's font: [`shape`] sets them so.
pub(crate) fn setting(block: &TextBlock, words: &[&str]) -> Option<Setting> {
    with_face(block, |face| {
        let (ascender, descender) = (f32::from(face.ascender()), f32::from(face.descender()));
        let tall = ascender - descender;
        if tall <= 0.0 {
            return None;
        }
        let advance = |c: char| {
            face.glyph_index(c)
                .and_then(|glyph| face.glyph_hor_advance(glyph))
                .map_or(0.0, f32::from)
                / tall
        };
        Some(Setting {
            widths: words
                .iter()
                .map(|word| word.chars().map(advance).sum())
                .collect(),
            space: advance(' '),
            advance: (tall + f32::from(face.line_gap())) / tall,
            outline: if block.style.has_outline() {
                block.style.outline_width * OUTLINE / 2.0
            } else {
                0.0
            },
        })
    })
}

/// The caption's outline, with its top left corner at the origin, and its
/// width and height.
fn shape(block: &TextBlock, height: f32) -> Option<(Path, f32, f32)> {
    with_face(block, |face| {
        let (ascender, descender) = (f32::from(face.ascender()), f32::from(face.descender()));
        let line = ascender - descender + f32::from(face.line_gap());
        let scale = height / (ascender - descender);
        let advance = |c: char| {
            face.glyph_index(c)
                .and_then(|glyph| face.glyph_hor_advance(glyph))
                .map_or(0.0, f32::from)
                * scale
        };
        let lines: Vec<&str> = block.text.split('\n').collect();
        let widths: Vec<f32> = lines
            .iter()
            .map(|line| line.chars().map(advance).sum())
            .collect();
        let width = widths.iter().copied().fold(0.0, f32::max);
        let mut glyphs = Glyphs {
            path: PathBuilder::new(),
            scale,
            x: 0.0,
            y: 0.0,
        };
        for (row, (text, line_width)) in lines.iter().zip(&widths).enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a line number")]
            let baseline = ascender * scale + row as f32 * line * scale;
            let start = match block.style.align() {
                Align::Left => 0.0,
                Align::Center => (width - line_width) / 2.0,
                Align::Right => width - line_width,
            };
            glyphs.x = start;
            glyphs.y = baseline;
            for c in text.chars() {
                if let Some(glyph) = face.glyph_index(c) {
                    face.outline_glyph(glyph, &mut glyphs);
                }
                glyphs.x += advance(c);
            }
            if block.style.underline()
                && let Some(metrics) = face.underline_metrics()
                && let Some(bar) = Rect::from_xywh(
                    start,
                    baseline - f32::from(metrics.position) * scale,
                    *line_width,
                    (f32::from(metrics.thickness) * scale).max(1.0),
                )
            {
                glyphs.path.push_rect(bar);
            }
        }
        #[expect(clippy::cast_precision_loss, reason = "a number of lines")]
        let total = (ascender - descender) * scale + (lines.len() - 1) as f32 * line * scale;
        Some((glyphs.path.finish()?, width, total))
    })
}

/// One line in the default font, `height` tall, with its top left corner
/// at the origin; and how wide it is.
pub(crate) fn line(text: &str, height: f32) -> Option<(Path, f32)> {
    let block = TextBlock {
        text: text.replace('\n', " "),
        font: default_family(),
        x: 0.0,
        y: 0.0,
        size: 0.0,
        rotation: 0.0,
        style: TextStyle::default(),
    };
    let (path, width, _) = shape(&block, height)?;
    Some((path, width))
}

/// Text height of a watermark, as a fraction of the picture's shorter side.
const WATERMARK_SIZE: f32 = 0.04;
/// Below this many pixels the text is no longer readable.
const WATERMARK_MIN: f32 = 10.0;

/// Writes one line in the bottom right corner, where Picasa's export put
/// its watermark: white, with a thin dark outline so that it also shows
/// on a light picture.
#[expect(clippy::cast_precision_loss, reason = "picture sizes")]
pub fn watermark(img: &mut RgbImage, text: &str) {
    let text = text.trim().replace('\n', " ");
    if text.is_empty() {
        return;
    }
    let (width, height) = (img.width() as f32, img.height() as f32);
    let mut size = (width.min(height) * WATERMARK_SIZE).max(WATERMARK_MIN);
    let Some((_, mut text_width)) = line(&text, size) else {
        return;
    };
    // A long line is made smaller rather than cut off.
    let room = width * 0.94;
    if text_width > room {
        size *= room / text_width;
        text_width = room;
    }
    let margin = size * 0.5;
    let block = TextBlock {
        text,
        font: default_family(),
        x: ((width - text_width - margin) / width).max(0.0),
        y: ((height - size - margin) / height).max(0.0),
        size: size / height,
        rotation: 0.0,
        style: TextStyle {
            outline_width: 0.25,
            ..TextStyle::default()
        },
    };
    draw(img, std::slice::from_ref(&block));
}

/// Splits `0xAARRGGBB`, with the alpha scaled by `opacity`.
fn paint(colour: u32, opacity: f32) -> Paint<'static> {
    let [alpha, red, green, blue] = colour.to_be_bytes();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to a byte first"
    )]
    let alpha = (f32::from(alpha) * opacity.clamp(0.0, 1.0)).round() as u8;
    let mut paint = Paint::default();
    paint.set_color_rgba8(red, green, blue, alpha);
    paint.anti_alias = true;
    paint
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixel positions inside the picture"
)]
pub fn draw(img: &mut RgbImage, blocks: &[TextBlock]) {
    let (width, height) = (img.width() as f32, img.height() as f32);
    for block in blocks {
        let size = block.size * height;
        if size < 1.0 || block.text.trim().is_empty() {
            continue;
        }
        let Some((path, text_width, text_height)) = shape(block, size) else {
            continue;
        };
        // `x` and `y` place the corner of the upright text; the turn is
        // about the text's centre. (Which point Picasa turns about is a
        // guess: none of the captions it was checked against were turned.)
        let (half_width, half_height) = (text_width / 2.0, text_height / 2.0);
        let placed = Transform::from_translate(-half_width, -half_height)
            .post_rotate(block.rotation.to_degrees())
            .post_translate(block.x * width + half_width, block.y * height + half_height);
        let Some(path) = path.transform(placed) else {
            continue;
        };
        let stroke = Stroke {
            width: block.style.outline_width * OUTLINE * size,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        // Only the part of the picture the text covers is painted.
        let bounds = path.bounds();
        let margin = stroke.width + 2.0;
        let left = (bounds.left() - margin).floor().clamp(0.0, width) as u32;
        let top = (bounds.top() - margin).floor().clamp(0.0, height) as u32;
        let right = (bounds.right() + margin).ceil().clamp(0.0, width) as u32;
        let bottom = (bounds.bottom() + margin).ceil().clamp(0.0, height) as u32;
        let Some(mut layer) = Pixmap::new(right.saturating_sub(left), bottom.saturating_sub(top))
        else {
            continue;
        };
        let shift = Transform::from_translate(-(left as f32), -(top as f32));
        // The whole caption is one layer, so a see-through caption does not
        // show its outline through its fill.
        if block.style.has_outline() {
            layer.stroke_path(
                &path,
                &paint(block.style.outline, 1.0),
                &stroke,
                shift,
                None,
            );
        }
        if block.style.has_fill() {
            layer.fill_path(
                &path,
                &paint(block.style.fill, 1.0),
                FillRule::Winding,
                shift,
                None,
            );
        }
        let opacity = block.style.opacity.clamp(0.0, 1.0);
        for (index, source) in layer.pixels().iter().enumerate() {
            if source.alpha() == 0 {
                continue;
            }
            let x = left + index as u32 % layer.width();
            let y = top + index as u32 / layer.width();
            let pixel = img.get_pixel_mut(x, y);
            let keep = 1.0 - f32::from(source.alpha()) / 255.0 * opacity;
            for (value, colour) in
                pixel
                    .0
                    .iter_mut()
                    .zip([source.red(), source.green(), source.blue()])
            {
                *value = (f32::from(*value) * keep + f32::from(colour) * opacity).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_caption_where_it_is_placed() {
        let mut img = RgbImage::from_pixel(400, 300, image::Rgb([40, 90, 160]));
        let block = TextBlock {
            text: "Hola\nMontgó".into(),
            font: default_family(),
            x: 0.25,
            y: 0.25,
            size: 0.2,
            rotation: 0.0,
            style: TextStyle::default(),
        };
        draw(&mut img, std::slice::from_ref(&block));
        let changed: Vec<(u32, u32)> = img
            .enumerate_pixels()
            .filter(|(_, _, p)| p.0 != [40, 90, 160])
            .map(|(x, y, _)| (x, y))
            .collect();
        if changed.is_empty() {
            // A machine with no fonts at all has nothing to draw with.
            assert_eq!(families(), Vec::<String>::new());
            return;
        }
        let (left, right) = changed
            .iter()
            .fold((400, 0), |(l, r), (x, _)| (l.min(*x), r.max(*x)));
        let (top, bottom) = changed
            .iter()
            .fold((300, 0), |(t, b), (_, y)| (t.min(*y), b.max(*y)));
        // Two lines of 60 pixels, from a quarter of the way in.
        assert!(left.abs_diff(100) < 12, "{left} {right}");
        assert!(top.abs_diff(75) < 25, "{top} {bottom}");
        assert!((90..170).contains(&(bottom - top)), "{top} {bottom}");
        assert!(img.pixels().any(|p| p.0 == [255, 255, 255]));
        assert!(img.pixels().any(|p| p.0 == [0, 0, 0]));
    }
}
