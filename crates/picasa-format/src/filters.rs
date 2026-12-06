//! The `filters=` value: the ordered list of edits applied to an image.
//!
//! Looks like `crop64=1,199a2666e665d999;enhance=1;finetune2=1,0.0,0.0,0.19,00000000,0.0;`.
//! Each filter is `name=arg,arg,...` and the list is applied left to right.
//! The first argument is conventionally `1` (enabled).
//!
//! Filters are kept as raw strings so unknown ones survive a round trip.
//! Only the meanings we are confident about get typed accessors.

use crate::rect::Rect64;

#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    pub name: String,
    pub args: Vec<String>,
}

impl Filter {
    /// A filter with no settings, such as `sepia=1`.
    #[must_use]
    pub fn flag(name: &str) -> Self {
        Filter {
            name: name.to_owned(),
            args: vec!["1".to_owned()],
        }
    }

    /// An enabled filter with the given settings after the leading `1`.
    #[must_use]
    pub fn with_args(name: &str, args: impl IntoIterator<Item = String>) -> Self {
        let mut filter = Filter::flag(name);
        filter.args.extend(args);
        filter
    }

    #[must_use]
    pub fn crop64(rect: Rect64) -> Self {
        Filter::with_args("crop64", [rect.to_hex()])
    }

    /// Picasa keeps switched-off filters in the list with a leading `0`.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.args.first().is_none_or(|flag| flag != "0")
    }

    /// A colour argument, `[red, green, blue]`. Picasa writes eight hex
    /// digits, but only the low six are the colour.
    #[must_use]
    pub fn arg_color(&self, index: usize) -> Option<[u8; 3]> {
        let value = u32::from_str_radix(self.args.get(index)?, 16).ok()?;
        let [_, red, green, blue] = value.to_be_bytes();
        Some([red, green, blue])
    }

    #[must_use]
    pub fn arg_f32(&self, index: usize) -> Option<f32> {
        self.args.get(index)?.parse().ok()
    }

    /// The crop rectangle, if this is a `crop64` filter. (The older `crop`
    /// filter holds pixel positions; the image's `crop=` key has the same
    /// rectangle in the usual form.)
    #[must_use]
    pub fn crop(&self) -> Option<Rect64> {
        if self.name != "crop64" {
            return None;
        }
        Rect64::parse(self.args.get(1)?)
    }

    #[must_use]
    pub fn description(&self) -> Option<&'static str> {
        Some(match self.name.as_str() {
            "crop64" | "crop" => "Crop",
            "tilt" => "Straighten",
            "redeye" => "Red-eye removal",
            "enhance" => "I'm Feeling Lucky",
            "autolight" => "Auto contrast",
            "autocolor" => "Auto colour",
            "retouch" => "Retouch",
            "finetune2" | "finetune" => {
                "Tuning (fill light, highlights, shadows, colour temperature)"
            }
            "fill" => "Fill light",
            "unsharp2" | "unsharp" => "Sharpen",
            "sepia" => "Sepia",
            "bw" => "Black and white",
            "warm" => "Warmify",
            "grain2" | "grain" => "Film grain",
            "Holga" => "Holga-ish",
            "Lomo" => "Lomo-ish",
            "Vignette" => "Vignette",
            "IR" => "Infrared film",
            "tint" => "Tint",
            "sat" => "Saturation",
            "radblur" => "Soft focus",
            "glow2" => "Glow",
            "ansel" => "Filtered black and white",
            "radsat" => "Focal black and white",
            "dir_tint" => "Graduated tint",
            _ => return None,
        })
    }
}

/// A number the way Picasa writes them: six decimals.
#[must_use]
pub fn number(value: f32) -> String {
    let text = format!("{value:.6}");
    if text == "-0.000000" {
        text[1..].to_owned()
    } else {
        text
    }
}

/// A colour the way Picasa writes them in filters: `00rrggbb`.
#[must_use]
pub fn color([red, green, blue]: [u8; 3]) -> String {
    format!("00{red:02x}{green:02x}{blue:02x}")
}

#[must_use]
pub fn parse(value: &str) -> Vec<Filter> {
    value
        .split(';')
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('=') {
            Some((name, args)) => Filter {
                name: name.to_owned(),
                args: args.split(',').map(str::to_owned).collect(),
            },
            None => Filter {
                name: part.to_owned(),
                args: Vec::new(),
            },
        })
        .collect()
}

#[must_use]
pub fn format(filters: &[Filter]) -> String {
    let mut out = String::new();
    for f in filters {
        out.push_str(&f.name);
        if !f.args.is_empty() {
            out.push('=');
            out.push_str(&f.args.join(","));
        }
        out.push(';');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "crop64=1,199a2666e665d999;enhance=1;finetune2=1,0.000000,0.000000,0.190000,00000000,0.000000;mystery=1,abc;";

    #[test]
    fn round_trips() {
        assert_eq!(format(&parse(SAMPLE)), SAMPLE);
    }

    #[test]
    fn typed_access() {
        let filters = parse(SAMPLE);
        assert_eq!(filters.len(), 4);
        assert_eq!(filters[0].crop(), Rect64::parse("199a2666e665d999"));
        assert_eq!(filters[2].arg_f32(3), Some(0.19));
        assert_eq!(filters[1].description(), Some("I'm Feeling Lucky"));
        assert_eq!(filters[3].description(), None);
    }
}
