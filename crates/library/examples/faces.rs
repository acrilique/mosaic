//!     cargo run --release -p mosaic-library --example faces -- [options] <photo or folder>...
//!
//! Prints the faces found in each photo and, beside those the folder's ini
//! has for it, how far the two agree. Nothing is written anywhere.
//!
//!     --input N       the longer side of what the network is shown (640)
//!     --threshold T   the least score (0.6)
//!     --smallest P    the least width of a face, in pixels of the input (7)
//!     --workers N     with --seconds: how many photos are looked at at once
//!     --seconds S     goes round the photos for this long and says how many
//!                     it got through, the way the app's scan would: finding
//!                     the faces and working out what each looks like
//!     --find-only     with --seconds: only finds the faces

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use mosaic_library::detect::{self, Detector};
use mosaic_library::{faces, recognise, scan};
use picasa_format::FolderMeta;

fn main() {
    let mut input = detect::INPUT;
    let mut threshold = detect::THRESHOLD;
    let mut smallest = detect::SMALLEST;
    let mut workers = 1;
    let mut seconds = None;
    let mut find_only = false;
    let mut photos: Vec<PathBuf> = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let mut number = |what: &str| -> f32 {
            let value = args.next().and_then(|v| v.to_str()?.parse().ok());
            value.unwrap_or_else(|| {
                eprintln!("{what} needs a number");
                std::process::exit(2);
            })
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "small counts typed by hand"
        )]
        match arg.to_str() {
            Some("--input") => input = number("--input") as u32,
            Some("--threshold") => threshold = number("--threshold"),
            Some("--smallest") => smallest = number("--smallest"),
            Some("--workers") => workers = number("--workers") as usize,
            Some("--seconds") => seconds = Some(number("--seconds")),
            Some("--find-only") => find_only = true,
            _ => {
                let path = PathBuf::from(arg);
                if path.is_dir() {
                    let folders = scan(&path);
                    photos.extend(
                        folders
                            .iter()
                            .flat_map(|f| &f.photos)
                            .map(|p| p.path.clone()),
                    );
                } else {
                    photos.push(path);
                }
            }
        }
    }
    if photos.is_empty() {
        eprintln!("usage: faces [options] <photo or folder>...");
        std::process::exit(2);
    }
    let start = Instant::now();
    let detector = Detector::new().expect("the network");
    println!("network read in {:.1?}", start.elapsed());

    if let Some(seconds) = seconds {
        throughput(&detector, &photos, workers.max(1), seconds, find_only);
        return;
    }
    for photo in &photos {
        let name = photo.file_name().unwrap_or_default().to_string_lossy();
        let start = Instant::now();
        let loaded = std::fs::read(photo)
            .map_err(|e| e.to_string())
            .and_then(|bytes| detect::load_small(&bytes, input).map_err(|e| e.to_string()));
        let (picture, orientation) = match loaded {
            Ok(loaded) => loaded,
            Err(e) => {
                println!("{name}: {e}");
                continue;
            }
        };
        let read = start.elapsed();
        let start = Instant::now();
        let found = match detector.detect_at(&picture, input, threshold, smallest) {
            Ok(found) => found,
            Err(e) => {
                println!("{name}: {e}");
                continue;
            }
        };
        println!(
            "{name}: {} faces (read and shrunk to {}x{} in {read:.0?}, looked at in {:.0?})",
            found.len(),
            picture.width(),
            picture.height(),
            start.elapsed()
        );
        #[expect(clippy::cast_precision_loss, reason = "sizes of a small picture")]
        for face in &found {
            let [left, top, right, bottom] = face.rect;
            println!(
                "    {:.3} at {left:.3} {top:.3} to {right:.3} {bottom:.3}, {:.0} by {:.0} pixels of the input",
                face.score,
                (right - left) * picture.width() as f32,
                (bottom - top) * picture.height() as f32,
            );
        }
        compare(photo, orientation, &found);
    }
}

