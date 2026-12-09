//! Faces and people, driven through the window like the tests beside
//! these.

use std::path::Path;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Bounds, Focusable as _, Pixels, ScrollDelta, point, px};
use picasa_format::{FolderMeta, Rect64};

use super::MosaicApp;
use super::edit::Tool;
use super::tests::{Fixture, build_library, show};
use crate::model::tests::temp_dir;
use crate::model::{Key, Kind};

const MARIA: &str = "8e62398ebda8c1a5";

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> String {
    Rect64::from_fractions(left, top, right, bottom).to_string()
}

/// Gives a JPEG the EXIF of a camera held on its side: the picture is
/// stored lying down, to be turned a quarter clockwise.
fn hold_sideways(path: &Path) {
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x02\0".to_vec();
    exif.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0");
    exif.extend(b"\x69\x87\x04\0\x01\0\0\0\x26\0\0\0");
    exif.extend(b"\0\0\0\0");
    exif.extend(b"\x01\0\x02\xa0\x04\0\x01\0\0\0\xe8\x03\0\0\0\0\0\0");
    let bytes = std::fs::read(path).unwrap();
    let mut out = bytes[..2].to_vec();
    out.extend([0xff, 0xe1]);
    out.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
    out.extend(exif);
    out.extend(&bytes[2..]);
    std::fs::write(path, out).unwrap();
}

impl Fixture {
    /// The usual library, with more faces in it, the sun of each picture
    /// standing in for a face: in a cropped photo (one
    /// inside the crop and one, unnamed, outside it), in one the ini
    /// turns, in one the camera turned, and two more people, one of them
    /// under two ids.
    fn with_faces(name: &str) -> Self {
        let dir = temp_dir(name);
        let photos = dir.join("photos");
        build_library(&photos);
        // Large enough to be moved about once it is zoomed into.
        let first = photos.join("2011 Estiu/foto_01.jpg");
        let small = image::open(&first).unwrap();
        small
            .resize_exact(1600, 1200, image::imageops::FilterType::Triangle)
            .save(&first)
            .unwrap();
        let ini = std::fs::read_to_string(photos.join("2011 Estiu/.picasa.ini")).unwrap();
        let ini = ini
            .replace(
                "[foto_02.jpg]\r\n",
                &format!(
                    "[foto_02.jpg]\r\nfaces={},{MARIA};{},ffffffffffffffff\r\n",
                    rect(0.5, 0.5, 0.7, 0.7),
                    rect(0.0, 0.0, 0.1, 0.1)
                ),
            )
            .replace(
                "[foto_04.jpg]\r\n",
                &format!(
                    "[foto_04.jpg]\r\nfaces={},{MARIA}\r\n",
                    rect(0.58, 0.18, 0.82, 0.42)
                ),
            );
        std::fs::write(photos.join("2011 Estiu/.picasa.ini"), ini).unwrap();
        std::fs::write(
            photos.join("2014 Nadal/.picasa.ini"),
            "[Picasa]\r\nname=Nadal 2014\r\ndate=42000.000000\r\n\
             [Contacts2]\r\naa11=Joan;;\r\ncc33=Pere;;\r\n\
             [foto_01.jpg]\r\nfaces=rect64(1000100040004000),aa11\r\n\
             [foto_02.jpg]\r\nfaces=rect64(1000100040004000),aa11;rect64(8000800090009000),cc33\r\n",
        )
        .unwrap();
        let sideways = photos.join("Varis/de_costat.jpg");
        std::fs::copy(photos.join("Varis/foto_01.jpg"), &sideways).unwrap();
        hold_sideways(&sideways);
        std::fs::write(
            photos.join("Varis/.picasa.ini"),
            format!(
                "[Contacts2]\r\ndd44=Joan;;\r\n[de_costat.jpg]\r\nfaces={},dd44\r\n",
                rect(0.58, 0.18, 0.82, 0.42)
            ),
        )
        .unwrap();
        Self::start(dir)
    }

