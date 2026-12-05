use picasa_format::folder::UNKNOWN_CONTACT;
use picasa_format::{FolderMeta, Rect64};

const SAMPLE: &[u8] = include_bytes!("fixtures/sample.picasa.ini");

#[test]
fn unmodified_file_is_written_back_identically() {
    assert_eq!(FolderMeta::parse(SAMPLE).doc.to_bytes(), SAMPLE);
}

#[test]
fn folder_level_data() {
    let meta = FolderMeta::parse(SAMPLE);
    assert_eq!(meta.name(), Some("Estiu 2011"));

    let albums = meta.albums();
    assert_eq!(albums.len(), 1);
    assert_eq!(albums[0].name.as_deref(), Some("Millors fotos"));
    assert_eq!(albums[0].token, "9c1d5a0e6b3f42d1a7c0e2f4b6d8a0c1");

    let contacts = meta.contacts();
    assert_eq!(
        contacts.get("8e62398ebda8c1a5").map(String::as_str),
        Some("Maria Simó")
    );

    let names: Vec<_> = meta.images().map(|i| i.file_name()).collect();
    assert_eq!(names, ["IMG_0001.JPG", "IMG_0002.JPG", "platja [2].jpg"]);
}

#[test]
fn image_level_data() {
    let meta = FolderMeta::parse(SAMPLE);

    // Lookup tolerates the case differences a Windows-era library can have.
    let first = meta.image("img_0001.jpg").unwrap();
    assert!(first.starred());
    assert_eq!(first.rotation(), 1);
    assert_eq!(first.album_tokens(), ["9c1d5a0e6b3f42d1a7c0e2f4b6d8a0c1"]);
    let faces = first.faces();
    assert_eq!(faces.len(), 2);
    assert_eq!(faces[0].contact_id, "8e62398ebda8c1a5");
    assert_eq!(faces[1].contact_id, UNKNOWN_CONTACT);
    assert_eq!(faces[1].rect.left, 0);

    let second = meta.image("IMG_0002.JPG").unwrap();
    assert!(!second.starred());
    assert_eq!(second.crop(), Rect64::parse("199a2666e665d999"));
    let filters = second.filters();
    assert_eq!(filters.len(), 4);
    assert_eq!(filters[0].crop(), second.crop());

    assert_eq!(
        meta.image("platja [2].jpg").unwrap().caption(),
        Some("A la platja")
    );
    assert!(meta.image("Picasa").is_none());
    assert!(meta.image("missing.jpg").is_none());
}

#[test]
fn starring_changes_only_the_star() {
    let mut meta = FolderMeta::parse(SAMPLE);
    meta.set_starred("IMG_0002.JPG", true);
    meta.set_starred("new.jpg", true);
    assert!(meta.image("IMG_0002.JPG").unwrap().starred());
    assert!(meta.image("new.jpg").unwrap().starred());

    meta.set_starred("IMG_0002.JPG", false);
    meta.set_starred("new.jpg", false);
    assert_eq!(meta.doc.to_bytes(), SAMPLE);
}

#[test]
fn rotation_round_trips_and_reuses_existing_section() {
    let mut meta = FolderMeta::parse(SAMPLE);
    // Different case than the ini: must update the existing section, not add one.
    meta.set_rotation("img_0001.jpg", 3);
    assert_eq!(meta.image("IMG_0001.JPG").unwrap().rotation(), 3);
    assert_eq!(meta.images().count(), 3);
    meta.set_rotation("img_0001.jpg", 1);
    assert_eq!(meta.doc.to_bytes(), SAMPLE);

    meta.set_rotation("fresh.jpg", 2);
    assert_eq!(meta.image("fresh.jpg").unwrap().rotation(), 2);
    meta.set_rotation("fresh.jpg", 4);
    assert_eq!(meta.doc.to_bytes(), SAMPLE);
}

