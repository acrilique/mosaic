//! The index, the watcher, and moving photos about on disk.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use image::RgbImage;
use mosaic_library::scan::{Known, read_embedded, scan_with};
use mosaic_library::{files, index, metadata, scan, watch};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("mosaic-organise-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn photo(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    RgbImage::new(8, 6).save(path).unwrap();
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn the_index_brings_back_what_a_scan_found() {
    let tmp = TempDir::new("index");
    let root = tmp.0.join("photos");
    photo(&root.join("a/one.jpg"));
    photo(&root.join("a/two.jpg"));
    photo(&root.join("a/.picasaoriginals/one.jpg"));
    photo(&root.join("b/c/three.png"));
    std::fs::write(
        root.join("a/.picasa.ini"),
        "[Picasa]\r\nname=Primera\r\n[one.jpg]\r\nstar=yes\r\n",
    )
    .unwrap();
    metadata::write(&root.join("a/two.jpg"), Some("Hola"), &["estiu".to_owned()]).unwrap();

    let mut folders = scan(&root);
    assert!(folders[0].photos.iter().all(|p| p.embedded.is_none()));
    for folder in &mut folders {
        let paths: Vec<PathBuf> = folder.photos.iter().map(|p| p.path.clone()).collect();
        for (photo, embedded) in folder.photos.iter_mut().zip(read_embedded(&paths)) {
            photo.embedded = embedded;
        }
    }
    let two = folders[0].photos[1].embedded.as_ref().unwrap();
    assert_eq!(two.caption.as_deref(), Some("Hola"));
    assert_eq!(two.tags, ["estiu"]);

    let file = tmp.0.join("cache/index.bin");
    index::save(&file, &folders).unwrap();
    let loaded = index::load(&file);
    assert_eq!(loaded, folders);

    // A scan that knows the index reads nothing again, and so keeps what
    // the photos say; a photo that changed is forgotten.
    let known: Known = loaded.into_iter().map(|f| (f.path.clone(), f)).collect();
    assert_eq!(scan_with(&root, &known, &[]), folders);
    metadata::write(&root.join("a/two.jpg"), Some("Adéu"), &[]).unwrap();
    let again = scan_with(&root, &known, &[root.join("b")]);
    assert_eq!(again.len(), 1);
    assert!(again[0].photos[0].embedded.is_some());
    assert!(again[0].photos[1].embedded.is_none());

    // Damage is an empty index, not an error.
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() - 3]).unwrap();
    assert_eq!(index::load(&file), []);
    assert_eq!(index::load(&tmp.0.join("missing")), []);
}

