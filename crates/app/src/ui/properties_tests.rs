//! Picasa's Properties panel and its histogram box, on the usual library
//! with a photo in it as a camera writes one.

use gpui_kit::Entity;
use gpui_kit::component::input::InputState;
use gpui_kit::test::TestWindowExt as _;
use mosaic_library::fixtures;
use mosaic_library::properties::{self, Field};

use super::MosaicApp;
use super::tests::{Fixture, build_library, show};
use crate::i18n;
use crate::model::tests::temp_dir;

/// Named to come first in its folder.
const CAMERA: &str = "DSCN0158.JPG";

impl Fixture {
    /// The usual library, with the photo of a camera first in "Varis".
    fn with_camera(name: &str) -> Self {
        let dir = temp_dir(name);
        build_library(&dir.join("photos"));
        let picture = image::open(dir.join("photos/Varis/foto_01.jpg")).unwrap();
        let jpeg = fixtures::camera_jpeg(&picture.to_rgb8());
        std::fs::write(dir.join("photos/Varis").join(CAMERA), jpeg).unwrap();
        Self::start(dir)
    }

    fn typed(&mut self, field: impl FnOnce(&MosaicApp) -> Entity<InputState>) -> String {
        let view = self.view.clone();
        self.cx
            .update(|cx| field(view.read(cx)).read(cx).value().to_string())
    }

    fn properties(&mut self) -> (String, Vec<(String, String)>) {
        self.read(MosaicApp::properties_listed)
    }

    /// Which of the panels on the right are shown: Properties, Tags,
    /// People.
    fn panels(&mut self) -> [bool; 3] {
        self.read(|view| {
            let settings = &view.settings;
            [
                settings.properties_panel,
                settings.tags_panel,
                settings.people_panel,
            ]
        })
    }

    /// The histogram as it is drawn, if it is shown.
    fn plot(&mut self) -> Option<Vec<u8>> {
        self.read(|view| {
            let plot = view.viewer.as_ref()?.histogram.as_ref()?;
            plot.as_bytes(0).map(<[u8]>::to_vec)
        })
    }
}

/// Whether every point of a histogram is grey: the three shapes are one.
fn all_grey(plot: &[u8]) -> bool {
    let mut points = plot.as_chunks::<4>().0.iter();
    points.all(|[blue, green, red, _]| blue == green && green == red)
}

fn said<'a>(rows: &'a [(String, String)], label: &str) -> Option<&'a str> {
    let row = rows.iter().find(|(name, _)| name == label)?;
    Some(row.1.as_str())
}

fn labels(rows: &[(String, String)]) -> Vec<&str> {
    rows.iter().map(|(label, _)| label.as_str()).collect()
}

#[test]
fn every_property_has_its_text() {
    for field in Field::ALL {
        let key = format!("properties.field.{}", field.key());
        assert!(i18n::lookup(&key).is_some(), "{key}");
    }
    for term in properties::terms() {
        let key = format!("properties.term.{term}");
        assert!(i18n::lookup(&key).is_some(), "{key}");
    }
}