    /// Where a face's frame is drawn on the open photo, as fractions of
    /// the picture: left, top, right, bottom.
    pub(super) fn frame(&mut self, face: usize) -> Option<[f32; 4]> {
        let picture = self.read(|view| view.viewer.as_ref().unwrap().bounds.get());
        let mut found = None;
        self.act(|window, _| found = window.try_find(("face-box", face)).map(|f| f.bounds()));
        found.map(|frame: Bounds<Pixels>| {
            let across =
                |at: Pixels| f32::from(at - picture.origin.x) / f32::from(picture.size.width);
            let down =
                |at: Pixels| f32::from(at - picture.origin.y) / f32::from(picture.size.height);
            [
                across(frame.origin.x),
                down(frame.origin.y),
                across(frame.origin.x + frame.size.width),
                down(frame.origin.y + frame.size.height),
            ]
        })
    }

    /// The names in the People panel, as the photo's faces have them.
    pub(super) fn faces(&mut self) -> Vec<Option<String>> {
        self.read(|view| {
            let rows = view.viewer.as_ref().unwrap().faces.iter();
            rows.map(|row| row.name.clone()).collect()
        })
    }

    /// What the fields of the People panel say.
    pub(super) fn fields(&mut self) -> Vec<String> {
        let view = self.view.clone();
        self.cx.update(|cx| {
            let rows = view.read(cx).viewer.as_ref().unwrap().faces.iter();
            rows.map(|row| row.input.read(cx).value().to_string())
                .collect()
        })
    }

    /// Types into the field of one of the photo's faces, over what it had.
    pub(super) fn type_name(&mut self, face: usize, text: &str) {
        self.act(|window, cx| window.click(("face-name", face), cx));
        self.act(|window, cx| window.press("secondary-a", cx));
        self.act(|window, cx| window.input(text, cx));
    }

    /// The people listed on the left, each with how many photos.
    pub(super) fn people(&mut self) -> Vec<(String, usize)> {
        self.read(|view| {
            let collections = view.library.collections.iter();
            collections
                .filter(|c| matches!(c.key, Key::Person(_)))
                .map(|c| (c.title.clone(), c.photos.len()))
                .collect()
        })
    }

    pub(super) fn ignored_file(&self) -> String {
        std::fs::read_to_string(self.dir.join("state/ignored-faces.txt")).unwrap_or_default()
    }

    fn people_file(&self) -> String {
        std::fs::read_to_string(self.dir.join("state/people.ini")).unwrap_or_default()
    }

    /// A point of the open picture, by fractions of it.
    fn on_picture(&mut self, x: f32, y: f32) -> gpui_kit::Point<Pixels> {
        let picture = self.read(|view| view.viewer.as_ref().unwrap().bounds.get());
        point(
            picture.origin.x + picture.size.width * x,
            picture.origin.y + picture.size.height * y,
        )
    }

    fn drawn_box(&mut self) -> Option<[f32; 4]> {
        self.read(|view| match view.viewer.as_ref().unwrap().tool {
            Some(Tool::Face { rect, .. }) => rect,
            _ => None,
        })
    }
}

fn assert_frame(found: Option<[f32; 4]>, expected: [f32; 4], what: &str) {
    let found = found.unwrap_or_else(|| panic!("{what}: no frame"));
    for (a, b) in found.iter().zip(expected) {
        assert!((a - b).abs() < 0.012, "{what}: {found:?}, not {expected:?}");
    }
}

