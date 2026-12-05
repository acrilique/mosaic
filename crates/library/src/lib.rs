//! The photo library behind the app: finds photos on disk, renders them with
//! their Picasa edits, and caches thumbnails. No UI code.

pub mod render;
pub mod scan;
pub mod thumbs;

pub use render::Edits;
pub use scan::{Folder, Photo, scan};
pub use thumbs::ThumbCache;
