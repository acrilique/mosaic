//! Faces found by looking at the photos: the scan, the faces nobody has
//! named, naming and ignoring them. On real photographs, since a detector
//! finds nothing in the drawn ones of the other tests (their sources are
//! in `crates/library/tests/fixtures/faces/SOURCES.txt`).

use std::path::{Path, PathBuf};

use gpui_kit::Focusable as _;
use gpui_kit::test::TestWindowExt as _;
use mosaic_library::FaceCache;
use mosaic_library::detect::Detector;
use picasa_format::Rect64;

use super::MosaicApp;
use super::tests::{Fixture, build_library, show};
use crate::model::tests::temp_dir;
use crate::model::{Key, Kind, SidebarRow};

const MARIA: &str = "8e62398ebda8c1a5";
const FOLDER: &str = "2016 Hannover";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../library/tests/fixtures/faces")
        .join(name)
}

/// The usual library and a folder of two real photographs: five people,
/// and one.
fn library_with_people(name: &str) -> PathBuf {
    let dir = temp_dir(name);
    build_library(&dir.join("photos"));
    let folder = dir.join("photos").join(FOLDER);
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["five.jpg", "portrait.jpg"] {
        std::fs::copy(fixture(name), folder.join(name)).unwrap();
    }
    dir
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
    fn with_people(name: &str) -> Self {
        Self::start(library_with_people(name))
    }

    /// The file names shown under a title, in order.
    fn listed(&mut self, title: &str) -> Vec<String> {
        let title = title.to_owned();
        self.read(move |view| {
            let library = &view.library;
            let c = library.collections.iter().find(|c| c.title == title);
            c.map_or_default(|c| {
                c.photos
                    .iter()
                    .map(|&id| library.photo(id).file_name.clone())
                    .collect()
            })
        })
    }

    /// How many photos are still to be looked at for faces.
    fn unscanned(&mut self) -> usize {
        self.read(|view| view.library.unscanned().len())
    }

    fn note(&mut self) -> Option<String> {
        let note = self.read(MosaicApp::face_scan_note);
        let mut drawn = false;
        self.act(|window, _| drawn = window.try_find("face-scan").is_some());
        assert_eq!(note.is_some(), drawn, "the note and the status bar agree");
        note
    }

    fn cache(&self) -> Vec<u8> {
        std::fs::read(self.dir.join("cache/faces.bin")).unwrap_or_default()
    }

    fn settings(&self) -> String {
        std::fs::read_to_string(self.dir.join("state/settings.ini")).unwrap_or_default()
    }

    /// Which of the open photo's faces the ini has.
    fn in_ini(&mut self) -> Vec<bool> {
        self.read(|view| {
            let rows = view.viewer.as_ref().unwrap().faces.iter();
            rows.map(|row| row.in_ini).collect()
        })
    }

    fn ignored_rows(&mut self) -> usize {
        self.read(|view| view.viewer.as_ref().unwrap().ignored.len())
    }
}

/// The people listed on the left with "Unnamed", and how many the
/// heading says there are.
fn people_group(fx: &mut Fixture) -> (Vec<(Key, String)>, Vec<usize>) {
    fx.read(|view| {
        let collections = view.library.collections.iter();
        let listed = collections
            .filter(|c| c.kind == Kind::Person)
            .map(|c| (c.key.clone(), c.title.clone()))
            .collect();
        let rows = view.sidebar_rows.iter();
        let counted = rows
            .filter_map(|row| match row {
                SidebarRow::Group(Kind::Person, people) => Some(*people),
                _ => None,
            })
            .collect();
        (listed, counted)
    })
}

/// A face of the open photo, which is shown as stored, has its frame
/// where the rectangle says.
fn assert_framed(fx: &mut Fixture, face: usize, rect: Rect64) {
    let (left, top, right, bottom) = rect.to_fractions();
    let frame = fx.frame(face).expect("a frame");
    for (a, b) in frame.iter().zip([left, top, right, bottom]) {
        assert!(
            (a - b).abs() < 0.012,
            "face {face}: {frame:?}, not {rect:?}"
        );
    }
}