#[test]
fn faces_are_framed_where_they_are_on_the_picture_shown() {
    let mut fx = Fixture::with_faces("ui-face-boxes");
    // The fixture's own face, on a photo shown as it is stored.
    let maria = Rect64::parse("rect64(3f845bcb59418507)").unwrap();
    let (left, top, right, bottom) = maria.to_fractions();
    fx.open("Estiu a la Costa Brava", 0);
    assert_eq!(fx.faces(), [Some("Maria Simó".to_owned())]);
    assert_frame(fx.frame(0), [left, top, right, bottom], "as stored");
    fx.shot("40-face-box");

    // The frame follows the zoom and the picture as it is moved.
    fx.act(|window, cx| {
        window.scroll("picture", ScrollDelta::Lines(point(0., 3.)), cx);
    });
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().zoom.is_some()));
    assert_frame(fx.frame(0), [left, top, right, bottom], "zoomed");
    let before = fx.read(|view| view.viewer.as_ref().unwrap().bounds.get());
    // Taken hold of on the face itself: the frame is not in the way.
    let (from, to) = (fx.on_picture(0.3, 0.44), fx.on_picture(0.3, 0.38));
    fx.act(|window, cx| window.drag(from, to, cx));
    let after = fx.read(|view| view.viewer.as_ref().unwrap().bounds.get());
    assert_ne!(before.origin, after.origin, "the picture moved");
    assert_frame(fx.frame(0), [left, top, right, bottom], "moved");
    fx.act(|window, cx| window.press("secondary-0", cx));

    // Turned with the photo: what was at the left is at the top.
    fx.act(|window, cx| window.click("rotate-cw", cx));
    let turned = [1. - bottom, left, 1. - top, right];
    assert_frame(fx.frame(0), turned, "turned in Mosaic");
    fx.act(|window, cx| window.click("rotate-ccw", cx));

    // Alone on the screen the photo has no frames, as in Picasa.
    fx.act(|window, cx| window.press("f11", cx));
    assert!(fx.read(|view| view.show.is_some()));
    assert_eq!(fx.frame(0), None);
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.frame(0).is_some());

    // The button puts them away, and that is remembered.
    fx.act(|window, cx| window.click("face-boxes", cx));
    assert_eq!(fx.frame(0), None);
    let settings = std::fs::read_to_string(fx.dir.join("state/settings.ini")).unwrap();
    assert!(settings.contains("faces=no\n"), "{settings}");
    fx.act(|window, cx| window.click("face-boxes", cx));
    assert!(fx.frame(0).is_some());

    // Cropped to the middle: the face inside is where the crop leaves it,
    // the one outside is listed but has no frame.
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.faces(), [Some("Maria Simó".to_owned()), None]);
    let inside = (0.5 - 0.125) / 0.75;
    let end = (0.7 - 0.125) / 0.75;
    assert_frame(fx.frame(0), [inside, inside, end, end], "cropped");
    assert_eq!(fx.frame(1), None);
    fx.shot("41-face-box-in-a-crop");

    // Turned by the ini, a quarter clockwise.
    fx.act(|window, cx| window.press("right", cx));
    fx.act(|window, cx| window.press("right", cx));
    assert_frame(fx.frame(0), [0.58, 0.58, 0.82, 0.82], "rotate(1)");

    // Turned by the camera: the rectangle is of the file as it is stored.
    fx.act(|window, cx| window.press("escape", cx));
    fx.open("Varis", 0);
    let open = fx.read(|view| {
        let viewer = view.viewer.as_ref().unwrap();
        (
            view.library.photo(viewer.id).file_name.clone(),
            viewer.pixels,
        )
    });
    // Stored standing up, 150 by 200, and shown lying down.
    assert_eq!(open, ("de_costat.jpg".to_owned(), Some((200, 150))));
    assert_eq!(fx.faces(), [Some("Joan".to_owned())]);
    assert_frame(fx.frame(0), [0.58, 0.58, 0.82, 0.82], "EXIF orientation 6");
    fx.shot("42-face-box-on-a-turned-photo");
    assert_eq!(fx.error(), None);
}