#[test]
fn the_properties_panel_lists_what_the_selection_is() {
    let mut fx = Fixture::with_camera("ui-properties");
    show(&mut fx, "Varis");
    assert_eq!(fx.panels(), [false, false, false]);

    // Nothing is selected: the folder being looked at.
    fx.act(|window, cx| window.click("properties", cx));
    assert_eq!(fx.panels(), [true, false, false]);
    let (name, rows) = fx.properties();
    assert_eq!(name, "Varis");
    assert_eq!(labels(&rows), ["Location", "Pictures", "File Size"]);
    let folder = fx.dir.join("photos").join("Varis").display().to_string();
    assert_eq!(said(&rows, "Location"), Some(folder.as_str()));
    assert_eq!(said(&rows, "Pictures"), Some("6"));
    fx.shot("80-properties-folder");

    // One photo: what its file says, in Picasa's order and words.
    let thumb = fx.thumb("Varis", 0);
    fx.act(|window, cx| window.click(thumb, cx));
    let (name, rows) = fx.properties();
    assert_eq!(name, CAMERA);
    assert_eq!(
        labels(&rows)[..16],
        [
            "Location",
            "File Size",
            "Dimensions",
            "Camera Make",
            "Camera Model",
            "Camera Date",
            "Digitized Date",
            "Modified Date",
            "File Date",
            "Orientation",
            "Flash",
            "Focal Length",
            "Focal Length in 35mm Film",
            "Exposure Time",
            "F Number",
            "ISO",
        ]
    );
    assert_eq!(said(&rows, "Location"), Some(folder.as_str()));
    assert_eq!(said(&rows, "Dimensions"), Some("150 × 200 pixels"));
    assert_eq!(said(&rows, "Camera Model"), Some("COOLPIX S210"));
    assert_eq!(said(&rows, "Camera Date"), Some("2012:07:03 19:47:52"));
    assert_eq!(said(&rows, "Orientation"), Some("Normal"));
    assert_eq!(said(&rows, "Flash"), Some("Not Used"));
    assert_eq!(said(&rows, "Exposure Time"), Some("0.00375657s (1/266)"));
    assert_eq!(said(&rows, "F Number"), Some("f/3.1"));
    assert_eq!(said(&rows, "Metering Mode"), Some("Matrix"));
    assert_eq!(said(&rows, "Exposure Program"), Some("Program"));
    assert_eq!(said(&rows, "Resolution Unit"), Some("Inches"));
    fx.shot("81-properties-photo");

    // A picture no camera made lists only what it has.
    let thumb = fx.thumb("Varis", 1);
    fx.act(|window, cx| window.click(thumb, cx));
    let (name, rows) = fx.properties();
    assert_eq!(name, "foto_01.jpg");
    assert_eq!(
        labels(&rows),
        [
            "Location",
            "File Size",
            "Dimensions",
            "File Date",
            "JPEG Quality"
        ]
    );

    // Several: how many they are, where, and how much they take.
    let shift = gpui_kit::Modifiers {
        shift: true,
        ..Default::default()
    };
    let thumb = fx.thumb("Varis", 3);
    fx.act(|window, cx| window.click_with_modifiers(thumb, shift, cx));
    let (name, rows) = fx.properties();
    assert_eq!(name, "3 pictures");
    assert_eq!(labels(&rows), ["Location", "File Size"]);

    // Open, the panel stays and is about the open photo.
    let thumb = fx.thumb("Varis", 0);
    fx.act(|window, cx| window.double_click(thumb, cx));
    assert_eq!(fx.viewed().as_deref(), Some(CAMERA));
    let (name, rows) = fx.properties();
    assert_eq!(name, CAMERA);
    assert_eq!(said(&rows, "ISO"), Some("64"));
    fx.act(|window, cx| window.press("right", cx));
    let (name, rows) = fx.properties();
    assert_eq!(name, "foto_01.jpg");
    assert_eq!(said(&rows, "ISO"), None);
    fx.shot("82-properties-open");

    // The cross in its corner closes it.
    fx.act(|window, cx| window.click("properties-close", cx));
    assert_eq!(fx.panels(), [false, false, false]);
}

#[test]
fn the_panels_on_the_right_take_each_others_place() {
    let mut fx = Fixture::with_camera("ui-properties-place");
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [true, false, false]);
    fx.act(|window, cx| window.click("tags", cx));
    assert_eq!(fx.panels(), [false, true, false]);
    fx.act(|window, cx| window.click("properties", cx));
    assert_eq!(fx.panels(), [true, false, false]);
    fx.act(|window, cx| window.click("people", cx));
    assert_eq!(fx.panels(), [false, false, true]);
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [true, false, false]);
    // Which one it was is remembered.
    let mut fx = fx.restart();
    assert_eq!(fx.panels(), [true, false, false]);
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [false, false, false]);

    // Properties in the menu of a right click shows it, and leaves it
    // shown.
    fx.update(MosaicApp::show_properties_panel);
    fx.update(MosaicApp::show_properties_panel);
    assert_eq!(fx.panels(), [true, false, false]);
}