#[test]
fn found_faces_are_listed_framed_and_named() {
    let mut fx = Fixture::with_people("ui-found-faces");
    // The whole library was looked through behind the window, and what
    // was found is kept beside the index.
    assert_eq!(fx.unscanned(), 0);
    assert_eq!(fx.note(), None);
    assert_ne!(fx.cache(), b"");
    assert!(!fx.read(|view| view.busy));
    // Nothing of it is written where Picasa would read it.
    assert_eq!(fx.ini(FOLDER), "");

    // Picasa's "Unnamed", after the people: the photos with a face
    // nobody has named.
    let (people, counted) = people_group(&mut fx);
    assert_eq!(counted, [1], "it is listed with them without being one");
    assert_eq!(
        people,
        [
            (
                Key::Person("Maria Simó".to_owned()),
                "Maria Simó".to_owned()
            ),
            (Key::Unnamed, "Unnamed".to_owned())
        ]
    );
    assert_eq!(fx.listed("Unnamed"), ["five.jpg", "portrait.jpg"]);
    // It is not a person, and is not offered as a name.
    assert_eq!(
        fx.read(|view| view.library.people().to_vec()),
        ["Maria Simó"]
    );
    show(&mut fx, "Unnamed");
    assert_eq!(fx.read(|view| view.current.clone()), Some(Key::Unnamed));
    fx.shot("60-unnamed");

    // The filter of photos with faces takes the found ones in.
    fx.act(|window, cx| window.click("filter-faces", cx));
    assert_eq!(fx.listed(FOLDER), ["five.jpg", "portrait.jpg"]);
    assert_eq!(fx.listed("Estiu a la Costa Brava"), ["foto_01.jpg"]);
    fx.act(|window, cx| window.click("filter-faces", cx));

    // Opened from there, the photo has its faces framed and listed like
    // the ones of the ini that have no name.
    fx.open("Unnamed", 0);
    fx.act(|window, cx| window.click("people", cx));
    assert_eq!(fx.faces(), [None, None, None, None, None]);
    assert_eq!(fx.fields(), ["", "", "", "", ""]);
    assert_eq!(fx.in_ini(), [false; 5]);
    let photo = fx.dir.join("photos").join(FOLDER).join("five.jpg");
    let found = found_in(&photo);
    for (face, rect) in found.iter().enumerate() {
        assert_framed(&mut fx, face, *rect);
    }
    // The leftmost of the five, around his head: wider than the face
    // the detector frames (0.20 to 0.24 across, 0.11 to 0.19 down).
    let (left, top, right, bottom) = found[0].to_fractions();
    assert!((0.17..0.20).contains(&left) && (0.24..0.27).contains(&right));
    assert!((0.06..0.11).contains(&top) && (0.19..0.23).contains(&bottom));
    fx.shot("61-found-faces");

    // A name writes the face to the ini, as Picasa has one: the
    // rectangle the detector gave and a new contact.
    fx.type_name(0, "Anna Puig");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.error(), None);
    let anna = fx.read(|view| view.library.contacts_of("Anna Puig"));
    let [anna] = anna.as_slice() else {
        panic!("one id: {anna:?}");
    };
    assert_eq!(
        fx.ini(FOLDER),
        format!(
            "[five.jpg]\r\nfaces={},{anna}\r\n[Contacts2]\r\n{anna}=Anna Puig;;\r\n",
            found[0]
        )
    );
    // The face found is the face named: five in all, not six.
    assert_eq!(
        fx.faces(),
        [Some("Anna Puig".to_owned()), None, None, None, None]
    );
    assert_eq!(fx.in_ini(), [true, false, false, false, false]);
    assert_eq!(fx.listed("Anna Puig"), ["five.jpg"]);
    assert_eq!(fx.listed("Unnamed"), ["five.jpg", "portrait.jpg"]);
    fx.shot("62-found-face-named");

    // A person there already is: picked from those offered.
    fx.type_name(1, "mar");
    fx.act(|window, cx| window.click(("face-suggestion", 10usize), cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.faces()[1], Some("Maria Simó".to_owned()));
    assert_eq!(
        fx.section(FOLDER, "five.jpg"),
        format!("faces={},{anna};{},{MARIA}\r\n", found[0], found[1])
    );

    // The X of a named face takes the name off, as before; the face
    // stays in the ini, and is not found a second time beside it.
    fx.act(|window, cx| window.click(("face-remove", 1usize), cx));
    assert_eq!(fx.faces().len(), 5);
    assert_eq!(fx.in_ini(), [true, true, false, false, false]);
    assert_eq!(
        fx.section(FOLDER, "five.jpg"),
        format!(
            "faces={},{anna};{},ffffffffffffffff\r\n",
            found[0], found[1]
        )
    );

    // The next start finds it all in the cache and looks at nothing.
    let cache = fx.cache();
    let mut fx = fx.restart();
    assert_eq!((fx.unscanned(), fx.cache() == cache), (0, true));
    fx.open(FOLDER, 0);
    assert_eq!(fx.faces().len(), 5);
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.faces(), [None]);
    assert!(fx.frame(0).is_some());
    fx.shot("63-one-found-face");
    assert_eq!(fx.error(), None);
}

