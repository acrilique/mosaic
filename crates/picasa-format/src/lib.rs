//! Reader and writer for the metadata Picasa stores next to photos.
//!
//! Picasa keeps a `.picasa.ini` (older versions: `Picasa.ini`) in every photo
//! folder. It records stars, edits, crops, face regions and album membership.
//!
//! The crate is layered:
//!
//! - [`ini`]: a lossless document model. Anything not understood is kept
//!   byte-for-byte, so a file can be changed and written back without
//!   destroying data that real Picasa still relies on.
//! - [`rect`], [`filters`]: decoders for the value encodings Picasa uses.
//! - [`folder`]: a typed view of one folder's metadata.
//!
//! The format knowledge here comes from community documentation, not from a
//! specification. Treat the typed accessors as best-effort until they have
//! been checked against a real library.

pub mod filters;
pub mod folder;
pub mod ini;
pub mod rect;

pub use filters::Filter;
pub use folder::{Album, Face, FolderMeta, ImageMeta};
pub use ini::{IniDocument, Section};
pub use rect::Rect64;