#[test]
fn alt_enter_in_a_field_or_a_menu_is_not_the_apps() {
    let mut fx = Fixture::with_camera("ui-properties-keys");
    let row = show(&mut fx, "Varis");
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 1), cx));
    let selected = fx.read(|view| view.selected.clone());

    // In the field of the Tags panel, whose place Properties would take
    // with the tag half typed.
    fx.act(|window, cx| window.click("tags", cx));
    fx.type_in(|view| view.new_tag.clone(), "mar");
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [false, true, false]);
    assert_eq!(fx.typed(|view| view.new_tag.clone()), "mar");
    assert_eq!(fx.viewed(), None);
    assert_eq!(fx.read(|view| view.selected.clone()), selected);
    assert!(!fx.asks());
    // Out of the field the key is the app's again.
    fx.act(|window, cx| window.press("escape", cx));
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [true, false, false]);
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [false, false, false]);

    // In the caption of an open photo.
    fx.act(|window, cx| window.double_click(("thumb", row * 1000 + 1), cx));
    fx.type_in(|view| view.photo_caption.clone(), "ab");
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [false, false, false]);
    assert_eq!(fx.viewed().as_deref(), Some("foto_01.jpg"));
    assert!(!fx.asks());
    fx.act(|window, cx| window.press("escape", cx));

    // In an open menu.
    fx.act(|window, cx| window.click("menu-view", cx));
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [false, false, false]);
    assert_eq!(fx.viewed().as_deref(), Some("foto_01.jpg"));
    assert!(!fx.asks());
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_01.jpg"));
    fx.act(|window, cx| window.press("alt-enter", cx));
    assert_eq!(fx.panels(), [true, false, false]);
    assert_eq!(fx.viewed().as_deref(), Some("foto_01.jpg"));
}

#[test]
fn the_histogram_is_of_the_picture_as_shown_and_follows_its_edits() {
    let mut fx = Fixture::with_camera("ui-histogram");
    fx.open("Varis", 0);
    assert_eq!(fx.viewed().as_deref(), Some(CAMERA));
    assert_eq!(fx.plot(), None);
    assert!(fx.read(|view| view.camera_lines().0.is_empty()));

    fx.act(|window, cx| window.click("histogram", cx));
    assert!(fx.read(|view| view.settings.histogram));
    let plain = fx.plot().expect("a histogram");
    assert!(!all_grey(&plain));
    // The camera is named under it, as Picasa set it out, without the
    // Properties panel being shown.
    assert_eq!(fx.panels(), [false, false, false]);
    let (left, right) = fx.read(MosaicApp::camera_lines);
    assert_eq!(
        left,
        [
            "NIKON COOLPIX S210",
            "Focal Length: 6.3mm",
            "(35mm equivalent: 38mm)"
        ]
    );
    assert_eq!(right, ["1/266s", "f/3.1", "ISO: 64"]);
    fx.shot("83-histogram");

    // An edit changes it at once: in black and white the three are one.
    fx.act(|window, cx| window.click("tab-effects", cx));
    fx.act(|window, cx| window.click("effect-bw", cx));
    assert_eq!(fx.section("Varis", CAMERA), "filters=bw=1;\r\n");
    let grey = fx.plot().expect("a histogram");
    assert_ne!(grey, plain);
    assert!(all_grey(&grey));
    fx.shot("84-histogram-edited");
    fx.act(|window, cx| window.click("undo", cx));
    assert_eq!(fx.plot(), Some(plain.clone()));

    // A slider is followed while it is dragged, before anything is
    // written.
    fx.act(|window, cx| window.click("tab-basic", cx));
    let drag = |fx: &mut Fixture, value: f32, released: bool| {
        fx.update(|view, window, cx| {
            let knob = super::edit::Knob::Fill;
            view.knob(knob)
                .update(cx, |slider, cx| slider.set_value(value, window, cx));
            view.on_knob(knob, value, released, window, cx);
        });
    };
    drag(&mut fx, 0.8, false);
    assert_eq!(fx.section("Varis", CAMERA), "redo=bw=1;\r\n");
    let lit = fx.plot().expect("a histogram");
    assert_ne!(lit, plain);
    drag(&mut fx, 0., true);
    assert_eq!(fx.plot(), Some(plain.clone()));

    // Another photo has its own, and no camera to name.
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_01.jpg"));
    assert!(fx.read(|view| view.camera_lines().0.is_empty()));
    fx.act(|window, cx| window.press("right", cx));
    let other = fx.plot().expect("a histogram");
    assert_ne!(other, plain);

    // Hidden, nothing is counted; it is remembered either way.
    fx.act(|window, cx| window.click("histogram", cx));
    assert_eq!(fx.plot(), None);
    fx.act(|window, cx| window.click("histogram", cx));
    assert_eq!(fx.plot(), Some(other));
    let mut fx = fx.restart();
    assert!(fx.read(|view| view.settings.histogram));
    fx.open("Varis", 1);
    assert_ne!(fx.plot(), None);
}
