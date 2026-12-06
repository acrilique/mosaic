//! The `text=` value: the captions Picasa's Text tool draws on a picture.
//!
//! ```text
//! text=<blocks>;<block length>;<text length>;<text>;<font>;<x>,<y>,<size>,<rotation>;<style>;;
//! ```
//!
//! Fields are length-prefixed because the text itself may hold semicolons:
//! a line break is stored as `&#010;`. Both lengths count UTF-8 bytes of
//! the *decoded* text. Checked against the caption in
//! `tests/fixtures/real_test_folder.picasa.ini`.

use std::fmt::Write as _;

use crate::filters::number;

#[derive(Debug, Clone, PartialEq)]
pub struct TextBlock {
    pub text: String,
    /// Full font name, as the system lists it.
    pub font: String,
    /// Top left corner of the text before it is turned, as fractions of
    /// the picture's width and height.
    pub x: f32,
    pub y: f32,
    /// Height of a line, as a fraction of the picture's height.
    pub size: f32,
    /// Radians.
    pub rotation: f32,
    pub style: TextStyle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    /// `0xAARRGGBB`.
    pub fill: u32,
    pub outline: u32,
    /// Two numbers Picasa always writes as 128 and 1; kept as found.
    pub reserved: (f32, f32),
    /// 0 to 1; 0 draws no outline.
    pub outline_width: f32,
    /// 0.1 to 1.
    pub opacity: f32,
    /// 400 is regular, 700 bold.
    pub weight: u32,
    /// Bits 8 to 15 are the alignment, the low byte says which of fill and
    /// outline are drawn.
    pub layout: u32,
    /// Bit 0 underlines, bit 3 slants; Picasa also sets `0xC000`.
    pub flags: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

const UNDERLINE: u32 = 1;
const ITALIC: u32 = 8;

impl Default for TextStyle {
    /// What Picasa starts a new caption with: white, outlined in black.
    fn default() -> Self {
        TextStyle {
            fill: 0xffff_ffff,
            outline: 0xff00_0000,
            reserved: (128.0, 1.0),
            outline_width: 0.5,
            opacity: 1.0,
            weight: 400,
            layout: 2,
            flags: 0xc000,
        }
    }
}

impl TextStyle {
    #[must_use]
    pub fn align(&self) -> Align {
        match (self.layout >> 8) & 0xff {
            1 => Align::Center,
            2 => Align::Right,
            _ => Align::Left,
        }
    }

    pub fn set_align(&mut self, align: Align) {
        let bits = match align {
            Align::Left => 0,
            Align::Center => 1,
            Align::Right => 2,
        };
        self.layout = (self.layout & 0xff) | (bits << 8);
    }

    #[must_use]
    pub fn has_fill(&self) -> bool {
        self.layout & 0xff != 1
    }

    #[must_use]
    pub fn has_outline(&self) -> bool {
        self.layout & 0xff != 0 && self.outline_width > 0.0
    }

    #[must_use]
    pub fn bold(&self) -> bool {
        self.weight >= 600
    }

    pub fn set_bold(&mut self, bold: bool) {
        self.weight = if bold { 700 } else { 400 };
    }

    #[must_use]
    pub fn italic(&self) -> bool {
        self.flags & ITALIC != 0
    }

    pub fn set_italic(&mut self, italic: bool) {
        self.flags = (self.flags & !ITALIC) | if italic { ITALIC } else { 0 };
    }

    #[must_use]
    pub fn underline(&self) -> bool {
        self.flags & UNDERLINE != 0
    }

    fn parse(value: &str) -> Option<Self> {
        let mut parts = value.strip_prefix("v1,")?.split(',');
        let mut next = || parts.next();
        Some(TextStyle {
            fill: next()?.parse().ok()?,
            outline: next()?.parse().ok()?,
            reserved: (next()?.parse().ok()?, next()?.parse().ok()?),
            outline_width: next()?.parse().ok()?,
            opacity: next()?.parse().ok()?,
            weight: next()?.parse().ok()?,
            layout: next()?.parse().ok()?,
            flags: next()?.parse().ok()?,
        })
    }

