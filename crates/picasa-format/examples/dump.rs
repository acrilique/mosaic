//!     cargo run -p picasa-format --example dump -- /path/to/photos
//!
//! The summary lists keys and filters without typed support: what to look at
//! when checking a real library.

use std::collections::BTreeMap;
use std::path::Path;

use picasa_format::FolderMeta;
use picasa_format::folder::{ORIGINALS_DIRS, UNKNOWN_CONTACT};

/// Keys Picasa keeps for its own bookkeeping, which we carry but never use.
const IGNORED_KEYS: [&str; 7] = [
    "backuphash",
    "moddate",
    "width",
    "height",
    "redo",
    "screensaver",
    "textactive",
];

const KNOWN_KEYS: [&str; 9] = [
    "text", "star", "hidden", "caption", "rotate", "crop", "filters", "faces", "albums",
];

#[derive(Default)]
struct Totals {
    folders: usize,
    images: usize,
    starred: usize,
    edited: usize,
    faces: usize,
    unknown_keys: BTreeMap<String, usize>,
    unknown_filters: BTreeMap<String, usize>,
}

fn main() {
    let Some(root) = std::env::args_os().nth(1) else {
        eprintln!("usage: dump <photo folder>");
        std::process::exit(2);
    };
    let mut totals = Totals::default();
    walk(Path::new(&root), &mut totals);

    println!("\n== Summary ==");
    println!("folders with Picasa data: {}", totals.folders);
    println!("images with metadata:     {}", totals.images);
    println!("starred:                  {}", totals.starred);
    println!("edited:                   {}", totals.edited);
    println!("face regions:             {}", totals.faces);
    for (label, map) in [
        ("keys", &totals.unknown_keys),
        ("filters", &totals.unknown_filters),
    ] {
        if !map.is_empty() {
            println!("{label} without typed support:");
            for (name, count) in map {
                println!("  {name} ({count})");
            }
        }
    }
}

fn walk(dir: &Path, totals: &mut Totals) {
    match FolderMeta::load(dir) {
        Ok(Some(meta)) => print_folder(dir, &meta, totals),
        Ok(None) => {}
        Err(e) => eprintln!("{}: {e}", dir.display()),
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut subdirs: Vec<_> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !ORIGINALS_DIRS.iter().any(|o| e.file_name() == *o))
        .map(|e| e.path())
        .collect();
    subdirs.sort();
    for sub in subdirs {
        walk(&sub, totals);
    }
}

fn print_folder(dir: &Path, meta: &FolderMeta, totals: &mut Totals) {
    totals.folders += 1;
    println!("\n{}", dir.display());
    if let Some(name) = meta.name() {
        println!("  shown in Picasa as: {name}");
    }
    let contacts = meta.contacts();
    let albums = meta.albums();
    for album in &albums {
        println!("  album: {}", album.name.as_deref().unwrap_or(&album.token));
    }

    for image in meta.images() {
        totals.images += 1;
        let mut notes = Vec::new();
        if image.starred() {
            totals.starred += 1;
            notes.push("starred".to_owned());
        }
        if image.rotation() != 0 {
            notes.push(format!("rotated {}°", u32::from(image.rotation()) * 90));
        }
        if let Some(caption) = image.caption() {
            notes.push(format!("caption {caption:?}"));
        }

        let filters = image.filters();
        if !filters.is_empty() {
            totals.edited += 1;
            let names: Vec<_> = filters
                .iter()
                .map(|f| {
                    if let Some(d) = f.description() {
                        d.to_owned()
                    } else {
                        *totals.unknown_filters.entry(f.name.clone()).or_default() += 1;
                        format!("?{}", f.name)
                    }
                })
                .collect();
            notes.push(format!("edits: {}", names.join(" → ")));
        }

        let faces = image.faces();
        if !faces.is_empty() {
            totals.faces += faces.len();
            let names: Vec<_> = faces
                .iter()
                .map(|f| match contacts.get(&f.contact_id) {
                    Some(name) => name.as_str(),
                    None if f.contact_id == UNKNOWN_CONTACT => "(unnamed)",
                    None => "(name stored elsewhere)",
                })
                .collect();
            notes.push(format!("faces: {}", names.join(", ")));
        }

        let in_albums: Vec<_> = image
            .album_tokens()
            .into_iter()
            .map(|t| {
                albums
                    .iter()
                    .find(|a| a.token == t)
                    .and_then(|a| a.name.as_deref())
                    .unwrap_or(t)
            })
            .collect();
        if !in_albums.is_empty() {
            notes.push(format!("in: {}", in_albums.join(", ")));
        }

        for (key, _) in image.section().iter() {
            let ignored = IGNORED_KEYS.contains(&key) || key.starts_with("IIDLIST_");
            if !ignored && !KNOWN_KEYS.contains(&key) {
                *totals.unknown_keys.entry(key.to_owned()).or_default() += 1;
            }
        }
        println!("  {}: {}", image.file_name(), notes.join("; "));
    }
}