/// For each face the ini has for the photo: the found face nearest to
/// it, and how the two rectangles differ.
fn compare(photo: &Path, orientation: u8, found: &[detect::Detection]) {
    let Some(dir) = photo.parent() else {
        return;
    };
    let Ok(Some(meta)) = FolderMeta::load(dir) else {
        return;
    };
    let name = photo.file_name().unwrap_or_default().to_string_lossy();
    let Some(image) = meta.image(&name) else {
        return;
    };
    for face in image.faces() {
        let theirs = faces::upright(orientation, face.rect);
        // As found, and as it is shown and written: grown to the head.
        let best = found
            .iter()
            .map(|d| (faces::overlap(theirs, d.rect), d))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        let size = |r: [f32; 4]| (r[2] - r[0], r[3] - r[1]);
        let middle = |r: [f32; 4]| (f32::midpoint(r[0], r[2]), f32::midpoint(r[1], r[3]));
        let (width, height) = size(theirs);
        match best {
            Some((overlap, ours)) if overlap > 0.0 => {
                let (our_width, our_height) = size(ours.rect);
                let ((x, y), (our_x, our_y)) = (middle(theirs), middle(ours.rect));
                println!(
                    "    the ini's face {width:.3} by {height:.3}: found with overlap {overlap:.2}; \
                     ours is {:.3} as wide and {:.3} as tall, its middle {:+.3} of its width \
                     across and {:+.3} of its height down from theirs",
                    our_width / width,
                    our_height / height,
                    (our_x - x) / our_width,
                    (our_y - y) / our_height,
                );
                let head = faces::head(ours.rect);
                let (head_width, head_height) = size(head);
                let (head_x, head_y) = middle(head);
                println!(
                    "        grown to the head: overlap {:.2}, same face: {}; {:.3} as wide and \
                     {:.3} as tall, its middle {:+.3} of its width across and {:+.3} of its \
                     height down from theirs",
                    faces::overlap(theirs, head),
                    faces::same_face(face.rect, ours.stored_rect(orientation)),
                    head_width / width,
                    head_height / height,
                    (head_x - x) / head_width,
                    (head_y - y) / head_height,
                );
            }
            _ => println!("    the ini's face {width:.3} by {height:.3}: not found"),
        }
    }
}

fn throughput(
    detector: &Detector,
    photos: &[PathBuf],
    workers: usize,
    seconds: f32,
    find_only: bool,
) {
    if !find_only {
        // Read before the clock starts, as the first one was.
        let start = Instant::now();
        recognise::Recogniser::shared().expect("the network");
        println!("second network read in {:.1?}", start.elapsed());
    }
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let faces = AtomicUsize::new(0);
    let described = AtomicUsize::new(0);
    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while start.elapsed().as_secs_f32() < seconds {
                    let photo = &photos[next.fetch_add(1, Ordering::Relaxed) % photos.len()];
                    if find_only {
                        if let Ok(scanned) = detector.scan(photo) {
                            faces.fetch_add(scanned.faces.len(), Ordering::Relaxed);
                        }
                    } else if let Ok(looked) = recognise::look(photo, None) {
                        faces.fetch_add(looked.scanned.faces.len(), Ordering::Relaxed);
                        let told = looked.embeddings.iter().flatten().count();
                        described.fetch_add(told, Ordering::Relaxed);
                    }
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    let elapsed = start.elapsed().as_secs_f32();
    let done = done.into_inner();
    let (faces, described) = (faces.into_inner(), described.into_inner());
    #[expect(clippy::cast_precision_loss, reason = "rates, for reading")]
    let (rate, face_rate) = (done as f32 / elapsed, described as f32 / elapsed);
    println!(
        "{workers} at once: {done} photos and {faces} faces in {elapsed:.1} s, {rate:.1} photos a second"
    );
    if !find_only {
        println!("    {described} of the faces described, {face_rate:.1} a second");
    }
}