#[test]
fn photos_are_renamed_and_moved_with_their_records() {
    let tmp = TempDir::new("files");
    let (a, b) = (tmp.0.join("a"), tmp.0.join("b"));
    photo(&a.join("one.jpg"));
    photo(&a.join("two.jpg"));
    photo(&a.join(".picasaoriginals/one.jpg"));
    std::fs::write(
        a.join(".picasa.ini"),
        "[Contacts2]\r\naa=Anna;;\r\n[.album:abc]\r\nname=Millors\r\ntoken=abc\r\n\
         [ONE.JPG]\r\nstar=yes\r\nalbums=abc\r\nfaces=rect64(1),aa\r\n[two.jpg]\r\nstar=yes\r\n",
    )
    .unwrap();
    std::fs::write(
        a.join(".picasaoriginals/.picasa.ini"),
        "[one.jpg]\r\nfilters=bw=1;\r\n",
    )
    .unwrap();

    files::rename(&a, "one.jpg", "platja.jpg").unwrap();
    assert!(a.join("platja.jpg").is_file() && !a.join("one.jpg").exists());
    assert!(a.join(".picasaoriginals/platja.jpg").is_file());
    assert!(read(&a.join(".picasa.ini")).contains("[platja.jpg]\r\nstar=yes\r\nalbums=abc\r\n"));
    assert_eq!(
        read(&a.join(".picasaoriginals/.picasa.ini")),
        "[platja.jpg]\r\nfilters=bw=1;\r\n"
    );
    // Never over another photo.
    let clash = files::rename(&a, "two.jpg", "platja.jpg").unwrap_err();
    assert_eq!(clash.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(a.join("two.jpg").is_file());
    // Nor beside one whose name differs only in case, whose record and
    // original it would share.
    let clash = files::rename(&a, "two.jpg", "PLATJA.jpg").unwrap_err();
    assert_eq!(clash.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(a.join("two.jpg").is_file());
    assert!(read(&a.join(".picasa.ini")).contains("[platja.jpg]\r\nstar=yes"));
    // A change of case alone is still a rename.
    files::rename(&a, "two.jpg", "Two.jpg").unwrap();
    files::rename(&a, "Two.jpg", "two.jpg").unwrap();

    files::move_to(&a, "platja.jpg", &b).unwrap();
    assert!(b.join("platja.jpg").is_file() && !a.join("platja.jpg").exists());
    assert!(b.join(".picasaoriginals/platja.jpg").is_file());
    assert!(!a.join(".picasaoriginals").exists());
    assert_eq!(
        read(&a.join(".picasa.ini")),
        "[Contacts2]\r\naa=Anna;;\r\n[.album:abc]\r\nname=Millors\r\ntoken=abc\r\n\
         [two.jpg]\r\nstar=yes\r\n"
    );
    assert_eq!(
        read(&b.join(".picasa.ini")),
        "[.album:abc]\r\nname=Millors\r\ntoken=abc\r\n[Contacts2]\r\naa=Anna;;\r\n\
         [platja.jpg]\r\nstar=yes\r\nalbums=abc\r\nfaces=rect64(1),aa\r\n"
    );
    assert_eq!(
        read(&b.join(".picasaoriginals/.picasa.ini")),
        "[platja.jpg]\r\nfilters=bw=1;\r\n"
    );

    assert_eq!(files::batch_name("Estiu", &[], 0, "jpg"), "Estiu.jpg");
    assert_eq!(files::batch_name("Estiu", &[], 2, "JPG"), "Estiu-2.JPG");
    let extras = ["2011-07-01".to_owned(), "640x480".to_owned()];
    assert_eq!(
        files::batch_name("Estiu", &extras, 1, ""),
        "Estiu_2011-07-01_640x480-1"
    );
}

#[test]
fn deleting_sends_the_photo_and_its_original_to_the_trash() {
    let tmp = TempDir::new("delete");
    let a = tmp.0.join("a");
    photo(&a.join("one.jpg"));
    photo(&a.join(".picasaoriginals/one.jpg"));
    std::fs::write(a.join(".picasa.ini"), "[one.jpg]\r\nstar=yes\r\n").unwrap();
    if let Err(e) = files::delete(&a, "one.jpg") {
        // Some build machines have nowhere to put a trash.
        eprintln!("no trash here: {e}");
        return;
    }
    assert!(!a.join("one.jpg").exists());
    assert!(!a.join(".picasaoriginals").exists());
    assert!(!a.join(".picasa.ini").exists());
    purge_trashed(&tmp.0);
}

/// Takes what a test deleted back out of the trash.
fn purge_trashed(under: &Path) {
    #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
    {
        let ours: Vec<_> = trash::os_limited::list()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.original_parent.starts_with(under))
            .collect();
        let _ = trash::os_limited::purge_all(ours);
    }
    let _ = under;
}

#[test]
fn the_watcher_reports_the_folders_that_change() {
    let tmp = TempDir::new("watch");
    let root = tmp.0.join("photos");
    photo(&root.join("a/one.jpg"));
    let (sender, receiver) = mpsc::channel();
    let _watcher = watch::watch(std::slice::from_ref(&root), move |dir| {
        let _ = sender.send(dir);
    })
    .unwrap();

    let wait_for = |wanted: &Path| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match receiver.recv_timeout(left) {
                Ok(dir) if dir == wanted => return,
                Ok(_) => {}
                Err(e) => panic!("no word of a change in {}: {e}", wanted.display()),
            }
        }
    };
    photo(&root.join("a/two.jpg"));
    wait_for(&root.join("a"));
    photo(&root.join("new/three.jpg"));
    wait_for(&root);
    std::fs::write(root.join("a/.picasa.ini"), "[one.jpg]\r\nstar=yes\r\n").unwrap();
    wait_for(&root.join("a"));
}
