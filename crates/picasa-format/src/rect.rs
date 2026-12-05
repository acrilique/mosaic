//! Picasa's `rect64(...)` rectangle encoding, used for crops and faces.

use std::fmt;

/// A rectangle relative to the image: each edge is a 16-bit fraction of the
/// image width or height, so it is independent of resolution.
///
/// Encoded as one 64-bit hex number, `left top right bottom`, with leading
/// zeros dropped: `rect64(3f845bcb59418507)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect64 {
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
}

impl Rect64 {
    /// Accepts `rect64(hex)` or the bare hex digits (as used inside `crop64=`).
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let hex = match s.strip_prefix("rect64(") {
            Some(rest) => rest.strip_suffix(')')?,
            None => s,
        };
        if hex.is_empty() || hex.len() > 16 {
            return None;
        }
        let v = u64::from_str_radix(hex, 16).ok()?;
        Some(Rect64 {
            left: (v >> 48) as u16,
            top: (v >> 32) as u16,
            right: (v >> 16) as u16,
            bottom: v as u16,
        })
    }

    /// The bare hex form, without the `rect64(...)` wrapper.
    pub fn to_hex(self) -> String {
        let v = (self.left as u64) << 48
            | (self.top as u64) << 32
            | (self.right as u64) << 16
            | self.bottom as u64;
        format!("{v:x}")
    }

    /// Edges as fractions in `0.0..=1.0`: `(left, top, right, bottom)`.
    pub fn to_fractions(self) -> (f32, f32, f32, f32) {
        let f = |v: u16| v as f32 / u16::MAX as f32;
        (f(self.left), f(self.top), f(self.right), f(self.bottom))
    }

    /// Pixel rectangle `(x, y, width, height)` for an image of the given size.
    pub fn to_pixels(self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let (l, t, r, b) = self.to_fractions();
        let x0 = (l * width as f32).round() as u32;
        let y0 = (t * height as f32).round() as u32;
        let x1 = (r * width as f32).round() as u32;
        let y1 = (b * height as f32).round() as u32;
        (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
    }
}

impl fmt::Display for Rect64 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "rect64({})", self.to_hex())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        let r = Rect64::parse("rect64(3f845bcb59418507)").unwrap();
        assert_eq!((r.left, r.top, r.right, r.bottom), (0x3f84, 0x5bcb, 0x5941, 0x8507));
        assert_eq!(r.to_string(), "rect64(3f845bcb59418507)");
    }

    #[test]
    fn pads_dropped_leading_zeros() {
        let r = Rect64::parse("rect64(a3d70a3d70a3)").unwrap();
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0xa3d7, 0x0a3d, 0x70a3));
        assert_eq!(r.to_hex(), "a3d70a3d70a3");
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(Rect64::parse("rect64(xyz)"), None);
        assert_eq!(Rect64::parse("rect64(12345678901234567)"), None);
        assert_eq!(Rect64::parse(""), None);
    }

    #[test]
    fn pixels() {
        let full = Rect64 { left: 0, top: 0, right: u16::MAX, bottom: u16::MAX };
        assert_eq!(full.to_pixels(4000, 3000), (0, 0, 4000, 3000));
    }
}