#[test]
fn the_people_panel_names_adds_and_removes_faces() {
    let mut fx = Fixture::with_faces("ui-people-panel");
    fx.open("Estiu a la Costa Brava", 0);
    // The panel takes the place of the Tags panel.
    fx.act(|window, cx| window.press("secondary-t", cx));
    fx.act(|window, cx| window.click("people", cx));
    assert!(fx.read(|view| view.settings.people_panel && !view.settings.tags_panel));
    assert_eq!(fx.fields(), ["Maria Simó"]);

    // Typing offers the people there are, those starting with it first.
    fx.type_name(0, "jo");
    let offered = fx.read(|view| view.suggestions("jo", Some("Maria Simó"), &[]));
    assert_eq!(offered, ["Joan"]);
    fx.shot("43-people-panel");
    // Picking one names the face: with the id this folder would use for
    // them, and Maria's line goes with her last face here... which this
    // is not, so it stays.
    fx.act(|window, cx| window.click(("face-suggestion", 0usize), cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.faces(), [Some("Joan".to_owned())]);
    assert_eq!(fx.fields(), ["Joan"]);
    assert_eq!(
        fx.section("2011 Estiu", "foto_01.jpg"),
        "star=yes\r\nalbums=abc\r\nfaces=rect64(3f845bcb59418507),aa11\r\n"
    );
    let ini = fx.ini("2011 Estiu");
    assert!(
        ini.contains(&format!(
            "[Contacts2]\r\n{MARIA}=Maria;;\r\naa11=Joan;;\r\n"
        )),
        "{ini}"
    );
    assert_eq!(fx.people_file(), "[Contacts2]\naa11=Joan;;\n");
    assert_eq!(
        fx.people(),
        [
            ("Joan".to_owned(), 4),
            ("Maria Simó".to_owned(), 2),
            ("Pere".to_owned(), 1)
        ]
    );

    // A name nobody has makes a person, with an id of Picasa's kind.
    fx.type_name(0, " Anna  Puig ");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.faces(), [Some("Anna Puig".to_owned())]);
    let anna = fx.read(|view| view.library.contacts_of("Anna Puig"));
    let [anna] = anna.as_slice() else {
        panic!("one id: {anna:?}");
    };
    assert!(anna.len() <= 16 && anna.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        fx.section("2011 Estiu", "foto_01.jpg"),
        format!("star=yes\r\nalbums=abc\r\nfaces=rect64(3f845bcb59418507),{anna}\r\n")
    );
    // Joan's line went with his only face here; the rest is as it was.
    let ini = fx.ini("2011 Estiu");
    assert!(
        ini.contains(&format!(
            "[Contacts2]\r\n{MARIA}=Maria;;\r\n{anna}=Anna Puig;;\r\n"
        )),
        "{ini}"
    );
    assert_eq!(
        fx.people_file(),
        format!("[Contacts2]\naa11=Joan;;\n{anna}=Anna Puig;;\n")
    );
    // What the Properties tab says of the photo follows.
    let id = fx.read(|view| view.viewer.as_ref().unwrap().id);
    assert_eq!(
        fx.read(|view| view.library.info(id).people.clone()),
        ["Anna Puig"]
    );

    // Capitals aside, a typed name is the person there already is.
    fx.type_name(0, "maria simó");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.fields(), ["Maria Simó"]);
    assert!(
        fx.section("2011 Estiu", "foto_01.jpg")
            .ends_with(&format!("faces=rect64(3f845bcb59418507),{MARIA}\r\n"))
    );
    // An emptied field changes nothing.
    fx.type_name(0, "");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.fields(), ["Maria Simó"]);
}

