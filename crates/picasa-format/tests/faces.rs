//! Writing faces and the names of people, which must leave everything else
//! in the file as it was written.

use picasa_format::folder::UNKNOWN_CONTACT;
use picasa_format::{Face, FolderMeta, Rect64};

const SAMPLE: &[u8] = include_bytes!("fixtures/sample.picasa.ini");
const REAL: &[u8] = include_bytes!("fixtures/real_test_folder.picasa.ini");

fn face(rect: &str, contact_id: &str) -> Face {
    Face {
        rect: Rect64::parse(rect).unwrap(),
        contact_id: contact_id.to_owned(),
    }
}

fn text(meta: &FolderMeta) -> String {
    String::from_utf8(meta.doc.to_bytes()).unwrap()
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

/// A list with an entry this crate cannot read, an unnamed face, and a
/// rectangle written with zeros Picasa would have dropped.
const ODD: &str = "[a.jpg]\r\nstar=yes\r\n\
    faces=rect64(00a3d70a3d70a3),aa;garbage;rect64(5),ffffffffffffffff;rect64(9),bb\r\n\
    backuphash=1\r\n[Contacts2]\r\naa=Anna;anna@example.org;x\r\nbb=Bet;;\r\n";

#[test]
fn one_face_changes_and_the_others_stay_as_written() {
    let mut meta = FolderMeta::parse(ODD.as_bytes());
    let anna = face("a3d70a3d70a3", "aa");

    // Another name for the same rectangle keeps Picasa's text for it.
    let renamed = Face {
        contact_id: "cc".to_owned(),
        ..anna.clone()
    };
    assert!(meta.replace_face("A.JPG", &anna, &renamed));
    assert!(text(&meta).contains(
        "faces=rect64(00a3d70a3d70a3),cc;garbage;rect64(5),ffffffffffffffff;rect64(9),bb\r\n"
    ));
    assert!(!meta.replace_face("a.jpg", &anna, &renamed), "gone by now");

    // A new rectangle is written the way Picasa writes one.
    let moved = face("rect64(1000200030004000)", "cc");
    assert!(meta.replace_face("a.jpg", &renamed, &moved));
    assert!(text(&meta).contains(
        "faces=rect64(1000200030004000),cc;garbage;rect64(5),ffffffffffffffff;rect64(9),bb\r\n"
    ));

    assert!(meta.remove_face("a.jpg", &face("5", UNKNOWN_CONTACT)));
    assert!(!meta.remove_face("a.jpg", &face("5", UNKNOWN_CONTACT)));
    meta.add_face("a.jpg", &face("7", "dd"));
    assert_eq!(
        text(&meta),
        ODD.replace(
            "rect64(00a3d70a3d70a3),aa;garbage;rect64(5),ffffffffffffffff;rect64(9),bb",
            "rect64(1000200030004000),cc;garbage;rect64(9),bb;rect64(7),dd"
        )
    );
}

#[test]
fn the_first_and_the_last_face_of_a_photo() {
    let mut meta = FolderMeta::parse(b"[b.png]\r\nstar=yes\r\n");
    let first = face("rect64(3f845bcb59418507)", "aa");
    meta.add_face("b.png", &first);
    meta.add_face("new.jpg", &face("1", "bb"));
    assert_eq!(
        text(&meta),
        "[b.png]\r\nstar=yes\r\nfaces=rect64(3f845bcb59418507),aa\r\n\
         [new.jpg]\r\nfaces=rect64(1),bb\r\n"
    );
    // The key goes with its last face, and the section with its last key.
    assert!(meta.remove_face("b.png", &first));
    assert!(meta.remove_face("new.jpg", &face("1", "bb")));
    assert_eq!(text(&meta), "[b.png]\r\nstar=yes\r\n");

    // A list Picasa ended with a separator keeps it.
    let mut meta = FolderMeta::parse(b"[a.jpg]\nfaces=rect64(1),aa;\n");
    meta.add_face("a.jpg", &face("2", "bb"));
    assert_eq!(text(&meta), "[a.jpg]\nfaces=rect64(1),aa;rect64(2),bb\n");
    assert!(meta.remove_face("a.jpg", &face("2", "bb")));
    assert_eq!(text(&meta), "[a.jpg]\nfaces=rect64(1),aa\n");
}

#[test]
fn contact_lines_are_written_like_picasas() {
    let mut meta = FolderMeta::parse(ODD.as_bytes());
    meta.set_contact("cc", " Carme;  Roca\r\n");
    // What Picasa kept after the name stays.
    meta.set_contact("aa", "Anna Maria");
    assert!(text(&meta).ends_with(
        "[Contacts2]\r\naa=Anna Maria;anna@example.org;x\r\nbb=Bet;;\r\ncc=Carme Roca;;\r\n"
    ));
    assert_eq!(meta.contacts()["cc"], "Carme Roca");

    assert!(meta.uses_contact("aa") && !meta.uses_contact("cc"));
    assert!(meta.mentions_contact("cc") && !meta.mentions_contact("dd"));
    assert!(!meta.forget_contact("aa"), "a face still needs the name");
    assert!(meta.forget_contact("cc"));
    assert!(!meta.forget_contact("cc"));

    let mut empty = FolderMeta::default();
    empty.set_contact("c644f22653451e15", "Test Person");
    assert_eq!(
        text(&empty),
        "[Contacts2]\r\nc644f22653451e15=Test Person;;\r\n"
    );
    assert!(empty.forget_contact("c644f22653451e15"));
    assert_eq!(text(&empty), "");
}

#[test]
fn a_person_is_renamed_merged_and_removed() {
    let start = "[a.jpg]\r\nfaces=rect64(1),aa;rect64(2),bb;rect64(3),zz\r\n\
        [b.jpg]\r\nfaces=rect64(4),aa\r\nstar=yes\r\n\
        [Contacts2]\r\naa=Anna;;\r\nbb=Bet;;\r\nee=Elsewhere;;\r\n";
    let mut meta = FolderMeta::parse(start.as_bytes());

    // A face whose contact has no line here gets one.
    assert!(meta.rename_contacts(&ids(&["bb", "zz", "nowhere"]), "Elisabet"));
    assert_eq!(
        text(&meta),
        start.replace("bb=Bet;;\r\n", "bb=Elisabet;;\r\n") + "zz=Elisabet;;\r\n"
    );
    assert!(!meta.rename_contacts(&ids(&["nowhere"]), "Nobody"));

    // Both ids of Elisabet become Anna's.
    assert!(meta.merge_contacts(&ids(&["bb", "zz"]), "aa", "Anna"));
    assert_eq!(
        text(&meta),
        "[a.jpg]\r\nfaces=rect64(1),aa;rect64(2),aa;rect64(3),aa\r\n\
         [b.jpg]\r\nfaces=rect64(4),aa\r\nstar=yes\r\n\
         [Contacts2]\r\naa=Anna;;\r\nee=Elsewhere;;\r\n"
    );
    // Into a contact this folder has not heard of yet.
    assert!(meta.merge_contacts(&ids(&["aa"]), "ff", "Fina"));
    assert!(text(&meta).ends_with("[Contacts2]\r\nee=Elsewhere;;\r\nff=Fina;;\r\n"));
    assert!(!meta.merge_contacts(&ids(&["aa"]), "ff", "Fina"));

    // Removed, the person leaves faces of nobody where theirs were.
    assert!(meta.remove_contacts(&ids(&["ff"])));
    let nobody = "[a.jpg]\r\nfaces=rect64(1),ffffffffffffffff;rect64(2),ffffffffffffffff;\
         rect64(3),ffffffffffffffff\r\n\
         [b.jpg]\r\nfaces=rect64(4),ffffffffffffffff\r\nstar=yes\r\n";
    assert_eq!(
        text(&meta),
        format!("{nobody}[Contacts2]\r\nee=Elsewhere;;\r\n")
    );
    assert!(!meta.remove_contacts(&ids(&["ff"])));
    // A person only listed here is taken off the list.
    assert!(meta.remove_contacts(&ids(&["ee"])));
    assert_eq!(text(&meta), nobody);
    // Nobody is not a person who could be removed.
    assert!(!meta.remove_contacts(&ids(&[UNKNOWN_CONTACT])));
    assert_eq!(text(&meta), nobody);
}

#[test]
fn both_fixtures_come_back_byte_for_byte() {
    for (bytes, file, known) in [
        (SAMPLE, "IMG_0001.JPG", "8e62398ebda8c1a5"),
        (REAL, "d.jpg", "c644f22653451e15"),
    ] {
        let mut meta = FolderMeta::parse(bytes);
        let before = meta.image(file).unwrap().faces();
        let name = meta.contacts()[known].clone();

        // A face comes and goes, and so does a person.
        let added = face("rect64(1111222233334444)", "abc123");
        meta.add_face(file, &added);
        meta.set_contact("abc123", "Somebody New");
        assert_eq!(meta.image(file).unwrap().faces().len(), before.len() + 1);
        assert_ne!(meta.doc.to_bytes(), bytes);
        assert!(meta.remove_face(file, &added));
        assert!(meta.forget_contact("abc123"));
        assert_eq!(meta.doc.to_bytes(), bytes);

        // So does another name for the person who was there.
        assert!(meta.rename_contacts(&ids(&[known]), "Another Name"));
        assert_eq!(meta.contacts()[known], "Another Name");
        assert!(meta.rename_contacts(&ids(&[known]), &name));
        assert_eq!(meta.doc.to_bytes(), bytes);

        // And a face given to someone else and back.
        let theirs = before.iter().find(|f| f.contact_id == known).unwrap();
        let lent = Face {
            contact_id: "abc123".to_owned(),
            ..theirs.clone()
        };
        assert!(meta.replace_face(file, theirs, &lent));
        assert!(meta.replace_face(file, &lent, theirs));
        assert_eq!(meta.doc.to_bytes(), bytes);
        assert_eq!(FolderMeta::parse(&meta.doc.to_bytes()), meta);
    }
}

#[test]
fn a_face_that_loses_its_name_keeps_its_rectangle() {
    // Written with zeros Picasa would have dropped, which must survive.
    let start = "[a.jpg]\r\nfaces=rect64(00a3d70a3d70a3),aa;garbage;rect64(9),bb\r\n\
        [Contacts2]\r\naa=Anna;;\r\nbb=Bet;;\r\n";
    let mut meta = FolderMeta::parse(start.as_bytes());
    let anna = face("a3d70a3d70a3", "aa");
    let nobody = face("a3d70a3d70a3", UNKNOWN_CONTACT);

    assert!(meta.unname_face("a.jpg", &anna));
    assert!(meta.forget_contact("aa"));
    assert_eq!(
        text(&meta),
        "[a.jpg]\r\nfaces=rect64(00a3d70a3d70a3),ffffffffffffffff;garbage;rect64(9),bb\r\n\
         [Contacts2]\r\nbb=Bet;;\r\n"
    );
    assert_eq!(meta.image("a.jpg").unwrap().faces()[0], nobody);
    // It has no name to lose a second time.
    assert!(!meta.unname_face("a.jpg", &nobody));
    assert!(!meta.unname_face("a.jpg", &anna));

    // Named again, the entry is what it was. The name's line is a new one.
    assert!(meta.replace_face("a.jpg", &nobody, &anna));
    meta.set_contact("aa", "Anna");
    assert_eq!(
        text(&meta),
        start.replace("aa=Anna;;\r\nbb=Bet;;\r\n", "bb=Bet;;\r\naa=Anna;;\r\n")
    );
}

#[test]
fn removing_the_person_of_the_real_folder_leaves_their_face_unnamed() {
    let mut meta = FolderMeta::parse(REAL);
    assert!(meta.remove_contacts(&ids(&["c644f22653451e15"])));
    let expected = String::from_utf8(REAL.to_vec())
        .unwrap()
        .replace(
            "faces=rect64(54c2509264026ba4),c644f22653451e15\r\n",
            "faces=rect64(54c2509264026ba4),ffffffffffffffff\r\n",
        )
        .replace("[Contacts2]\r\nc644f22653451e15=Test Person;;\r\n", "");
    assert_eq!(text(&meta), expected);
}
