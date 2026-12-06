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
    #[must_use]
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
        let b = v.to_be_bytes();
        Some(Rect64 {
            left: u16::from_be_bytes([b[0], b[1]]),
            top: u16::from_be_bytes([b[2], b[3]]),
            right: u16::from_be_bytes([b[4], b[5]]),
            bottom: u16::from_be_bytes([b[6], b[7]]),
        })
    }

    #[must_use]
    pub fn to_hex(self) -> String {
        let v = u64::from(self.left) << 48
            | u64::from(self.top) << 32
            | u64::from(self.right) << 16
            | u64::from(self.bottom);
        format!("{v:x}")
    }

    /// Fractions outside 0 to 1 are clamped to the picture's edge.
    #[must_use]
    pub fn from_fractions(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to the range of u16 first"
        )]
        let edge = |v: f32| (v.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16;
        Rect64 {
            left: edge(left),
            top: edge(top),
            right: edge(right),
            bottom: edge(bottom),
        }
    }

    #[must_use]
    pub fn to_fractions(self) -> (f32, f32, f32, f32) {
        let f = |v: u16| f32::from(v) / f32::from(u16::MAX);
        (f(self.left), f(self.top), f(self.right), f(self.bottom))
    }

    /// Pixel rectangle `(x, y, width, height)` for an image of the given size.
    #[must_use]
    pub fn to_pixels(self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        // Integers, because `f32` cannot hold every pixel position of a large
        // photo exactly.
        let scale = |edge: u16, length: u32| {
            let max = u64::from(u16::MAX);
            let pixel = (u64::from(edge) * u64::from(length) + max / 2) / max;
            u32::try_from(pixel).unwrap_or(length)
        };
        let (x0, x1) = (scale(self.left, width), scale(self.right, width));
        let (y0, y1) = (scale(self.top, height), scale(self.bottom, height));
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
        assert_eq!(
            (r.left, r.top, r.right, r.bottom),
            (0x3f84, 0x5bcb, 0x5941, 0x8507)
        );
        assert_eq!(r.to_string(), "rect64(3f845bcb59418507)");
    }

    #[test]
    fn pads_dropped_leading_zeros() {
        let r = Rect64::parse("rect64(a3d70a3d70a3)").unwrap();
        assert_eq!(
            (r.left, r.top, r.right, r.bottom),
            (0, 0xa3d7, 0x0a3d, 0x70a3)
        );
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
        let full = Rect64 {
            left: 0,
            top: 0,
            right: u16::MAX,
            bottom: u16::MAX,
        };
        assert_eq!(full.to_pixels(4000, 3000), (0, 0, 4000, 3000));
    }
}
