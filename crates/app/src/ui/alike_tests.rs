//! Faces that look alike: the groups under "Unnamed", naming a group,
//! and the suggestions that are confirmed or refused. On real
//! photographs of the same people (their sources are in
//! `crates/library/tests/fixtures/faces/SOURCES.txt`): five people
//! talking, and two portraits of the second of them from the left.

use std::path::{Path, PathBuf};

use gpui_kit::test::TestWindowExt as _;
use mosaic_library::FaceCache;
use mosaic_library::detect::Detector;
use mosaic_library::likeness::Thresholds;
use mosaic_library::scan::{Photo, Stamp};
use picasa_format::Rect64;

use super::MosaicApp;
use super::tests::{Fixture, build_library, show};
use crate::model::tests::temp_dir;
use crate::model::{Key, Row};

const HANNOVER: &str = "2016 Hannover";
const WASHINGTON: &str = "2012 Washington";
const FLORIDA: &str = "2010 Florida";
/// Where the photos with faces are, by name.
const PHOTOS: [(&str, &str); 4] = [
    (HANNOVER, "heads.jpg"),
    (HANNOVER, "portrait.jpg"),
    (WASHINGTON, "second.jpg"),
    (FLORIDA, "third.jpg"),
];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../library/tests/fixtures/faces")
        .join(name)
}

/// The usual library and three folders of real photographs.
fn library_alike(name: &str) -> PathBuf {
    let dir = temp_dir(name);
    build_library(&dir.join("photos"));
    for (folder, file) in PHOTOS {
        let folder = dir.join("photos").join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(fixture(file), folder.join(file)).unwrap();
    }
    dir
}

/// The ini of a folder of the library of a test.
fn library_ini(folder: &str, name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mosaic-app-{name}-{}", std::process::id()));
    dir.join("photos").join(folder).join(".picasa.ini")
}

/// The rectangles the ini would have for the faces of a photo, from the
/// left of the picture to the right.
fn found_in(photo: &Path) -> Vec<Rect64> {
    let scanned = Detector::shared().unwrap().scan(photo).unwrap();
    let mut rects: Vec<Rect64> = scanned
        .faces
        .iter()
        .map(|face| face.stored_rect(scanned.orientation))
        .collect();
    rects.sort_by_key(|rect| rect.left);
    rects
}

impl Fixture {
    fn alike(name: &str) -> Self {
        let mut fx = Self::start(library_alike(name));
        fx.compared();
        fx
    }

    /// Everything known of the faces has been compared, behind the
    /// window and without the app being busy with it.
    fn compared(&mut self) {
        assert!(self.read(|view| view.alike.settled() && !view.busy));
    }

    fn path_of(&self, folder: &str, file: &str) -> PathBuf {
        self.dir.join("photos").join(folder).join(file)
    }

    /// The person all five photographs have: the second from the left
    /// of the five.
    fn second_of_five(&self) -> Rect64 {
        found_in(&self.path_of(HANNOVER, "heads.jpg"))[1]
    }

    /// The faces shown together under "Unnamed", each by the name of
    /// its photo: the groups of several, then how many are on their own.
    fn groups(&mut self) -> (Vec<Vec<String>>, usize) {
        self.read(|view| {
            let library = &view.library;
            let names = |group: &crate::model::FaceGroup| -> Vec<String> {
                let faces = group.faces.iter();
                faces
                    .map(|face| library.photo(face.photo).file_name.clone())
                    .collect()
            };
            let groups = &library.face_groups;
            let several = groups.iter().filter(|group| group.faces.len() > 1);
            let alone = groups.iter().filter(|group| group.faces.len() == 1);
            (several.map(names).collect(), alone.count())
        })
    }

    /// The photos of the faces asked about for a person.
    fn asked(&mut self, person: &str) -> Vec<String> {
        let person = person.to_owned();
        self.read(move |view| {
            let faces = view.library.suggested(&person).iter();
            faces
                .map(|face| view.library.photo(face.photo).file_name.clone())
                .collect()
        })
    }

