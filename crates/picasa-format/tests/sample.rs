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

    // Undoing both edits restores the original bytes, unknown keys included.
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