#[test]
fn faces_lose_their_names_and_people_stay_known() {
    let mut fx = Fixture::with_faces("ui-people-unnamed");
    fx.open("Estiu a la Costa Brava", 1);
    fx.act(|window, cx| window.click("people", cx));
    // A face nobody named, of a photo cropped so that it does not show.
    assert_eq!(fx.fields(), ["Maria Simó", ""]);
    fx.type_name(1, "Pere");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(
        fx.faces(),
        [Some("Maria Simó".to_owned()), Some("Pere".to_owned())]
    );
    assert!(
        fx.section("2011 Estiu", "foto_02.jpg")
            .starts_with(&format!(
                "faces={},{MARIA};{},cc33\r\n",
                rect(0.5, 0.5, 0.7, 0.7),
                rect(0.0, 0.0, 0.1, 0.1)
            )),
        "{}",
        fx.ini("2011 Estiu")
    );

    // Picasa's X takes the name off, and the face stays where Picasa
    // marked it, as a face of nobody. Maria has other faces in the folder.
    let named = fx.section("2011 Estiu", "foto_02.jpg");
    fx.act(|window, cx| window.click(("face-remove", 0usize), cx));
    assert_eq!(fx.faces(), [None, Some("Pere".to_owned())]);
    assert_eq!(fx.fields(), ["", "Pere"]);
    assert_eq!(
        fx.section("2011 Estiu", "foto_02.jpg"),
        named.replace(MARIA, "ffffffffffffffff")
    );
    assert!(fx.ini("2011 Estiu").contains(&format!("{MARIA}=Maria;;")));
    assert!(fx.frame(0).is_some(), "still framed, without a name");
    assert_eq!(fx.people()[1], ("Maria Simó".to_owned(), 2));
    // Named again, it is written as it was before.
    fx.type_name(0, "maria simó");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.section("2011 Estiu", "foto_02.jpg"), named);
    assert_eq!(fx.people()[1], ("Maria Simó".to_owned(), 3));

    // Pere's only face here: his line in this folder goes with the name.
    fx.act(|window, cx| window.click(("face-remove", 1usize), cx));
    let unnamed = named.replace("cc33", "ffffffffffffffff");
    assert_eq!(fx.section("2011 Estiu", "foto_02.jpg"), unnamed);
    assert!(!fx.ini("2011 Estiu").contains("cc33"));
    // On a face without a name the X is Picasa's "ignore". The face
    // leaves the ini at once, without a question: the list of what was
    // ignored keeps its rectangle, and that it was the ini's.
    fx.act(|window, cx| window.click(("face-remove", 1usize), cx));
    assert_eq!(fx.faces(), [Some("Maria Simó".to_owned())]);
    let without = format!(
        "faces={},{MARIA}\r\ncaption=A la platja\r\nfilters=crop64=1,20002000e000e000;enhance=1;\r\n",
        rect(0.5, 0.5, 0.7, 0.7)
    );
    assert_eq!(fx.section("2011 Estiu", "foto_02.jpg"), without);
    let photo = fx.dir.join("photos").join("2011 Estiu").join("foto_02.jpg");
    let corner = Rect64::from_fractions(0.0, 0.0, 0.1, 0.1).to_hex();
    assert_eq!(
        fx.ignored_file(),
        format!("{corner}+ini\t{}\n", photo.display())
    );
    fx.shot("51-ignored-face");
    // The panel lists it, and has it back: in the ini, as it was.
    fx.act(|window, cx| window.click(("face-restore", 0usize), cx));
    assert_eq!(fx.faces(), [Some("Maria Simó".to_owned()), None]);
    assert_eq!(fx.section("2011 Estiu", "foto_02.jpg"), unnamed);
    assert_eq!(fx.ignored_file(), "");
    fx.act(|window, cx| window.click(("face-remove", 1usize), cx));
    assert_eq!(fx.section("2011 Estiu", "foto_02.jpg"), without);
    assert_eq!(fx.error(), None);

    // Over the thumbnails the panel says who is in the selected photos.
    fx.act(|window, cx| window.press("escape", cx));
    fx.select("Estiu a la Costa Brava", &[0, 3]);
    assert_eq!(
        fx.read(MosaicApp::target_people),
        [("Maria Simó".to_owned(), 2)]
    );
    fx.shot("44-people-of-the-selection");
    // The panel is still there on the next start.
    let mut fx = fx.restart();
    assert!(fx.read(|view| view.settings.people_panel));
    assert_eq!(
        fx.read(|view| view.library.people().to_vec()),
        ["Joan", "Maria Simó", "Pere"],
        "a person stays known without a face"
    );
}