    /// The kinds of rows shown under a title, after its heading.
    fn rows_under(&mut self, title: &str) -> Vec<&'static str> {
        let title = title.to_owned();
        self.read(move |view| {
            let collections = view.library.collections.iter();
            let Some(collection) = collections.into_iter().position(|c| c.title == title) else {
                return Vec::new();
            };
            let rows = view
                .rows
                .iter()
                .filter(|row| row.collection() == collection);
            rows.filter_map(|row| match row {
                Row::Header(_) => None,
                Row::Thumbs { .. } => Some("photos"),
                Row::Group { .. } => Some("group"),
                Row::Faces { .. } => Some("faces"),
                Row::Loners { .. } => Some("loners"),
                Row::Asked(_) => Some("asked"),
                Row::Suggestions { .. } => Some("suggestions"),
            })
            .collect()
        })
    }

    /// Where a face is among those shown under "Unnamed": the number
    /// its picture and its buttons go by. `rect` tells the faces of one
    /// photo apart.
    fn at(&mut self, file: &str, rect: Option<Rect64>) -> usize {
        self.place(file, rect, false)
    }

    /// Likewise among the faces asked about under a person.
    fn asked_at(&mut self, file: &str, rect: Option<Rect64>) -> usize {
        self.place(file, rect, true)
    }

    fn place(&mut self, file: &str, rect: Option<Rect64>, asked: bool) -> usize {
        let file = file.to_owned();
        let found = self.read(move |view| {
            let library = &view.library;
            let is = |face: &crate::model::ShownFace| {
                library.photo(face.photo).file_name == file && rect.is_none_or(|r| r == face.rect)
            };
            view.rows.iter().enumerate().find_map(|(row, shown)| {
                let column = match *shown {
                    Row::Faces {
                        group, start, end, ..
                    } if !asked => library.face_groups[group].faces[start..end]
                        .iter()
                        .position(is),
                    Row::Loners { start, end, .. } if !asked => library.face_groups[start..end]
                        .iter()
                        .position(|group| is(&group.faces[0])),
                    Row::Suggestions {
                        collection,
                        start,
                        end,
                    } if asked => match &library.collections[collection].key {
                        Key::Person(name) => {
                            library.suggested(name)[start..end].iter().position(is)
                        }
                        _ => None,
                    },
                    _ => None,
                };
                Some(row * 1000 + column?)
            })
        });
        found.expect("the face is shown")
    }

    /// The row of the field a group of several is named in.
    fn group_row(&mut self) -> usize {
        let row = self.read(|view| {
            let rows = view.rows.iter();
            rows.into_iter()
                .position(|row| matches!(row, Row::Group { .. }))
        });
        row.expect("a group")
    }

    fn type_into(&mut self, field: (&'static str, usize), text: &str) {
        self.act(|window, cx| window.click(field, cx));
        self.act(|window, cx| window.input(text, cx));
    }

    fn refused_file(&self) -> String {
        std::fs::read_to_string(self.dir.join("state/refused-faces.txt")).unwrap_or_default()
    }

    fn contact(&mut self, name: &str) -> String {
        let name = name.to_owned();
        let ids = self.read(move |view| view.library.contacts_of(&name));
        let [id] = ids.as_slice() else {
            panic!("one id: {ids:?}");
        };
        id.clone()
    }

    fn has(&mut self, id: (&'static str, usize)) -> bool {
        let mut found = false;
        self.act(|window, _| found = window.try_find(id).is_some());
        found
    }

    fn has_button(&mut self, id: &'static str) -> bool {
        let mut found = false;
        self.act(|window, _| found = window.try_find(id).is_some());
        found
    }

    /// Takes two of the three faces of one person out of their group
    /// and names the third "Pau": the two are then asked about.
    fn name_one_portrait(&mut self) {
        show(self, "Unnamed");
        let rect = self.second_of_five();
        for file in ["heads.jpg", "third.jpg"] {
            let at = self.at(file, (file == "heads.jpg").then_some(rect));
            self.act(|window, cx| window.click(("face-out", at), cx));
        }
        self.compared();
        let at = self.at("second.jpg", None);
        self.type_into(("loner-name", at), "Pau");
        self.act(|window, cx| window.press("enter", cx));
        self.compared();
        assert_eq!(self.asked("Pau"), ["heads.jpg", "third.jpg"]);
    }

    /// The photos of the faces laid out on Pau's page to be asked
    /// about, and what the button that confirms them all says.
    fn laid_out(&mut self) -> (Vec<String>, String) {
        self.read(|view| {
            let shown = view.library.asked_shown("Pau", view.layout.0);
            let names = shown.iter();
            let names = names.map(|face| view.library.photo(face.photo).file_name.clone());
            (names.collect::<Vec<_>>(), view.confirm_label("Pau"))
        })
    }

    /// Where Pau is among the collections.
    fn pau(&mut self) -> usize {
        self.read(|view| {
            let pau = Key::Person("Pau".to_owned());
            view.library.position(&pau).unwrap()
        })
    }

    /// Takes the second of the five out of the group it is shown in,
    /// and names what is left of the group.
    fn name_the_portraits(&mut self, name: &str) {
        show(self, "Unnamed");
        let rect = self.second_of_five();
        let at = self.at("heads.jpg", Some(rect));
        self.act(|window, cx| window.click(("face-out", at), cx));
        self.compared();
        assert_eq!(
            self.groups(),
            (
                vec![vec!["third.jpg".to_owned(), "second.jpg".to_owned()]],
                6
            )
        );
        let row = self.group_row();
        self.type_into(("group-name", row), name);
        self.act(|window, cx| window.press("enter", cx));
        assert_eq!(self.error(), None);
        self.compared();
    }
}

#[test]
fn unnamed_faces_are_shown_in_groups_and_named_together() {
    let mut fx = Fixture::alike("ui-alike-groups");
    // Eight faces in four photos of three folders. Three of them are of
    // one person and shown together; the others each on their own.
    let all = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        fx.groups(),
        (vec![all(&["third.jpg", "second.jpg", "heads.jpg"])], 5)
    );
    assert_eq!(fx.rows_under("Unnamed"), ["group", "faces", "loners"]);
    // Nothing of it is written where Picasa would read it.
    for (folder, _) in PHOTOS {
        assert_eq!(fx.ini(folder), "");
    }
    show(&mut fx, "Unnamed");
    // The one of the five in the group is the second from the left.
    let rect = fx.second_of_five();
    let in_group = fx.at("heads.jpg", Some(rect));
    assert_eq!(in_group % 1000, 2);
    // Each face has a picture of its own, made behind the window and
    // kept beside the thumbnails.
    let pictures = fx.read(|view| {
        let faces = view.library.face_groups.iter().flat_map(|g| &g.faces);
        let files = faces.map(|face| {
            let photo = view.library.photo(face.photo);
            let turns = view.library.info(face.photo).edits.rotation;
            let cache = mosaic_library::ThumbCache::new(
                view.index_file.with_file_name("thumbnails"),
                crate::images::THUMB_PIXELS,
            );
            cache.face_path_for(photo, face.rect, turns)
        });
        files.collect::<Vec<_>>()
    });
    assert_eq!(pictures.len(), 8);
    for picture in &pictures {
        let face = image::open(picture).expect("a picture of the face");
        assert_eq!((face.width(), face.height()), (160, 160));
    }
    fx.shot("70-unnamed-groups");

    // A double click on a face opens its photo.
    fx.act(|window, cx| window.double_click(("face", in_group), cx));
    let open = fx.read(|view| {
        let viewer = view.viewer.as_ref().expect("a photo is open");
        (
            viewer.key.clone(),
            view.library.photo(viewer.id).file_name.clone(),
        )
    });
    assert_eq!(open, (Key::Unnamed, "heads.jpg".to_owned()));
    fx.act(|window, cx| window.press("escape", cx));

    // One name for the group: each face goes to the ini of its own
    // folder, as Picasa has one, under one new contact.
    // A photo clicked earlier is what Enter opens outside a field.
    let row = show(&mut fx, HANNOVER);
    fx.act(|window, cx| window.click(("thumb", row * 1000), cx));
    show(&mut fx, "Unnamed");
    let row = fx.group_row();
    fx.type_into(("group-name", row), "Barack");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.error(), None);
    assert!(fx.read(|view| view.viewer.is_none()));
    let id = fx.contact("Barack");
    let third = found_in(&fx.path_of(FLORIDA, "third.jpg"))[0];
    let second = found_in(&fx.path_of(WASHINGTON, "second.jpg"))[0];
    let contact = format!("[Contacts2]\r\n{id}=Barack;;\r\n");
    assert_eq!(
        fx.ini(FLORIDA),
        format!("[third.jpg]\r\nfaces={third},{id}\r\n{contact}")
    );
    assert_eq!(
        fx.ini(WASHINGTON),
        format!("[second.jpg]\r\nfaces={second},{id}\r\n{contact}")
    );
    assert_eq!(
        fx.ini(HANNOVER),
        format!("[heads.jpg]\r\nfaces={rect},{id}\r\n{contact}")
    );
    assert!(fx.people().contains(&("Barack".to_owned(), 3)));
    // What is left is nobody's yet, and nobody is asked about it: the
    // others of the five are other people.
    fx.compared();
    assert_eq!(fx.groups(), (Vec::new(), 5));
    assert_eq!(fx.rows_under("Unnamed"), ["loners"]);
    assert_eq!(fx.asked("Barack"), [] as [&str; 0]);
    assert_eq!(fx.rows_under("Barack"), ["photos"]);

    // A face on its own has a field of its own, and the X ignores it.
    show(&mut fx, "Unnamed");
    let portrait = fx.at("portrait.jpg", None);
    fx.type_into(("loner-name", portrait), "Angela");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.error(), None);
    assert!(fx.people().contains(&("Angela".to_owned(), 1)));
    let angela = fx.contact("Angela");
    assert!(
        fx.section(HANNOVER, "portrait.jpg")
            .ends_with(&format!(",{angela}\r\n"))
    );
    let leftmost = found_in(&fx.path_of(HANNOVER, "heads.jpg"))[0];
    let at = fx.at("heads.jpg", Some(leftmost));
    fx.act(|window, cx| window.click(("face-ignore", at), cx));
    let path = fx.path_of(HANNOVER, "heads.jpg");
    assert_eq!(
        fx.ignored_file(),
        format!("{}\t{}\n", leftmost.to_hex(), path.display())
    );
    assert_eq!(fx.groups(), (Vec::new(), 3));
    fx.shot("71-unnamed-after-naming");

    // The next start has it all from the files, and compares again.
    let mut fx = fx.restart();
    fx.compared();
    assert_eq!(fx.groups(), (Vec::new(), 3));
    assert!(fx.people().contains(&("Barack".to_owned(), 3)));
}