#[test]
fn save_and_load() {
    let dir = std::env::temp_dir().join(format!("picasa-format-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(FolderMeta::load(&dir).unwrap().is_none());

    let mut meta = FolderMeta::parse(SAMPLE);
    meta.set_starred("IMG_0002.JPG", true);
    meta.save(&dir).unwrap();

    let loaded = FolderMeta::load(&dir).unwrap().unwrap();
    assert!(loaded.image("IMG_0002.JPG").unwrap().starred());
    assert_eq!(loaded.doc, meta.doc);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A folder made in Picasa 3.9 for this purpose: `a` rotated clockwise, `b`
/// cropped then rotated, `c` cropped, `d` starred, given text, a face and an
/// album. Picasa's own exports of these confirmed what each value means.
const REAL: &[u8] = include_bytes!("fixtures/real_test_folder.picasa.ini");

#[test]
fn real_picasa_folder() {
    let meta = FolderMeta::parse(REAL);
    assert_eq!(meta.doc.to_bytes(), REAL);

    assert_eq!(meta.image("a.jpg").unwrap().rotation(), 1);

    let b = meta.image("b.jpg").unwrap();
    assert_eq!(b.rotation(), 1);
    // Leading zeros are dropped: the top-left corner is at 0,0.
    let crop = b.crop().unwrap();
    assert_eq!(
        (crop.left, crop.top, crop.right, crop.bottom),
        (0, 0, 0x983f, 0x84cb)
    );
    assert_eq!(b.filters()[0].crop(), Some(crop));
    // On the 1779x1201 original this is what Picasa exported, before turning.
    assert_eq!(crop.to_pixels(1779, 1201), (0, 0, 1058, 623));

    let d = meta.image("d.jpg").unwrap();
    assert!(d.starred() && d.has_text());
    assert!(!b.has_text());
    assert_eq!(d.album_tokens(), ["076c4e124f7856ea3165a207549f7ba4"]);
    assert_eq!(d.faces()[0].contact_id, "c644f22653451e15");
    assert_eq!(meta.contacts()["c644f22653451e15"], "Test Person");
    assert_eq!(meta.albums()[0].name.as_deref(), Some("Test"));
    assert_eq!(meta.images().count(), 4);
}

#[test]
fn rotation_counts_seen_in_real_files() {
    for (value, turns) in [
        ("rotate(0)", 0),
        ("rotate(-1)", 3),
        ("rotate(2)", 2),
        ("junk", 0),
    ] {
        let ini = format!("[a.jpg]\r\nrotate={value}\r\n");
        let meta = FolderMeta::parse(ini.as_bytes());
        assert_eq!(meta.image("a.jpg").unwrap().rotation(), turns, "{value}");
    }
}

#[test]
fn old_contacts_section_has_no_names() {
    let meta = FolderMeta::parse(
        b"[Contacts]\r\naec0eb7d853c8a0d=someone_lh,22530c4189848370\r\n\
          [Contacts2]\r\n8e62398ebda8c1a5=Maria;;\r\n",
    );
    let contacts = meta.contacts();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts["8e62398ebda8c1a5"], "Maria");
}

/// Every ini of a real library must come back out byte for byte. Needs
/// `MOSAIC_SAMPLES`, with the ini files anywhere under its `ini` folder.
#[test]
fn real_library_round_trips() {
    let Some(samples) = std::env::var_os("MOSAIC_SAMPLES") else {
        return;
    };
    let mut pending = vec![std::path::PathBuf::from(samples).join("ini")];
    let (mut files, mut different) = (0, Vec::new());
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files += 1;
                let bytes = std::fs::read(&path).unwrap();
                if FolderMeta::parse(&bytes).doc.to_bytes() != bytes {
                    different.push(path);
                }
            }
        }
    }
    eprintln!("{files} ini files checked");
    assert!(
        different.is_empty(),
        "not reproduced exactly: {different:?}"
    );
}
