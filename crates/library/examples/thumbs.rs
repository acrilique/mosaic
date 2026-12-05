//! Scans a photo tree and builds every thumbnail, reporting how long it took.
//!
//!     cargo run --release -p mosaic-library --example thumbs -- <photos> <cache dir>
//!
//! Never writes inside the photo tree; only the cache directory is touched.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use mosaic_library::{Edits, Folder, Photo, ThumbCache, scan};

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, cache_dir] = args.as_slice() else {
        eprintln!("usage: thumbs <photo folder> <cache dir>");
        std::process::exit(2);
    };

    let start = Instant::now();
    let folders = scan(Path::new(root));
    let jobs: Vec<(&Folder, &Photo)> = folders
        .iter()
        .flat_map(|f| f.photos.iter().map(move |p| (f, p)))
        .collect();
    println!(
        "{} photos in {} folders (scanned in {:.2?})",
        jobs.len(),
        folders.len(),
        start.elapsed()
    );

    let cache = ThumbCache::new(cache_dir, 256);
    let next = AtomicUsize::new(0);
    let failed = AtomicUsize::new(0);
    let incomplete = AtomicUsize::new(0);
    let start = Instant::now();

    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, std::num::NonZero::get) {
            scope.spawn(|| {
                while let Some((folder, photo)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let edits = folder
                        .meta
                        .as_ref()
                        .and_then(|m| m.image(&photo.file_name))
                        .map_or_default(|m| Edits::from_meta(&m));
                    if !edits.unsupported.is_empty() {
                        incomplete.fetch_add(1, Ordering::Relaxed);
                    }
                    if let Err(e) = cache.get(photo, &edits) {
                        failed.fetch_add(1, Ordering::Relaxed);
                        eprintln!("{}: {e}", photo.path.display());
                    }
                }
            });
        }
    });

    println!("thumbnails ready in {:.2?}", start.elapsed());
    println!("could not be read: {}", failed.into_inner());
    println!(
        "with edits we cannot render yet: {}",
        incomplete.into_inner()
    );
}