#[test]
fn an_ignored_face_stays_ignored_and_can_be_had_back() {
    let mut fx = Fixture::with_people("ui-ignored-faces");
    let photo = fx.dir.join("photos").join(FOLDER).join("portrait.jpg");
    let face = found_in(&photo)[0];
    fx.open(FOLDER, 1);
    fx.act(|window, cx| window.click("people", cx));
    assert_eq!((fx.faces(), fx.ignored_rows()), (vec![None], 0));

    // The X of a face without a name ignores it, without a question:
    // gone from the panel, the picture, the filter and "Unnamed".
    fx.act(|window, cx| window.click(("face-remove", 0usize), cx));
    assert_eq!(fx.error(), None);
    assert_eq!((fx.faces(), fx.ignored_rows()), (vec![], 1));
    assert_eq!(fx.frame(0), None);
    assert_eq!(fx.listed("Unnamed"), ["five.jpg"]);
    let id = fx.read(|view| view.viewer.as_ref().unwrap().id);
    assert!(!fx.read(|view| view.library.info(id).has_faces));
    // It is the app's own list that says so, not the ini.
    assert_eq!(
        fx.ignored_file(),
        format!("{}\t{}\n", face.to_hex(), photo.display())
    );
    assert_eq!(fx.ini(FOLDER), "");
    fx.shot("64-ignored-face");

    // Looked at again from nothing, the photo still has the face, and
    // the face is still ignored.
    let cache = fx.dir.join("cache/faces.bin");
    let mut fx = fx.restart_after(|| std::fs::remove_file(&cache).unwrap());
    assert_eq!(fx.unscanned(), 0);
    assert_ne!(fx.cache(), b"");
    assert_eq!(fx.listed("Unnamed"), ["five.jpg"]);
    // The People panel is where it was left.
    fx.open(FOLDER, 1);
    assert_eq!((fx.faces(), fx.ignored_rows()), (vec![], 1));

    // The panel lists what was ignored, and gives it back.
    fx.act(|window, cx| window.click(("face-restore", 0usize), cx));
    assert_eq!((fx.faces(), fx.ignored_rows()), (vec![None], 0));
    assert!(fx.frame(0).is_some());
    assert_eq!(fx.listed("Unnamed"), ["five.jpg", "portrait.jpg"]);
    assert_eq!(fx.ignored_file(), "");
    assert_eq!(fx.ini(FOLDER), "");

    // One of several: the others stay.
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(fx.faces().len(), 5);
    fx.act(|window, cx| window.click(("face-remove", 2usize), cx));
    assert_eq!((fx.faces().len(), fx.ignored_rows()), (4, 1));
    assert_eq!(fx.listed("Unnamed"), ["five.jpg", "portrait.jpg"]);
    assert_eq!(fx.error(), None);
}

