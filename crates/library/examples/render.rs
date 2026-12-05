//! Renders one photo with its Picasa edits and saves the result, to compare
//! with what Picasa itself produced.
//!
//!     cargo run -p mosaic-library --example render -- <photo> <output image>

use std::path::Path;

use mosaic_library::{Edits, render};
use picasa_format::FolderMeta;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [photo, output] = args.as_slice() else {
        eprintln!("usage: render <photo> <output image>");
        std::process::exit(2);
    };
    let photo = Path::new(photo);
    let dir = photo.parent().ok_or("photo has no folder")?;
    let name = photo.file_name().ok_or("not a file")?.to_string_lossy();
    let edits = FolderMeta::load(dir)?
        .and_then(|meta| meta.image(&name).map(|image| Edits::from_meta(&image)))
        .unwrap_or_default();
    println!("{edits:?}");
    let img = render::render(photo, &edits)?;
    println!("{} x {}", img.width(), img.height());
    img.save(output)?;
    Ok(())
}