    fn format(&self) -> String {
        format!(
            "v1,{},{},{},{},{},{},{},{},{}",
            self.fill,
            self.outline,
            number(self.reserved.0),
            number(self.reserved.1),
            number(self.outline_width),
            number(self.opacity),
            self.weight,
            self.layout,
            self.flags
        )
    }
}

fn encode(text: &str) -> String {
    text.replace('\n', "&#010;")
}

fn decode(text: &str) -> String {
    text.replace("&#010;", "\n")
}

/// `None` if any block is in a form this does not know (Picasa 3.9 writes
/// only the `v1` style), so that such a value is left alone, not rewritten.
#[must_use]
pub fn parse(value: &str) -> Option<Vec<TextBlock>> {
    let (count, mut rest) = value.split_once(';')?;
    let count: usize = count.parse().ok()?;
    let mut blocks = Vec::new();
    for _ in 0..count {
        let (_block_length, after) = rest.split_once(';')?;
        let (text_length, after) = after.split_once(';')?;
        let text_length: usize = text_length.parse().ok()?;
        // The stored text is longer than its decoded length when it holds
        // line breaks, so look for the end from the decoded length onwards.
        let mut end = None;
        for (at, _) in after.match_indices(';') {
            if at >= text_length && decode(&after[..at]).len() == text_length {
                end = Some(at);
                break;
            }
        }
        let end = end?;
        let text = decode(&after[..end]);
        let mut fields = after[end + 1..].splitn(4, ';');
        let font = fields.next()?.to_owned();
        let geometry: Vec<f32> = fields
            .next()?
            .split(',')
            .map(str::parse)
            .collect::<Result<_, _>>()
            .ok()?;
        let [x, y, size, rotation] = geometry[..] else {
            return None;
        };
        let style = TextStyle::parse(fields.next()?)?;
        rest = fields.next()?.strip_prefix(';')?;
        blocks.push(TextBlock {
            text,
            font,
            x,
            y,
            size,
            rotation,
            style,
        });
    }
    Some(blocks)
}

#[must_use]
pub fn format(blocks: &[TextBlock]) -> String {
    let mut out = format!("{};", blocks.len());
    for block in blocks {
        let geometry = [block.x, block.y, block.size, block.rotation]
            .map(number)
            .join(",");
        let length = block.text.len();
        // The block length counts the decoded text, like the text length.
        let body = format!("{};{geometry};{};", block.font, block.style.format());
        let block_length = length.to_string().len() + 1 + length + 1 + body.len();
        let _ = write!(
            out,
            "{block_length};{length};{};{body};",
            encode(&block.text)
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Written by Picasa 3.9.
    const REAL: &str = "1;137;12;qweeqewasdaw;Cantarell;0.248996,0.059130,0.055556,0.000000;v1,4278190080,4294967295,128.000000,1.000000,0.500000,0.101563,400,2,49152;;";

    #[test]
    fn real_caption_round_trips() {
        let blocks = parse(REAL).unwrap();
        assert_eq!(blocks.len(), 1);
        let block = &blocks[0];
        assert_eq!(block.text, "qweeqewasdaw");
        assert_eq!(block.font, "Cantarell");
        assert!((block.size - 0.055_556).abs() < 1e-6);
        assert_eq!(block.style.fill, 0xff00_0000);
        assert_eq!(block.style.align(), Align::Left);
        assert!(block.style.has_fill() && block.style.has_outline());
        assert_eq!(format(&blocks), REAL);
    }

    #[test]
    fn line_breaks_and_semicolons_survive() {
        let mut style = TextStyle::default();
        style.set_align(Align::Center);
        style.set_bold(true);
        style.set_italic(true);
        let blocks = vec![
            TextBlock {
                text: "a;b\nc".into(),
                font: "Arial".into(),
                x: 0.5,
                y: 0.25,
                size: 0.1,
                rotation: -1.5,
                style,
            },
            TextBlock {
                text: "Montgó".into(),
                font: "DejaVu Sans".into(),
                x: 0.1,
                y: 0.9,
                size: 0.05,
                rotation: 0.0,
                style: TextStyle::default(),
            },
        ];
        let value = format(&blocks);
        assert!(value.contains(";5;a;b&#010;c;Arial;"));
        assert_eq!(parse(&value).unwrap(), blocks);
        assert!(blocks[0].style.italic() && blocks[0].style.bold());
    }

    #[test]
    fn unknown_forms_are_refused() {
        assert_eq!(parse("1;20;3;abc;Arial;0,0,0,0;4278190080,1;;"), None);
        assert_eq!(parse("garbage"), None);
    }
}