#[test]
fn a_face_the_ini_has_is_not_found_a_second_time() {
    let dir = library_with_people("ui-found-and-known");
    let folder = dir.join("photos").join(FOLDER);
    let found = found_in(&folder.join("five.jpg"));
    // As Picasa has them: one named, in a rectangle of its own making
    // (not quite where this detector would put it, and a fifth larger),
    // and one it found and nobody named.
    let (left, top, right, bottom) = found[3].to_fractions();
    let (width, height) = (right - left, bottom - top);
    let picasa = Rect64::from_fractions(
        left - width * 0.15,
        top - height * 0.12,
        right + width * 0.05,
        bottom + height * 0.08,
    );
    let ini = format!(
        "[Contacts2]\r\n{MARIA}=Maria;;\r\n[five.jpg]\r\nfaces={picasa},{MARIA};{},ffffffffffffffff\r\n",
        found[1]
    );
    std::fs::write(folder.join(".picasa.ini"), &ini).unwrap();
    let mut fx = Fixture::start(dir);
    assert_eq!(fx.unscanned(), 0);

    fx.open(FOLDER, 0);
    fx.act(|window, cx| window.click("people", cx));
    // The ini's two, then the three only the detector knows.
    assert_eq!(
        fx.faces(),
        [Some("Maria Simó".to_owned()), None, None, None, None]
    );
    assert_eq!(fx.in_ini(), [true, true, false, false, false]);
    // Her frame is Picasa's, not the detector's.
    assert_framed(&mut fx, 0, picasa);
    assert_eq!(fx.ini(FOLDER), ini, "looking at photos writes nothing");
    fx.shot("65-found-and-known");

    // Ignoring the one Picasa found takes it out of the ini, and the
    // detector's own find of the same face does not come up in its place.
    fx.act(|window, cx| window.click(("face-remove", 1usize), cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.faces().len(), 4);
    assert_eq!(fx.in_ini(), [true, false, false, false]);
    assert_eq!(
        fx.section(FOLDER, "five.jpg"),
        format!("faces={picasa},{MARIA}\r\n")
    );
    let photo = folder.join("five.jpg");
    assert_eq!(
        fx.ignored_file(),
        format!("{}+ini\t{}\n", found[1].to_hex(), photo.display())
    );
    // Had back, it is in the ini again as it was.
    fx.act(|window, cx| window.click(("face-restore", 0usize), cx));
    assert_eq!(fx.ini(FOLDER), ini);
    assert_eq!(fx.in_ini(), [true, true, false, false, false]);
    assert_eq!(fx.ignored_file(), "");
    assert_eq!(fx.error(), None);
}

#[test]
fn the_scan_is_held_resumed_and_switched_off() {
    let dir = library_with_people("ui-face-scan");
    std::fs::create_dir_all(dir.join("state")).unwrap();
    std::fs::write(dir.join("state/settings.ini"), "[Faces]\ndetect=no\n").unwrap();
    let mut fx = Fixture::start(dir);
    // Switched off, no photo is looked at.
    assert_eq!(fx.unscanned(), 30);
    assert_eq!(fx.note(), None);
    assert_eq!(fx.cache(), b"");
    assert_eq!(fx.listed("Unnamed"), [""; 0]);

    // Held before it is switched on, the scan waits, and says so.
    fx.update(MosaicApp::toggle_face_scan);
    fx.update(MosaicApp::toggle_face_detection);
    assert!(fx.settings().contains("[Faces]\ndetect=yes\n"));
    assert_eq!(fx.unscanned(), 30);
    assert_eq!(
        fx.note().as_deref(),
        Some("Face scan paused, 30 pictures left")
    );
    fx.shot("66-face-scan-paused");

    // It is not work the app is busy with: a star is still written.
    assert!(!fx.read(|view| view.busy));
    fx.select("Varis", &[0]);
    fx.act(|window, cx| window.press("secondary-8", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.section("Varis", "foto_01.jpg"), "star=yes\r\n");
    assert_eq!(fx.unscanned(), 30);

    // The button beside the note lets it go on, to the end.
    fx.act(|window, cx| window.click("face-scan-pause", cx));
    assert_eq!((fx.unscanned(), fx.note()), (0, None));
    assert_eq!(fx.listed("Unnamed"), ["five.jpg", "portrait.jpg"]);

    // A photo that comes later is looked at when it comes.
    let varis = fx.dir.join("photos/Varis");
    std::fs::copy(fixture("portrait.jpg"), varis.join("nova.jpg")).unwrap();
    let changed = varis.clone();
    fx.update(move |view, window, cx| view.folders_changed(vec![changed], window, cx));
    assert_eq!(fx.unscanned(), 0);
    assert_eq!(
        fx.listed("Unnamed"),
        ["five.jpg", "portrait.jpg", "nova.jpg"]
    );

    // Switched off, nothing more is looked at, and nothing found before
    // is put away.
    fx.update(MosaicApp::toggle_face_detection);
    assert!(fx.settings().contains("[Faces]\ndetect=no\n"));
    std::fs::copy(fixture("portrait.jpg"), varis.join("una_altra.jpg")).unwrap();
    fx.update(move |view, window, cx| view.folders_changed(vec![varis], window, cx));
    assert_eq!((fx.unscanned(), fx.note()), (1, None));
    assert_eq!(
        fx.listed("Unnamed"),
        ["five.jpg", "portrait.jpg", "nova.jpg"]
    );
    let mut fx = fx.restart();
    assert_eq!(fx.unscanned(), 1);
    assert_eq!(
        fx.listed("Unnamed"),
        ["five.jpg", "portrait.jpg", "nova.jpg"]
    );
    fx.open("Unnamed", 2);
    assert_eq!(fx.faces(), [None]);
    assert_eq!(fx.error(), None);
}

#[test]
fn what_was_found_follows_a_photo_the_app_renames_or_writes_to() {
    let mut fx = Fixture::with_people("ui-found-follows");
    fx.open(FOLDER, 0);
    fx.act(|window, cx| window.click("people", cx));
    fx.act(|window, cx| window.click(("face-remove", 4usize), cx));
    assert_eq!((fx.faces().len(), fx.ignored_rows()), (4, 1));
    let ignored = fx.ignored_file();
    let (rect, _) = ignored.split_once('\t').unwrap();

    // With the scan held, nothing that is still known was looked for
    // again.
    fx.update(MosaicApp::toggle_face_scan);

    // A caption goes into the file, which is then another file to the
    // cache; the picture is the same, and so are its faces.
    fx.update(|view, window, cx| {
        view.photo_caption.update(cx, |input, cx| {
            input.set_value("Hannover, 2016", window, cx);
        });
        view.commit_caption(window, cx);
    });
    assert_eq!(fx.error(), None);
    assert_eq!((fx.unscanned(), fx.faces().len()), (0, 4));

    // Renamed, the photo keeps what was found in it and what was
    // ignored of that.
    fx.act(|window, cx| window.press("f2", cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("cinc", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.listed(FOLDER), ["cinc.jpg", "portrait.jpg"]);
    assert_eq!(fx.unscanned(), 0);
    assert_eq!((fx.faces().len(), fx.ignored_rows()), (4, 1));
    let renamed = fx.dir.join("photos").join(FOLDER).join("cinc.jpg");
    assert_eq!(
        fx.ignored_file(),
        format!("{rect}\t{}\n", renamed.display())
    );
    assert_eq!(fx.listed("Unnamed"), ["cinc.jpg", "portrait.jpg"]);

    // And on the next start, from the files alone.
    let mut fx = fx.restart();
    assert_eq!(fx.unscanned(), 0);
    fx.open(FOLDER, 0);
    assert_eq!((fx.faces().len(), fx.ignored_rows()), (4, 1));
    assert_eq!(fx.error(), None);
}

#[test]
fn a_name_being_typed_survives_faces_arriving() {
    let dir = library_with_people("ui-typing-during-scan");
    let folder = dir.join("photos").join(FOLDER);
    let found = found_in(&folder.join("five.jpg"));
    // One face Picasa found, in a photo nobody has looked at yet.
    let ini = format!("[five.jpg]\r\nfaces={},ffffffffffffffff\r\n", found[2]);
    std::fs::write(folder.join(".picasa.ini"), &ini).unwrap();
    std::fs::create_dir_all(dir.join("state")).unwrap();
    std::fs::write(dir.join("state/settings.ini"), "[Faces]\ndetect=no\n").unwrap();
    let mut fx = Fixture::start(dir);
    fx.open(FOLDER, 0);
    fx.act(|window, cx| window.click("people", cx));
    assert_eq!(fx.faces(), [None]);

    // Half a name is in the field when the scan comes round to the photo.
    fx.type_name(0, "mar");
    let typing = |fx: &mut Fixture| {
        let view = fx.view.clone();
        let mut state = (String::new(), false, Vec::new());
        fx.act(|window, cx| {
            let app = view.read(cx);
            let input = app.viewer.as_ref().unwrap().faces[0].input.clone();
            let text = input.read(cx).value().to_string();
            let focused = input.focus_handle(cx).is_focused(window);
            state = (text.clone(), focused, app.suggestions(&text, None, &[]));
        });
        state
    };
    let before = typing(&mut fx);
    assert_eq!(
        before,
        ("mar".to_owned(), true, vec!["Maria Simó".to_owned()])
    );
    fx.update(MosaicApp::toggle_face_detection);
    assert_eq!(fx.unscanned(), 0);
    // Four faces more, around the one being named, which is as it was:
    // what was typed, where the keys go, and the names offered under it.
    assert_eq!(fx.faces(), [None, None, None, None, None]);
    assert_eq!(fx.in_ini(), [true, false, false, false, false]);
    assert_eq!(typing(&mut fx), before);
    fx.act(|window, cx| window.input("ia simó", cx));
    assert_eq!(typing(&mut fx).0, "maria simó");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(
        fx.section(FOLDER, "five.jpg"),
        format!("faces={},{MARIA}\r\n", found[2])
    );
    assert_eq!(fx.faces()[0], Some("Maria Simó".to_owned()));

    // Likewise when a face leaves: one ignored while another is typed in.
    fx.type_name(2, "jo");
    fx.act(|window, cx| window.click(("face-remove", 4usize), cx));
    assert_eq!(fx.faces().len(), 4);
    assert_eq!(fx.fields()[2], "jo");
    // A face whose own name changes does show the new one.
    fx.update(|view, window, cx| view.rename_person("Maria Simó", "Maria Puig", window, cx));
    assert_eq!(fx.fields(), ["Maria Puig", "", "jo", ""]);
    assert_eq!(fx.error(), None);
}

#[test]
fn photos_that_are_gone_leave_the_cache_but_not_the_ignored() {
    let mut fx = Fixture::with_people("ui-found-and-gone");
    let kept = |fx: &Fixture| FaceCache::open(fx.dir.join("cache/faces.bin")).len();
    assert_eq!(kept(&fx), 30);
    fx.open(FOLDER, 1);
    fx.act(|window, cx| window.click("people", cx));
    fx.act(|window, cx| window.click(("face-remove", 0usize), cx));
    let ignored = fx.ignored_file();
    assert_ne!(ignored, "");

    // A photo and a folder deleted while the app was closed: what was
    // found in them goes once the folders have been looked through.
    let photos = fx.dir.join("photos");
    let fx = fx.restart_after(|| {
        std::fs::remove_file(photos.join(FOLDER).join("portrait.jpg")).unwrap();
        std::fs::remove_dir_all(photos.join("2014 Nadal")).unwrap();
    });
    assert_eq!(kept(&fx), 15);
    // What was ignored in the photo stays: it is the user's word, and
    // the photo may be back.
    assert_eq!(fx.ignored_file(), ignored);

    // The whole library out of reach, as on a disk that is not plugged
    // in: nothing is let go of, with the folder missing or left empty.
    let away = fx.dir.join("unplugged");
    let cache = fx.cache();
    let mut fx = fx.restart_after(|| std::fs::rename(&photos, &away).unwrap());
    assert_eq!(fx.read(|view| view.library.photo_count()), 0);
    assert_eq!(fx.cache(), cache);
    let mut fx = fx.restart_after(|| std::fs::create_dir(&photos).unwrap());
    assert_eq!(fx.read(|view| view.library.photo_count()), 0);
    assert_eq!(fx.cache(), cache);
    // Plugged in again, its photos need not be looked at again.
    let mut fx = fx.restart_after(|| {
        std::fs::remove_dir(&photos).unwrap();
        std::fs::rename(&away, &photos).unwrap();
    });
    assert_eq!((fx.unscanned(), fx.cache() == cache), (0, true));
    assert_eq!(fx.listed("Unnamed"), ["five.jpg"]);
    assert_eq!(fx.ignored_file(), ignored);
    assert_eq!(fx.error(), None);
}

#[test]
fn the_status_bar_says_how_far_the_reading_of_the_photos_is() {
    let mut fx = Fixture::new("ui-reading-note");
    let drawn = |fx: &mut Fixture| {
        let mut drawn = false;
        fx.act(|window, _| drawn = window.try_find("reading").is_some());
        drawn
    };
    // Every photo was read before the scan for faces could start.
    assert_eq!(fx.read(|view| view.library.unread().len()), 0);
    assert_eq!(fx.read(MosaicApp::reading_note), None);
    assert!(!drawn(&mut fx));

    fx.update(|view, _, cx| {
        view.reading = Some((1000, 5000));
        cx.notify();
    });
    assert_eq!(
        fx.read(MosaicApp::reading_note).as_deref(),
        Some("Reading the pictures… 1000 of 5000")
    );
    assert!(drawn(&mut fx));
}