#[test]
fn a_face_is_added_by_drawing_a_box_and_naming_it() {
    let mut fx = Fixture::with_faces("ui-face-by-hand");
    // A photo the ini turns a quarter clockwise, zoomed into.
    fx.open("Estiu a la Costa Brava", 3);
    fx.act(|window, cx| window.click("people", cx));
    fx.act(|window, cx| {
        window.scroll("picture", ScrollDelta::Lines(point(0., 2.)), cx);
    });
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().zoom.is_some()));

    // Like the other tools that put something on the picture, this one
    // shows it whole and leaves the zoom alone.
    fx.act(|window, cx| window.click("face-add", cx));
    assert!(fx.read(|view| matches!(
        view.viewer.as_ref().unwrap().tool,
        Some(Tool::Face { rect: None, .. })
    )));
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().zoom.is_none()));
    fx.act(|window, cx| {
        window.scroll("picture", ScrollDelta::Lines(point(0., 2.)), cx);
    });
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().zoom.is_none()));
    fx.act(|window, _| assert!(window.try_find("new-face-name").is_none()));

    // A click without a drag draws nothing.
    let at = fx.on_picture(0.5, 0.5);
    fx.act(|window, cx| window.drag(at, at, cx));
    assert_eq!(fx.drawn_box(), None);

    let (from, to) = (fx.on_picture(0.2, 0.5), fx.on_picture(0.6, 0.9));
    fx.act(|window, cx| window.drag(from, to, cx));
    let drawn = fx.drawn_box().expect("a box");
    for (a, b) in drawn.iter().zip([0.2, 0.5, 0.6, 0.9]) {
        assert!((a - b).abs() < 0.01, "{drawn:?}");
    }
    // The field for the name is ready to be typed in.
    fx.act(|window, cx| window.input("jo", cx));
    assert_eq!(fx.read(|view| view.suggestions("jo", None, &[])), ["Joan"]);
    fx.shot("45-add-a-person-manually");
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("Bernat", cx));
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.error(), None);
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().tool.is_none()));
    assert_eq!(
        fx.faces(),
        [Some("Maria Simó".to_owned()), Some("Bernat".to_owned())]
    );

    // Written for the file as it is stored: the photo is shown a quarter
    // turn clockwise, so the left of the screen is the bottom of the file.
    let meta = FolderMeta::parse(fx.ini("2011 Estiu").as_bytes());
    let faces = meta.image("foto_04.jpg").unwrap().faces();
    assert_eq!(faces.len(), 2);
    let bernat = fx.read(|view| view.library.contacts_of("Bernat"));
    assert_eq!(std::slice::from_ref(&faces[1].contact_id), bernat);
    let (left, top, right, bottom) = faces[1].rect.to_fractions();
    for (a, b) in [left, top, right, bottom].iter().zip([0.5, 0.4, 0.9, 0.8]) {
        assert!((a - b).abs() < 0.01, "{:?}", faces[1].rect);
    }
    let section = fx.section("2011 Estiu", "foto_04.jpg");
    assert_eq!(
        section,
        format!(
            "faces={},{MARIA};{},{}\r\nalbums=abc\r\nrotate=rotate(1)\r\n",
            rect(0.58, 0.18, 0.82, 0.42),
            faces[1].rect,
            bernat[0]
        )
    );
    let ini = fx.ini("2011 Estiu");
    assert!(
        ini.contains(&format!(
            "[Contacts2]\r\n{MARIA}=Maria;;\r\n{}=Bernat;;\r\n",
            bernat[0]
        )),
        "{ini}"
    );
    // And framed where it was drawn.
    assert_frame(fx.frame(1), [0.2, 0.5, 0.6, 0.9], "drawn by hand");
    fx.shot("46-face-added");

    // A name can also be picked, and Escape leaves the tool.
    fx.act(|window, cx| window.click("face-add", cx));
    let (from, to) = (fx.on_picture(0.7, 0.1), fx.on_picture(0.9, 0.3));
    fx.act(|window, cx| window.drag(from, to, cx));
    fx.act(|window, cx| window.input("ber", cx));
    fx.act(|window, cx| window.click(("face-suggestion", 20usize), cx));
    assert_eq!(fx.faces().len(), 3);
    assert_eq!(fx.read(|view| view.library.contacts_of("Bernat")), bernat);
    fx.act(|window, cx| window.click("face-add", cx));
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().tool.is_none()));
    assert_eq!(fx.faces().len(), 3);

    // The filter for photos with faces and the search know at once.
    fx.act(|window, cx| window.press("escape", cx));
    fx.update(|view, _, cx| view.change_filter(cx, |filter| filter.query = "bernat".into()));
    let found: usize = fx.read(|view| {
        let folders = view.library.collections.iter();
        folders
            .filter(|c| c.kind == Kind::Folder)
            .map(|c| c.photos.len())
            .sum()
    });
    assert_eq!(found, 1);
}