#[test]
fn faces_are_picked_like_photos_and_ignored_together() {
    // One face is in the ini, as one of nobody.
    let dir = library_alike("ui-alike-ignored");
    let third = found_in(&dir.join("photos").join(FLORIDA).join("third.jpg"))[0];
    let ini = library_ini(FLORIDA, "ui-alike-ignored");
    let nobody = format!("[third.jpg]\r\nfaces={third},ffffffffffffffff\r\n");
    std::fs::write(ini, nobody).unwrap();
    let mut fx = Fixture::start(dir);
    fx.compared();
    let picked = |fx: &mut Fixture| fx.read(|view| view.alike.picked.len());
    let shift = gpui_kit::Modifiers {
        shift: true,
        ..Default::default()
    };

    // A photo selected before is no longer what Delete is about.
    let thumb = fx.thumb(HANNOVER, 0);
    fx.act(|window, cx| window.click(thumb, cx));
    show(&mut fx, "Unnamed");
    let first = fx.at("third.jpg", None);
    let last = fx.at("portrait.jpg", None);
    fx.act(|window, cx| window.click(("face", first), cx));
    assert_eq!(picked(&mut fx), 1);
    assert!(fx.read(|view| view.selected.is_empty()));
    fx.act(|window, cx| {
        let more = gpui_kit::Modifiers::secondary_key(cx);
        window.click_with_modifiers(("face", last), more, cx);
    });
    assert_eq!(picked(&mut fx), 2);
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(picked(&mut fx), 0);
    assert!(!fx.has_button("ignore-picked"));

    // A range goes across the groups, and all is all.
    fx.act(|window, cx| window.click(("face", first), cx));
    fx.act(|window, cx| window.click_with_modifiers(("face", first + 2), shift, cx));
    assert_eq!(picked(&mut fx), 3);
    fx.act(|window, cx| window.click_with_modifiers(("face", last), shift, cx));
    assert!(picked(&mut fx) > 3);
    fx.act(|window, cx| window.press("secondary-a", cx));
    assert_eq!(picked(&mut fx), 8);
    fx.shot("76-picked-faces");

    // Delete in a field is the field's.
    fx.type_into(("loner-name", last), "A");
    fx.act(|window, cx| window.press("delete", cx));
    assert!(!fx.asks());
    assert!(fx.read(|view| view.viewer.is_none()));
    fx.act(|window, cx| window.press("backspace", cx));

    // Nothing is ignored before the answer.
    let row = fx.group_row();
    fx.act(|window, cx| window.click(("group-ignore", row), cx));
    assert!(fx.asks());
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    assert_eq!(fx.ignored_file(), "");
    fx.act(|window, cx| window.click(("group-ignore", row), cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    fx.compared();
    assert_eq!(fx.groups(), (Vec::new(), 5));
    // The ini let go of the one it had, which can still be had back.
    assert!(!fx.ini(FLORIDA).contains("faces="));
    assert!(
        fx.ignored_file()
            .contains(&format!("{}+ini\t", third.to_hex()))
    );
    // Those that went are no longer picked; the others still are.
    assert_eq!(picked(&mut fx), 5);

    // The key and the button are about the faces, not a photo.
    show(&mut fx, "Unnamed");
    let at = fx.at("portrait.jpg", None);
    fx.act(|window, cx| window.click(("face", at), cx));
    fx.act(|window, cx| window.press("delete", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert!(fx.path_of(HANNOVER, "portrait.jpg").exists());
    fx.compared();
    assert_eq!(fx.groups(), (Vec::new(), 4));
    show(&mut fx, "Unnamed");
    let at = fx.at("heads.jpg", None);
    fx.act(|window, cx| window.click(("face", at), cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.click("ignore-picked", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.groups(), (Vec::new(), 0));
    assert_eq!(picked(&mut fx), 0);
}

#[test]
fn the_groups_are_kept_from_one_run_to_the_next() {
    let mut fx = Fixture::alike("ui-alike-kept");
    let groups = fx.groups();
    assert_eq!(groups.0.len(), 1);
    // Written once things have been quiet for a while, beside the faces
    // themselves; nothing of it is with the settings.
    let file = fx.dir.join("cache/groups.bin");
    assert!(!file.exists());
    fx.cx.advance_clock(super::INDEX_DELAY);
    fx.settle();
    let kept = mosaic_library::likeness::load_groups(&file, 0.5);
    assert_eq!(
        kept.iter().map(Vec::len).collect::<Vec<_>>(),
        [3, 1, 1, 1, 1, 1]
    );
    assert!(!fx.dir.join("state/groups.bin").exists());

    // The next run shows the same groups; without the file too, having
    // compared the faces again.
    let mut fx = fx.restart();
    fx.compared();
    assert_eq!(fx.groups(), groups);
    let mut fx = fx.restart_after(|| std::fs::remove_file(&file).unwrap());
    fx.compared();
    assert_eq!(fx.groups(), groups);
}

#[test]
fn a_suggestion_is_refused_for_good() {
    let mut fx = Fixture::alike("ui-alike-refused");
    fx.name_the_portraits("Barack");
    // Taken out of the group, the face of the five was not named with
    // it; that it stays out is remembered with the settings.
    let rect = fx.second_of_five();
    let path = fx.path_of(HANNOVER, "heads.jpg");
    let apart = format!("{}\t\t{}\n", rect.to_hex(), path.display());
    assert_eq!(fx.refused_file(), apart);
    assert_eq!(fx.ini(HANNOVER), "");
    assert_eq!(fx.people()[0], ("Barack".to_owned(), 2));

    // The two named faces are examples at once: the one left out is
    // asked about, under the person and where it is shown on its own.
    assert_eq!(fx.asked("Barack"), ["heads.jpg"]);
    assert_eq!(fx.rows_under("Barack"), ["photos", "asked", "suggestions"]);
    show(&mut fx, "Unnamed");
    let alone = fx.at("heads.jpg", Some(rect));
    assert!(fx.has(("loner-offer", alone)));
    show(&mut fx, "Barack");
    fx.shot("72-person-suggestions");
    // Asking writes nothing.
    assert_eq!(fx.ini(HANNOVER), "");

    // No: never again for that face.
    let at = fx.asked_at("heads.jpg", Some(rect));
    fx.act(|window, cx| window.click(("suggestion-no", at), cx));
    assert_eq!(fx.error(), None);
    let refused = format!("{apart}{}\tBarack\t{}\n", rect.to_hex(), path.display());
    assert_eq!(fx.refused_file(), refused);
    assert_eq!(fx.asked("Barack"), [] as [&str; 0]);
    assert_eq!(fx.rows_under("Barack"), ["photos"]);
    fx.compared();
    assert_eq!(fx.asked("Barack"), [] as [&str; 0]);
    assert_eq!(fx.ini(HANNOVER), "");
    show(&mut fx, "Unnamed");
    let alone = fx.at("heads.jpg", Some(rect));
    assert!(!fx.has(("loner-offer", alone)));

    // Nor after the photo was renamed, nor on the next start.
    fx.open(HANNOVER, 0);
    fx.act(|window, cx| window.press("f2", cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("cinc", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    let renamed = fx.path_of(HANNOVER, "cinc.jpg");
    assert_eq!(
        fx.refused_file(),
        refused.replace(&path.display().to_string(), &renamed.display().to_string())
    );
    fx.compared();
    assert_eq!(fx.asked("Barack"), [] as [&str; 0]);
    let mut fx = fx.restart();
    fx.compared();
    assert_eq!(fx.asked("Barack"), [] as [&str; 0]);
    assert_eq!(fx.groups(), (Vec::new(), 6));
    // Typed in by hand it is theirs all the same, and no longer refused.
    fx.open(HANNOVER, 0);
    fx.act(|window, cx| window.click("people", cx));
    assert!(!fx.has(("face-question", 1)));
    fx.type_name(1, "Barack");
    fx.act(|window, cx| window.press("enter", cx));
    // First in the list now, as a face of the ini.
    assert_eq!(fx.faces()[0], Some("Barack".to_owned()));
    assert_eq!(
        fx.refused_file(),
        format!("{}\t\t{}\n", rect.to_hex(), renamed.display())
    );
}

#[test]
fn suggestions_are_confirmed_one_by_one_or_all_at_once() {
    let mut fx = Fixture::alike("ui-alike-confirmed");
    // Both others taken out of the group, and one portrait named.
    show(&mut fx, "Unnamed");
    let rect = fx.second_of_five();
    for file in ["heads.jpg", "third.jpg"] {
        let at = fx.at(file, (file == "heads.jpg").then_some(rect));
        fx.act(|window, cx| window.click(("face-out", at), cx));
    }
    fx.compared();
    assert_eq!(fx.groups(), (Vec::new(), 8));
    let at = fx.at("second.jpg", None);
    fx.type_into(("loner-name", at), "Pau");
    fx.act(|window, cx| window.press("enter", cx));
    fx.compared();
    // The likeliest first.
    assert_eq!(fx.asked("Pau"), ["heads.jpg", "third.jpg"]);

    // Yes to one: it is written like a name typed for it.
    show(&mut fx, "Pau");
    let at = fx.asked_at("third.jpg", None);
    fx.act(|window, cx| window.click(("suggestion-yes", at), cx));
    assert_eq!(fx.error(), None);
    let id = fx.contact("Pau");
    let third = found_in(&fx.path_of(FLORIDA, "third.jpg"))[0];
    assert_eq!(
        fx.ini(FLORIDA),
        format!("[third.jpg]\r\nfaces={third},{id}\r\n[Contacts2]\r\n{id}=Pau;;\r\n")
    );
    assert_eq!(fx.asked("Pau"), ["heads.jpg"]);
    assert_eq!(fx.ini(HANNOVER), "");
    fx.compared();

    // Yes to all that are left.
    show(&mut fx, "Pau");
    let collection = fx.read(|view| view.library.position(&Key::Person("Pau".to_owned())));
    fx.act(|window, cx| window.click(("confirm-all", collection.unwrap()), cx));
    assert_eq!(fx.error(), None);
    assert_eq!(
        fx.ini(HANNOVER),
        format!("[heads.jpg]\r\nfaces={rect},{id}\r\n[Contacts2]\r\n{id}=Pau;;\r\n")
    );
    assert_eq!(fx.asked("Pau"), [] as [&str; 0]);
    assert!(fx.people().contains(&("Pau".to_owned(), 3)));
    // Nothing is left to ask; the row stays for what was just confirmed
    // at once to be taken back.
    assert_eq!(fx.rows_under("Pau"), ["photos", "asked"]);
}

#[test]
fn confirm_all_names_the_faces_laid_out_and_says_how_many() {
    // One portrait named; the two other faces of that person are asked
    // about.
    let mut fx = Fixture::alike("ui-alike-confirm-all");
    fx.name_one_portrait();
    let rect = fx.second_of_five();
    let (hannover, florida) = (fx.ini(HANNOVER), fx.ini(FLORIDA));
    assert_eq!((hannover.as_str(), florida.as_str()), ("", ""));
    let (laid_out, collection) = (Fixture::laid_out, Fixture::pau);
    let all = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    // Both fit on the page, and the button says that they are two.
    assert_eq!(
        laid_out(&mut fx),
        (
            all(&["heads.jpg", "third.jpg"]),
            "Confirm These 2".to_owned()
        )
    );
    let pau = collection(&mut fx);
    assert!(!fx.has(("asked-more", pau)) && !fx.has(("confirm-undo", pau)));

    // With room for one only, as when there are more than a window
    // shows: the button is about that one.
    fx.update(|view, _, cx| {
        view.library.set_asked_page(1);
        view.library_will_change();
        view.library_changed(cx);
    });
    show(&mut fx, "Pau");
    assert_eq!(
        laid_out(&mut fx),
        (all(&["heads.jpg"]), "Confirm 1 Face".to_owned())
    );
    assert_eq!(fx.rows_under("Pau"), ["photos", "asked", "suggestions"]);
    assert!(fx.has(("asked-more", pau)));
    fx.shot("74-confirm-some");
    fx.act(|window, cx| window.click(("confirm-all", pau), cx));
    assert_eq!(fx.error(), None);
    let id = fx.contact("Pau");
    assert_eq!(
        fx.ini(HANNOVER),
        format!("[heads.jpg]\r\nfaces={rect},{id}\r\n[Contacts2]\r\n{id}=Pau;;\r\n")
    );
    // The face that was not laid out is still only asked about.
    assert_eq!(fx.ini(FLORIDA), "");
    fx.compared();
    assert_eq!(fx.asked("Pau"), ["third.jpg"]);

    // Taken back: the ini is as it was, and the face is asked about
    // again.
    show(&mut fx, "Pau");
    let pau = collection(&mut fx);
    assert!(fx.has(("confirm-undo", pau)));
    fx.act(|window, cx| window.click(("confirm-undo", pau), cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.ini(HANNOVER), hannover);
    fx.compared();
    assert_eq!(fx.asked("Pau"), ["heads.jpg", "third.jpg"]);
    assert!(fx.people().contains(&("Pau".to_owned(), 1)));
    show(&mut fx, "Pau");
    let pau = collection(&mut fx);
    assert!(!fx.has(("confirm-undo", pau)));

    // More asked for than the page holds: then it asks first, and
    // nothing is written before the answer.
    fx.act(|window, cx| window.click(("asked-more", pau), cx));
    assert_eq!(
        laid_out(&mut fx),
        (
            all(&["heads.jpg", "third.jpg"]),
            "Confirm These 2".to_owned()
        )
    );
    assert!(!fx.has(("asked-more", pau)));
    fx.act(|window, cx| window.click(("confirm-all", pau), cx));
    let mut asking = false;
    fx.act(|window, _| asking = window.try_find("dialog-ok").is_some());
    assert!(asking);
    fx.shot("74-confirm-question");
    assert_eq!(
        (fx.ini(HANNOVER), fx.ini(FLORIDA)),
        (hannover.clone(), florida.clone())
    );
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    assert_eq!(
        (fx.ini(HANNOVER), fx.ini(FLORIDA)),
        (hannover.clone(), florida.clone())
    );
    assert_eq!(fx.asked("Pau"), ["heads.jpg", "third.jpg"]);

    // A face refused is not among those confirmed, whatever is said
    // yes to afterwards.
    let at = fx.asked_at("heads.jpg", Some(rect));
    fx.act(|window, cx| window.click(("suggestion-no", at), cx));
    fx.compared();
    assert_eq!(
        laid_out(&mut fx),
        (all(&["third.jpg"]), "Confirm 1 Face".to_owned())
    );
    show(&mut fx, "Pau");
    let pau = collection(&mut fx);
    fx.act(|window, cx| window.click(("confirm-all", pau), cx));
    assert_eq!(fx.error(), None);
    let third = found_in(&fx.path_of(FLORIDA, "third.jpg"))[0];
    assert_eq!(
        fx.ini(FLORIDA),
        format!("[third.jpg]\r\nfaces={third},{id}\r\n[Contacts2]\r\n{id}=Pau;;\r\n")
    );
    assert_eq!(fx.ini(HANNOVER), hannover);
    fx.compared();
    assert_eq!(fx.asked("Pau"), [] as [&str; 0]);
    assert!(fx.people().contains(&("Pau".to_owned(), 2)));
}

#[test]
fn a_question_before_many_faces_are_named_is_answered_yes() {
    let mut fx = Fixture::alike("ui-alike-confirm-asked");
    show(&mut fx, "Unnamed");
    let rect = fx.second_of_five();
    for file in ["heads.jpg", "third.jpg"] {
        let at = fx.at(file, (file == "heads.jpg").then_some(rect));
        fx.act(|window, cx| window.click(("face-out", at), cx));
    }
    fx.compared();
    // A face of the ini that nobody named is among those asked about:
    // taken back, it is in the ini as it was.
    let third = found_in(&fx.path_of(FLORIDA, "third.jpg"))[0];
    let nobody = format!("[third.jpg]\r\nfaces={third},ffffffffffffffff\r\n");
    let mut fx = fx.restart_after(|| {
        let ini = library_ini(FLORIDA, "ui-alike-confirm-asked");
        std::fs::write(ini, &nobody).unwrap();
    });
    fx.compared();
    show(&mut fx, "Unnamed");
    let at = fx.at("second.jpg", None);
    fx.type_into(("loner-name", at), "Pau");
    fx.act(|window, cx| window.press("enter", cx));
    fx.compared();
    assert_eq!(fx.asked("Pau"), ["heads.jpg", "third.jpg"]);
    fx.update(|view, _, cx| {
        view.library.set_asked_page(1);
        view.library.show_more_asked("Pau");
        view.library_will_change();
        view.library_changed(cx);
    });
    show(&mut fx, "Pau");
    let pau = fx.read(|view| {
        view.library
            .position(&Key::Person("Pau".to_owned()))
            .unwrap()
    });
    fx.act(|window, cx| window.click(("confirm-all", pau), cx));
    assert_eq!(
        (fx.ini(HANNOVER), fx.ini(FLORIDA)),
        (String::new(), nobody.clone())
    );
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    let id = fx.contact("Pau");
    let contact = format!("[Contacts2]\r\n{id}=Pau;;\r\n");
    assert_eq!(
        fx.ini(HANNOVER),
        format!("[heads.jpg]\r\nfaces={rect},{id}\r\n{contact}")
    );
    assert_eq!(
        fx.ini(FLORIDA),
        format!("[third.jpg]\r\nfaces={third},{id}\r\n{contact}")
    );
    assert!(fx.people().contains(&("Pau".to_owned(), 3)));
    // All of it taken back at once, each face to what it was.
    show(&mut fx, "Pau");
    let pau = fx.read(|view| {
        view.library
            .position(&Key::Person("Pau".to_owned()))
            .unwrap()
    });
    fx.act(|window, cx| window.click(("confirm-undo", pau), cx));
    assert_eq!(fx.error(), None);
    assert_eq!((fx.ini(HANNOVER), fx.ini(FLORIDA)), (String::new(), nobody));
    fx.compared();
    assert_eq!(fx.asked("Pau"), ["heads.jpg", "third.jpg"]);
}

#[test]
fn the_people_panel_asks_about_a_face_it_seems_to_know() {
    let mut fx = Fixture::alike("ui-alike-panel");
    fx.name_the_portraits("Pau");
    fx.open(HANNOVER, 0);
    fx.act(|window, cx| window.click("people", cx));
    assert_eq!(fx.faces(), [None, None, None, None, None]);
    // "Is this Pau?" under the second face, and under no other.
    let asked: Vec<bool> = (0..5).map(|n| fx.has(("face-question", n))).collect();
    assert_eq!(asked, [false, true, false, false, false]);
    fx.shot("73-panel-suggestion");

    // Typing offers the people there are, the one it looks like first:
    // by the alphabet Maria would come before Pau.
    fx.type_name(1, "a");
    let offered = fx.read(|view| {
        let viewer = view.viewer.as_ref().unwrap();
        let likely = view
            .library
            .candidates(viewer.id, viewer.faces[1].face.rect);
        (likely.clone(), view.suggestions("a", None, &likely))
    });
    assert_eq!(offered.0, ["Pau"]);
    assert_eq!(offered.1, ["Pau", "Maria Simó"]);
    assert_eq!(
        fx.read(|view| view.suggestions("a", None, &[])),
        ["Maria Simó", "Pau"]
    );
    // While something is typed the question waits.
    assert!(!fx.has(("face-question", 1)));
    fx.act(|window, cx| window.press("backspace", cx));
    assert!(fx.has(("face-question", 1)));

    // Yes: the face is written to the ini with their contact.
    fx.act(|window, cx| window.click(("face-yes", 1usize), cx));
    assert_eq!(fx.error(), None);
    let (id, rect) = (fx.contact("Pau"), fx.second_of_five());
    // First in the list now, as a face of the ini.
    assert_eq!(fx.faces()[0], Some("Pau".to_owned()));
    assert_eq!(
        fx.ini(HANNOVER),
        format!("[heads.jpg]\r\nfaces={rect},{id}\r\n[Contacts2]\r\n{id}=Pau;;\r\n")
    );
    assert!(!(0..5).any(|n| fx.has(("face-question", n))));

    // The name taken off again, the question is back; no, and it is
    // not asked again.
    fx.act(|window, cx| window.click(("face-remove", 0usize), cx));
    fx.compared();
    assert_eq!(fx.faces()[0], None);
    assert!(fx.has(("face-question", 0)));
    fx.act(|window, cx| window.click(("face-no", 0usize), cx));
    assert!(!fx.has(("face-question", 0)));
    fx.compared();
    assert!(!(0..5).any(|n| fx.has(("face-question", n))));
    assert!(fx.refused_file().contains("\tPau\t"));
}

#[test]
fn people_merged_or_removed_take_what_was_said_of_them_along() {
    let mut fx = Fixture::alike("ui-alike-merged");
    // The two portraits are named as two people.
    show(&mut fx, "Unnamed");
    let rect = fx.second_of_five();
    for file in ["heads.jpg", "third.jpg"] {
        let at = fx.at(file, (file == "heads.jpg").then_some(rect));
        fx.act(|window, cx| window.click(("face-out", at), cx));
    }
    fx.compared();
    for (file, name) in [("second.jpg", "Barack"), ("third.jpg", "Barry")] {
        show(&mut fx, "Unnamed");
        let at = fx.at(file, None);
        fx.type_into(("loner-name", at), name);
        fx.act(|window, cx| window.press("enter", cx));
        assert_eq!(fx.error(), None);
        fx.compared();
    }
    // The face of the five is asked about for the one it is most like.
    assert_eq!(fx.asked("Barack"), ["heads.jpg"]);
    assert_eq!(fx.asked("Barry"), [] as [&str; 0]);
    // Not him: then for the other.
    show(&mut fx, "Barack");
    let at = fx.asked_at("heads.jpg", Some(rect));
    fx.act(|window, cx| window.click(("suggestion-no", at), cx));
    fx.compared();
    assert_eq!(fx.asked("Barack"), [] as [&str; 0]);
    assert_eq!(fx.asked("Barry"), ["heads.jpg"]);

    // They are one person after all: the faces of both are examples of
    // the one, and what was not the one's is not the other's.
    fx.update(|view, _, cx| view.merge_person("Barack", "Barry", cx));
    assert_eq!(fx.error(), None);
    fx.compared();
    assert!(fx.people().contains(&("Barry".to_owned(), 2)));
    assert_eq!(fx.asked("Barry"), [] as [&str; 0]);
    let path = fx.path_of(HANNOVER, "heads.jpg");
    assert!(
        fx.refused_file()
            .contains(&format!("{}\tBarry\t{}\n", rect.to_hex(), path.display()))
    );
    assert!(!fx.refused_file().contains("Barack"));

    // Removed: their faces are faces of nobody again, compared like the
    // others, and nobody is suggested for any of them.
    fx.update(|view, window, cx| view.remove_person("Barry", window, cx));
    assert_eq!(fx.error(), None);
    fx.compared();
    assert!(fx.people().iter().all(|(name, _)| name != "Barry"));
    assert!(!fx.refused_file().contains("Barry"));
    assert_eq!(fx.read(|view| view.library.suggested("Barry").len()), 0);
    let (several, alone) = fx.groups();
    assert_eq!(several.concat().len() + alone, 8);
    fx.open(HANNOVER, 0);
    fx.act(|window, cx| window.click("people", cx));
    let asked = (0..5).any(|n| fx.has(("face-question", n)));
    assert!(!asked);
    // A new person of that name is nobody anything was said of.
    fx.type_name(1, "Barry");
    fx.act(|window, cx| window.press("enter", cx));
    assert!(fx.faces().contains(&Some("Barry".to_owned())));
}

#[test]
fn the_two_thresholds_are_settings() {
    let mut fx = Fixture::alike("ui-alike-thresholds");
    assert_eq!(fx.groups().0.len(), 1);
    // Picasa's Tools > Options > Name Tags.
    fx.update(MosaicApp::name_tags_dialog);
    let mut sliders = [false; 2];
    fx.act(|window, _| {
        sliders =
            ["suggestion-threshold", "cluster-threshold"].map(|id| window.try_find(id).is_some());
    });
    assert_eq!(sliders, [true; 2]);
    fx.shot("75-name-tags");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.read(|view| view.settings.alike), Thresholds::default());

    // Asked to be surer that faces shown together are one person's,
    // these three no longer are.
    let strict = Thresholds {
        group: 0.78,
        suggest: 0.40,
    };
    fx.update(move |view, _, cx| view.set_alike(strict, cx));
    fx.compared();
    assert_eq!(fx.groups(), (Vec::new(), 8));
    let settings = std::fs::read_to_string(fx.dir.join("state/settings.ini")).unwrap();
    assert!(
        settings.contains("group=0.78\nsuggest=0.40\n"),
        "{settings}"
    );
    // Remembered.
    let mut fx = fx.restart();
    fx.compared();
    assert_eq!(fx.read(|view| view.settings.alike), strict);
    assert_eq!(fx.groups(), (Vec::new(), 8));

    // And the other one: one portrait named, the other faces of that
    // person are asked about, until more likeness is asked for.
    show(&mut fx, "Unnamed");
    let at = fx.at("second.jpg", None);
    fx.type_into(("loner-name", at), "Pau");
    fx.act(|window, cx| window.press("enter", cx));
    fx.compared();
    assert_eq!(fx.asked("Pau"), ["heads.jpg", "third.jpg"]);
    let sure = Thresholds {
        group: 0.50,
        suggest: 0.78,
    };
    fx.update(move |view, _, cx| view.set_alike(sure, cx));
    fx.compared();
    assert_eq!(fx.asked("Pau"), [] as [&str; 0]);
    // The groups are as they were at first, less the face with a name.
    assert_eq!(
        fx.groups(),
        (
            vec![vec!["third.jpg".to_owned(), "heads.jpg".to_owned()]],
            5
        )
    );
}

#[test]
fn a_name_being_typed_for_a_face_survives_the_faces_being_compared_again() {
    let mut fx = Fixture::alike("ui-alike-typing");
    show(&mut fx, "Unnamed");
    let at = fx.at("portrait.jpg", None);
    fx.type_into(("loner-name", at), "Ang");
    let typing = |fx: &mut Fixture| {
        let view = fx.view.clone();
        let mut state = (String::new(), false);
        fx.act(|window, cx| {
            let app = view.read(cx);
            let field = app.alike.focused_field(window, cx);
            state = field.map_or_default(|text| (text, true));
        });
        state
    };
    assert_eq!(typing(&mut fx), ("Ang".to_owned(), true));
    // Every group is made again, under another number each; results of
    // a scan arriving do the same to the faces they bring.
    let other = Thresholds {
        group: 0.55,
        suggest: 0.40,
    };
    fx.update(move |view, _, cx| view.set_alike(other, cx));
    fx.compared();
    assert_eq!(typing(&mut fx), ("Ang".to_owned(), true));
    fx.act(|window, cx| window.input("ela", cx));
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.error(), None);
    assert!(fx.people().contains(&("Angela".to_owned(), 1)));
}

#[test]
fn faces_found_by_an_earlier_version_are_described_without_a_new_scan() {
    let dir = library_alike("ui-alike-upgrade");
    // A cache as the version that only found faces left it. To tell it
    // from what a new scan would find, the rightmost of the five is
    // missing from it.
    let file = dir.join("cache/faces.bin");
    let mut cache = FaceCache::open(file.clone());
    let photo_at = |folder: &str, name: &str| {
        let path = dir.join("photos").join(folder).join(name);
        let meta = std::fs::metadata(&path).unwrap();
        Photo {
            path,
            file_name: name.to_owned(),
            modified: meta.modified().unwrap(),
            size: meta.len(),
            original: None,
            embedded: None,
        }
    };
    for (folder, name) in PHOTOS {
        let photo = photo_at(folder, name);
        let mut scanned = Detector::shared().unwrap().scan(&photo.path).unwrap();
        if name == "heads.jpg" {
            let rightmost = scanned.faces.iter().map(|f| f.rect[0]).fold(0.0, f32::max);
            scanned.faces.retain(|face| face.rect[0] < rightmost);
        }
        let stamp = Stamp {
            modified: photo.modified,
            size: photo.size,
        };
        cache.insert(photo.path, stamp, scanned);
    }
    cache.flush().unwrap();
    let before = std::fs::read(&file).unwrap();
    let heads = photo_at(HANNOVER, "heads.jpg");
    assert_eq!(FaceCache::open(file.clone()).embeddings(&heads), None);

    let mut fx = Fixture::start(dir);
    fx.compared();
    assert_eq!(fx.read(|view| view.library.unscanned().len()), 0);
    // The file was added to, and what it had is as it was.
    let after = std::fs::read(&file).unwrap();
    assert!(after.starts_with(&before) && after.len() > before.len());
    let cache = FaceCache::open(file);
    assert_eq!(cache.get(&heads).unwrap().faces.len(), 4);
    let described = cache.embeddings(&heads).expect("what the faces look like");
    assert_eq!(described.iter().flatten().count(), 4);
    // Four of the five, then: nobody looked for faces again. And they
    // are compared like any others.
    fx.open(HANNOVER, 0);
    assert_eq!(fx.faces().len(), 4);
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.groups().0, [["third.jpg", "second.jpg", "heads.jpg"]]);
}
