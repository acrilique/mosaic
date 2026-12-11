//! Picasa keeps a `.picasa.ini` (older versions: `Picasa.ini`) in every photo
//! folder. It records stars, edits, crops, face regions and album membership.
//!
//! Anything not understood is kept byte-for-byte, so a file can be changed
//! and written back without destroying data that real Picasa still relies on.
//!
//! The format knowledge here comes from community documentation, checked
//! against a real library of 1,300 ini files written by Picasa 3.9 over
//! fifteen years. `tests/fixtures/real_test_folder.picasa.ini` is one of
//! those files, with only the person's name changed, and
//! `tests/fixtures/library` has 31 more, with stand-ins for whatever says
//! something of somebody (see `examples/sanitise.rs`).

pub mod contacts;
pub mod filters;
pub mod folder;
pub mod ini;
pub mod rect;
pub mod text;

pub use filters::Filter;
pub use folder::{Album, Face, FolderMeta, ImageMeta};
pub use ini::{IniDocument, Section};
pub use rect::Rect64;
pub use text::{TextBlock, TextStyle};
