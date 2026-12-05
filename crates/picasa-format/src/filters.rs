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
