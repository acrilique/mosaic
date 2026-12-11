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

/// Inis of a real library, made anonymous by `examples/sanitise.rs`, which
/// leaves every line in the form Picasa wrote it.
#[test]
fn inis_of_a_real_library_round_trip() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/library");
    assert_eq!(round_trips(fixtures), 31);
}

/// Every ini of a real library must come back out byte for byte. Needs
/// `MOSAIC_SAMPLES`, with the ini files anywhere under its `ini` folder.
#[test]
#[ignore = "needs MOSAIC_SAMPLES"]
fn real_library_round_trips() {
    let samples = std::env::var_os("MOSAIC_SAMPLES").expect("MOSAIC_SAMPLES is not set");
    let files = round_trips(std::path::PathBuf::from(samples).join("ini"));
    eprintln!("{files} ini files checked");
}

/// How many files there are under `dir`, all of which come back as read.
fn round_trips(dir: std::path::PathBuf) -> usize {
    let mut pending = vec![dir];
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
    assert!(
        different.is_empty(),
        "not reproduced exactly: {different:?}"
    );
    files
}

#[test]
fn filters_redo_and_text_are_written_like_picasa() {
    use picasa_format::{Filter, TextBlock, TextStyle};

    let mut meta = FolderMeta::parse(b"[a.jpg]\r\nstar=yes\r\n");
    let crop = Rect64::parse("199a2666e665d999").unwrap();
    let list = vec![
        Filter::crop64(crop),
        Filter::with_args("fill", [picasa_format::filters::number(0.25)]),
        Filter::flag("sepia"),
    ];
    meta.set_filters("a.jpg", &list);
    meta.set_redo("a.jpg", &[Filter::flag("bw")]);
    meta.set_text(
        "a.jpg",
        &[TextBlock {
            text: "Hola".into(),
            font: "Arial".into(),
            x: 0.5,
            y: 0.5,
            size: 0.1,
            rotation: 0.0,
            style: TextStyle::default(),
        }],
    );
    let text = String::from_utf8(meta.doc.to_bytes()).unwrap();
    assert!(text.contains(
        "filters=crop64=1,199a2666e665d999;fill=1,0.250000;sepia=1;\r\ncrop=rect64(199a2666e665d999)\r\nredo=bw=1;\r\n"
    ));
    let image = meta.image("a.jpg").unwrap();
    assert_eq!(image.filters(), list);
    assert_eq!(image.redo(), [Filter::flag("bw")]);
    assert_eq!(image.text()[0].text, "Hola");
    assert!(image.has_text());

    meta.set_filters("a.jpg", &[]);
    meta.set_redo("a.jpg", &[]);
    meta.set_text("a.jpg", &[]);
    assert_eq!(meta.doc.to_bytes(), b"[a.jpg]\r\nstar=yes\r\n");
}

#[test]
fn a_crop_only_in_its_key_outlives_other_edits() {
    use picasa_format::Filter;

    let ini = b"[a.jpg]\r\ncrop=rect64(199a2666e665d999)\r\n";
    let mut meta = FolderMeta::parse(ini);
    meta.set_filters("a.jpg", &[Filter::flag("sepia")]);
    assert!(meta.image("a.jpg").unwrap().crop().is_some());
    meta.set_filters("a.jpg", &[]);
    assert_eq!(meta.doc.to_bytes(), ini);

    // A crop from the list leaves the key when it leaves the list.
    let crop = Rect64::parse("199a2666e665d999").unwrap();
    let mut meta = FolderMeta::parse(b"[a.jpg]\r\nstar=yes\r\n");
    meta.set_filters("a.jpg", &[Filter::crop64(crop), Filter::flag("bw")]);
    meta.set_filters("a.jpg", &[Filter::flag("bw")]);
    assert_eq!(meta.image("a.jpg").unwrap().crop(), None);
}

#[test]
fn a_crop_switched_off_is_not_written_to_the_key() {
    let mut meta = FolderMeta::parse(b"[a.jpg]\r\nstar=yes\r\n");
    let on = picasa_format::filters::parse("crop64=1,199a2666e665d999;");
    let off = picasa_format::filters::parse("crop64=0,199a2666e665d999;");
    meta.set_filters("a.jpg", &off);
    assert_eq!(meta.image("a.jpg").unwrap().crop(), None);
    meta.set_filters("a.jpg", &on);
    assert!(meta.image("a.jpg").unwrap().crop().is_some());
    meta.set_filters("a.jpg", &off);
    assert_eq!(meta.image("a.jpg").unwrap().crop(), None);
}

#[test]
fn albums_are_defined_where_their_photos_are() {
    let mut meta = FolderMeta::default();
    let album = picasa_format::Album {
        token: "abc".into(),
        name: Some("Millors".into()),
        date: Some("2011-08-02T18:21:07+02:00".into()),
        description: None,
    };
    meta.set_album(&album);
    meta.set_in_album("a.jpg", "abc", true);
    meta.set_in_album("a.jpg", "abc", true);
    meta.set_in_album("b.jpg", "abc", true);
    meta.set_in_album("b.jpg", "other", true);
    assert_eq!(
        String::from_utf8(meta.doc.to_bytes()).unwrap(),
        "[.album:abc]\r\ntoken=abc\r\nname=Millors\r\ndate=2011-08-02T18:21:07+02:00\r\n\
         [a.jpg]\r\nalbums=abc\r\n[b.jpg]\r\nalbums=abc,other\r\n"
    );
    assert_eq!(meta.albums(), [album]);

    meta.set_in_album("a.jpg", "abc", false);
    assert_eq!(meta.albums().len(), 1);
    meta.remove_album("abc");
    assert_eq!(
        String::from_utf8(meta.doc.to_bytes()).unwrap(),
        "[b.jpg]\r\nalbums=other\r\n"
    );
}

#[test]
fn a_record_moves_with_what_it_refers_to() {
    let mut from = FolderMeta::parse(
        b"[Contacts2]\r\naa=Anna;;\r\nbb=Bernat;;\r\n\
          [.album:abc]\r\nname=Millors\r\ntoken=abc\r\n\
          [IMG.JPG]\r\nstar=yes\r\nalbums=abc\r\nfaces=rect64(1),aa\r\nunknown=kept\r\n",
    );
    let mut to = FolderMeta::parse(b"[new.jpg]\r\nstar=yes\r\nrotate=rotate(1)\r\n");
    let record = from.take_image("img.jpg").unwrap();
    assert!(from.image("IMG.JPG").is_none());
    to.put_image("new.jpg", record, &from);
    assert_eq!(
        String::from_utf8(to.doc.to_bytes()).unwrap(),
        "[.album:abc]\r\nname=Millors\r\ntoken=abc\r\n\
         [Contacts2]\r\naa=Anna;;\r\n\
         [new.jpg]\r\nstar=yes\r\nalbums=abc\r\nfaces=rect64(1),aa\r\nunknown=kept\r\n"
    );

    to.set_hidden("new.jpg", true);
    assert!(to.image("new.jpg").unwrap().hidden());
    to.set_hidden("new.jpg", false);
    to.set_caption("new.jpg", Some("Hola"));
    assert_eq!(to.image("new.jpg").unwrap().caption(), Some("Hola"));
}
