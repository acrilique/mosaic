//! The pixel work behind each of Picasa's edits.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "pixel arithmetic on values that are small and range-checked, written like the formulas it follows"
)]

pub mod blur;
pub mod effects;
pub mod geometry;
pub mod tone;

fn clamp(value: i64) -> u8 {
    value.clamp(0, 255) as u8
}