#[test]
fn people_are_renamed_merged_and_removed() {
    let mut fx = Fixture::with_faces("ui-people");
    assert_eq!(
        fx.people(),
        [
            ("Joan".to_owned(), 3),
            ("Maria Simó".to_owned(), 3),
            ("Pere".to_owned(), 1)
        ]
    );
    // Renamed under both ids Picasa knew him by, in each folder's ini.
    fx.update(|_, window, cx| MosaicApp::rename_person_dialog("Joan", window, cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("Joan Vila", cx));
    fx.shot("47-rename-person");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.people()[0], ("Joan Vila".to_owned(), 3));
    assert_eq!(
        fx.ini("Varis"),
        format!(
            "[Contacts2]\r\ndd44=Joan Vila;;\r\n[de_costat.jpg]\r\nfaces={},dd44\r\n",
            rect(0.58, 0.18, 0.82, 0.42)
        )
    );
    assert!(
        fx.ini("2014 Nadal")
            .contains("[Contacts2]\r\naa11=Joan Vila;;\r\ncc33=Pere;;\r\n")
    );
    assert_eq!(
        fx.people_file(),
        "[Contacts2]\naa11=Joan Vila;;\ndd44=Joan Vila;;\n"
    );

    // A name given here wins over the one Picasa's own list has.
    fx.update(|view, window, cx| view.rename_person("Maria Simó", "Maria S.", window, cx));
    assert_eq!(fx.people()[1], ("Maria S.".to_owned(), 3));
    assert!(
        fx.ini("2011 Estiu")
            .contains(&format!("{MARIA}=Maria S.;;\r\n"))
    );

    // Renamed to somebody else's name, Picasa asked whether to merge.
    fx.update(|_, window, cx| MosaicApp::rename_person_dialog("Pere", window, cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("joan vila", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.people().len(), 3, "not before the answer");
    fx.shot("48-merge-people");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(
        fx.people(),
        [("Joan Vila".to_owned(), 3), ("Maria S.".to_owned(), 3)]
    );
    // Pere's face is Joan's now, under the id this folder has for Joan.
    assert_eq!(
        fx.ini("2014 Nadal"),
        "[Picasa]\r\nname=Nadal 2014\r\ndate=42000.000000\r\n\
         [Contacts2]\r\naa11=Joan Vila;;\r\n\
         [foto_01.jpg]\r\nfaces=rect64(1000100040004000),aa11\r\n\
         [foto_02.jpg]\r\nfaces=rect64(1000100040004000),aa11;rect64(8000800090009000),aa11\r\n"
    );

    // Removed, his faces lose their name and stay as faces of nobody.
    fx.open("Joan Vila", 0);
    fx.update(|view, window, cx| view.remove_person_dialog("Joan Vila", window, cx));
    fx.shot("49-remove-person");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert!(fx.read(|view| view.viewer.is_none()));
    assert_eq!(fx.people(), [("Maria S.".to_owned(), 3)]);
    assert_eq!(
        fx.ini("2014 Nadal"),
        "[Picasa]\r\nname=Nadal 2014\r\ndate=42000.000000\r\n\
         [foto_01.jpg]\r\nfaces=rect64(1000100040004000),ffffffffffffffff\r\n\
         [foto_02.jpg]\r\nfaces=rect64(1000100040004000),ffffffffffffffff;\
         rect64(8000800090009000),ffffffffffffffff\r\n"
    );
    assert_eq!(
        fx.ini("Varis"),
        format!(
            "[de_costat.jpg]\r\nfaces={},ffffffffffffffff\r\n",
            rect(0.58, 0.18, 0.82, 0.42)
        )
    );
    assert_eq!(
        fx.people_file(),
        format!("[Contacts2]\n{MARIA}=Maria S.;;\n")
    );
    assert_eq!(fx.read(|view| view.library.photo_count()), 29);
    // Photos with faces are still that without a name on them, and a
    // face of nobody makes no person.
    fx.act(|window, cx| window.click("filter-faces", cx));
    let shown: usize = fx.read(|view| {
        let folders = view.library.collections.iter();
        folders
            .filter(|c| c.kind == Kind::Folder)
            .map(|c| c.photos.len())
            .sum()
    });
    assert_eq!(shown, 6);

    // All of it is still so on the next start.
    let mut fx = fx.restart();
    assert_eq!(fx.people(), [("Maria S.".to_owned(), 3)]);
    let _ = show(&mut fx, "Maria S.");
}

#[test]
fn a_right_click_on_a_person_offers_what_can_be_done_to_them() {
    let mut fx = Fixture::with_faces("ui-person-menu");
    let row = fx.read(|view| {
        let joan = view.library.position(&Key::Person("Joan".into()));
        let rows = view.sidebar_rows.iter();
        rows.clone()
            .position(|row| row.collection() == joan)
            .unwrap()
    });
    fx.act(|window, cx| window.right_click(("sidebar-row", row), cx));
    let offered = fx
        .cx
        .update_window(fx.window, |_, window, _| {
            ["Rename Person…", "Remove Person…"]
                .map(|label| window.try_find_by_label(label).is_some())
        })
        .unwrap();
    assert_eq!(offered, [true; 2]);
    fx.shot("50-person-menu");
    fx.act(|window, cx| window.press("escape", cx));
}

#[test]
fn a_click_in_the_people_panel_is_not_a_click_on_the_filmstrip() {
    // A folder with more photos than the strip above the picture has
    // room for, and a face nobody named in one in the middle of it.
    let dir = temp_dir("ui-people-strip");
    build_library(&dir.join("photos"));
    let ini = dir.join("photos/2014 Nadal/.picasa.ini");
    let text = std::fs::read_to_string(&ini).unwrap();
    let face = rect(0.4, 0.4, 0.6, 0.6);
    let text = format!("{text}[foto_08.jpg]\r\nfaces={face},ffffffffffffffff\r\n");
    std::fs::write(&ini, text).unwrap();
    let mut fx = Fixture::start(dir);
    let photo = fx.dir.join("photos/2014 Nadal/foto_08.jpg");
    let (key, path) = (fx.folder_key("2014 Nadal"), photo.clone());
    fx.update(move |view, window, cx| {
        let id = view.library.id_of(&path).unwrap();
        view.open_viewer(key, id, window, cx);
    });
    fx.act(|window, cx| window.click("people", cx));
    let open = |fx: &mut Fixture| {
        fx.read(|view| {
            let viewer = view.viewer.as_ref().expect("a photo is open");
            view.library.photo(viewer.id).path.clone()
        })
    };
    assert_eq!(open(&mut fx), photo);
    assert_eq!(fx.faces(), [None]);

    // No thumbnail of the strip reaches beside the picture's own part
    // of the window, where the panel is.
    let mut field = Bounds::default();
    let mut strip = Vec::new();
    fx.act(|window, _| {
        field = window.find(("face-name", 0usize)).bounds();
        strip = (0..14usize)
            .filter_map(|at| Some(window.try_find(("strip", at))?.bounds()))
            .collect();
    });
    assert!(strip.len() > 3, "{strip:?}");
    let panel = field.origin.x - px(60.);
    for thumbnail in &strip {
        assert!(
            thumbnail.origin.x + thumbnail.size.width <= panel,
            "{thumbnail:?} reaches the panel at {panel:?}"
        );
    }

    // Wherever the field is clicked, it takes the click: the photo
    // stays, and what is typed is the name.
    let width = f32::from(field.size.width);
    for across in [2., width / 4., width / 2., width - 2.] {
        fx.act(|window, cx| {
            window.click_at(("face-name", 0usize), point(px(across), px(6.)), cx);
        });
        assert_eq!(
            open(&mut fx),
            photo,
            "clicked {across} pixels into the field"
        );
        let view = fx.view.clone();
        let mut focused = false;
        fx.act(|window, cx| {
            let input = view.read(cx).viewer.as_ref().unwrap().faces[0]
                .input
                .clone();
            focused = input.focus_handle(cx).is_focused(window);
        });
        assert!(focused, "clicked {across} pixels into the field");
    }
    // Nor is it a click on the picture, zoomed until it is far larger
    // than its part of the window: nothing is moved or drawn on it.
    fx.update(|view, window, cx| view.set_zoom(Some(4.), None, window, cx));
    let placed = |fx: &mut Fixture| {
        fx.read(|view| {
            let viewer = view.viewer.as_ref().unwrap();
            (viewer.pan, viewer.pan_from.is_some(), viewer.tool.is_some())
        })
    };
    let before = placed(&mut fx);
    fx.act(|window, cx| {
        window.click_at(("face-name", 0usize), point(px(2.), px(6.)), cx);
    });
    assert_eq!(placed(&mut fx), before);
    assert_eq!(open(&mut fx), photo);
    fx.act(|window, cx| window.input("Pere", cx));
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.faces(), [Some("Pere".to_owned())]);
    assert_eq!(open(&mut fx), photo);
}
