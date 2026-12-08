//! Says what is found in camera RAW files, and how long each way of
//! reading them takes; with a directory as the first argument, also
//! writes there the pictures read. Nothing is written beside the files.
//!
//!     cargo run --release -p mosaic-library --example raw -- [OUT/] FILE...

use std::path::PathBuf;
use std::time::Instant;

use mosaic_library::raw::{self, Want};

fn main() {
    let mut files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let out = files.first().filter(|first| first.is_dir()).cloned();
    if out.is_some() {
        files.remove(0);
    }
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let data = match std::fs::read(&file) {
            Ok(data) => data,
            Err(e) => {
                println!("{name}: {e}");
                continue;
            }
        };
        let info = raw::inspect(&data);
        let preview = info.preview.as_ref().map_or_else(
            || "no picture of the camera's".to_owned(),
            |preview| format!("the camera's picture {}x{}", preview.size.0, preview.size.1),
        );
        println!(
            "{name}: {preview}, orientation {}, taken {}",
            info.orientation,
            info.taken
                .map_or_else(|| "unknown".to_owned(), |t| t.to_string()),
        );
        let started = Instant::now();
        let size = raw::dimensions(&file);
        println!(
            "  size {size:?} in {:.1?} (with reading the file)",
            started.elapsed()
        );
        for (label, want) in [
            ("thumbnail", Want::Quick(1024)),
            ("viewer", Want::Pixels(2048)),
            ("full", Want::Full),
        ] {
            let started = Instant::now();
            match raw::load(&data, want) {
                Ok(loaded) => {
                    println!(
                        "  {label}: {}x{} of {}x{} in {:.0?}",
                        loaded.image.width(),
                        loaded.image.height(),
                        loaded.full_size.0,
                        loaded.full_size.1,
                        started.elapsed(),
                    );
                    if let Some(out) = &out {
                        let to = out.join(format!("{name}-{label}.jpg"));
                        let mut picture = loaded.image.thumbnail(1600, 1600);
                        picture.apply_orientation(loaded.orientation);
                        if let Err(e) = picture.into_rgb8().save(&to) {
                            println!("  {}: {e}", to.display());
                        }
                    }
                }
                Err(e) => println!("  {label}: {e}"),
            }
        }
    }
}
