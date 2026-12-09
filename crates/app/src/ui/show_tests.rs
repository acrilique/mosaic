//! Zoom, full screen and the slideshow, driven through the window like the
//! tests beside these.

use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{ScrollDelta, point, px};

use super::MosaicApp;
use super::tests::{Fixture, build_library, show};
use crate::model::tests::temp_dir;

/// Larger than the picture ordinary viewing works on.
const LARGE: (u32, u32) = (2600, 1950);

impl Fixture {
    /// A library with one photo large enough to be worth zooming into,
    /// open on that photo.
    fn with_large_photo(name: &str) -> Self {
        let dir = temp_dir(name);
        build_library(&dir.join("photos"));
        let small = image::open(dir.join("photos/Varis/foto_01.jpg")).unwrap();
        small
            .resize_exact(LARGE.0, LARGE.1, image::imageops::FilterType::Triangle)
            .save(dir.join("photos/Varis/foto_00.jpg"))
            .unwrap();
        let mut fx = Self::start(dir);
        fx.open("Varis", 0);
        assert_eq!(fx.file(), "foto_00.jpg");
        fx
    }

    fn file(&mut self) -> String {
        self.read(|view| {
            let viewer = view.viewer.as_ref().expect("viewer open");
            view.library.photo(viewer.id).file_name.clone()
        })
    }

    fn zoom(&mut self) -> Option<f32> {
        self.read(|view| view.viewer.as_ref().unwrap().zoom)
    }

    fn pan(&mut self) -> (f32, f32) {
        self.read(|view| view.viewer.as_ref().unwrap().pan)
    }

    /// Where the picture is drawn: its middle and its width.
    fn drawn(&mut self) -> (f32, f32, f32) {
        let bounds = self.read(|view| view.viewer.as_ref().unwrap().bounds.get());
        let middle = bounds.center();
        (
            f32::from(middle.x),
            f32::from(middle.y),
            f32::from(bounds.size.width),
        )
    }

    /// How wide the picture given to the screen is, in its own pixels.
    fn rendered_width(&mut self) -> i32 {
        self.read(|view| {
            let image = view.viewer.as_ref().unwrap().image.clone();
            image.expect("drawn").size(0).width.0
        })
    }

    fn wheel(&mut self, lines: f32) {
        self.act(|window, cx| {
            window.scroll("picture", ScrollDelta::Lines(point(0., lines)), cx);
        });
    }

    /// Lets time pass for the slideshow, which the tests' clock only does
    /// when told to.
    pub(super) fn wait(&mut self, time: Duration) {
        self.cx.advance_clock(time);
        self.settle();
    }

    fn playing(&mut self) -> bool {
        self.read(|view| view.show.as_ref().is_some_and(|show| show.playing))
    }

    /// Screen pixels for each of the window's own units.
    fn scale(&mut self) -> f32 {
        let mut scale = 1.;
        self.act(|window, _| scale = window.scale_factor());
        scale
    }

    fn is_full_screen(&mut self) -> bool {
        let mut full = false;
        self.act(|window, _| full = window.is_fullscreen());
        full
    }
}

#[test]
fn zoom_follows_the_wheel_the_buttons_and_the_keys() {
    let mut fx = Fixture::with_large_photo("ui-zoom");
    let scale = fx.scale();
    let actual = 2600. / scale;
    assert_eq!(fx.zoom(), None);
    assert_eq!(
        fx.read(|view| view.viewer.as_ref().unwrap().pixels),
        Some(LARGE)
    );
    // Shown whole, the photo is drawn from a smaller picture.
    assert_eq!(fx.rendered_width(), 2048);
    let (x, y, fitted) = fx.drawn();
    assert!(fitted < 900., "{fitted}");

    fx.wheel(1.);
    let zoom = fx.zoom().expect("zoomed in");
    assert!((zoom - 1.25 * fitted / actual).abs() < 0.001, "{zoom}");
    let (zoomed_x, zoomed_y, width) = fx.drawn();
    assert!((width - fitted * 1.25).abs() < 2., "{width}");
    // The pointer was on the middle, which stays where it was.
    assert!(
        (zoomed_x - x).abs() < 1. && (zoomed_y - y).abs() < 1.,
        "{zoomed_x} {zoomed_y}"
    );
    assert_eq!(fx.rendered_width(), 2048);
    fx.wheel(-1.);
    assert_eq!(fx.zoom(), None);

    // At 1:1 every pixel of the photo is there, on a pixel of the screen.
    fx.act(|window, cx| window.click("zoom-actual", cx));
    assert_eq!(fx.zoom(), Some(1.));
    assert_eq!(fx.drawn().2, actual);
    assert_eq!(fx.rendered_width(), 2600);
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().sharp));
    assert_eq!(fx.pan(), (0., 0.));
    fx.shot("24-actual-size");

    // Dragging moves the picture, as far as its edge.
    let from = point(px(x), px(y));
    fx.act(|window, cx| window.drag(from, point(px(x - 100.), px(y - 50.)), cx));
    assert_eq!(fx.pan(), (-100., -50.));
    let (moved_x, moved_y, _) = fx.drawn();
    assert!(
        (moved_x - (x - 100.)).abs() < 1. && (moved_y - (y - 50.)).abs() < 1.,
        "{moved_x} {moved_y}"
    );
    fx.act(|window, cx| window.drag(from, point(px(x + 400.), px(y)), cx));
    let room = fx.read(|view| view.viewer.as_ref().unwrap().room.get());
    let (pan_x, pan_y) = fx.pan();
    assert_eq!(pan_y, -50.);
    assert!(
        (pan_x - (actual - f32::from(room.size.width)) / 2.).abs() < 1.,
        "{pan_x}"
    );

    // What is under the pointer stays under it.
    let before = fx.drawn();
    fx.wheel(1.);
    let after = fx.drawn();
    assert_eq!(fx.zoom(), Some(1.25));
    assert!(
        (after.0 - before.0).abs() < 1. && (after.1 - before.1).abs() < 1.,
        "{before:?} {after:?}"
    );

    fx.act(|window, cx| window.press("secondary-0", cx));
    assert_eq!((fx.zoom(), fx.pan()), (None, (0., 0.)));
    fx.act(|window, cx| window.press("secondary-1", cx));
    assert_eq!(fx.zoom(), Some(1.));
    fx.act(|window, cx| window.press("secondary-=", cx));
    assert_eq!(fx.zoom(), Some(1.5));
    fx.act(|window, cx| window.press("secondary--", cx));
    assert_eq!(fx.zoom(), Some(1.));
    fx.act(|window, cx| window.click("zoom-fit", cx));
    assert_eq!(fx.zoom(), None);
    // No further out than whole, no further in than four times.
    fx.wheel(-3.);
    assert_eq!(fx.zoom(), None);
    for _ in 0..12 {
        fx.wheel(3.);
    }
    assert_eq!(fx.zoom(), Some(4.));

    // The next photo is shown whole again.
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.file(), "foto_01.jpg");
    assert_eq!((fx.zoom(), fx.pan()), (None, (0., 0.)));
    // This one is small and upright; its own size is not more than fits.
    let fitted = fx.drawn().2;
    fx.act(|window, cx| window.click("zoom-actual", cx));
    assert_eq!(fx.drawn().2, 150. / scale);
    assert!(fx.drawn().2 <= fitted);
    assert_eq!(fx.rendered_width(), 150);
    assert!(!fx.read(|view| view.viewer.as_ref().unwrap().sharp));
    assert_eq!(fx.read(|view| view.error.clone()), None);
}

#[test]
fn a_tool_shows_the_picture_whole() {
    use super::edit::Tool;

    let mut fx = Fixture::with_large_photo("ui-zoom-tool");
    let fitted = fx.drawn();
    fx.act(|window, cx| window.click("zoom-actual", cx));
    fx.act(|window, cx| {
        window.drag(
            point(px(fitted.0), px(fitted.1)),
            point(px(fitted.0 - 80.), px(fitted.1)),
            cx,
        );
    });
    assert_eq!((fx.zoom(), fx.pan()), (Some(1.), (-80., 0.)));

    fx.act(|window, cx| window.click("tool-crop", cx));
    assert_eq!((fx.zoom(), fx.pan()), (None, (0., 0.)));
    assert_eq!(fx.drawn(), fitted);
    // Nothing zooms while the tool is in use.
    fx.wheel(2.);
    fx.act(|window, cx| window.press("secondary-1", cx));
    fx.act(|window, cx| window.click("zoom-actual", cx));
    assert_eq!(fx.zoom(), None);

    // So a drag draws the rectangle where the pointer goes.
    let bounds = fx.read(|view| view.viewer.as_ref().unwrap().bounds.get());
    let at = |fx: f32, fy: f32| {
        point(
            bounds.origin.x + bounds.size.width * fx,
            bounds.origin.y + bounds.size.height * fy,
        )
    };
    fx.act(|window, cx| window.drag(at(0.25, 0.2), at(0.75, 0.8), cx));
    assert_eq!(fx.pan(), (0., 0.));
    let drawn = fx.read(|view| match &view.viewer.as_ref().unwrap().tool {
        Some(Tool::Crop { rect, .. }) => rect.expect("a rectangle was drawn"),
        _ => panic!("crop tool closed"),
    });
    for (edge, wanted) in drawn.into_iter().zip([0.25, 0.2, 0.75, 0.8]) {
        assert!((edge - wanted).abs() < 0.02, "{drawn:?}");
    }

    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.viewer.as_ref().is_some_and(|v| v.tool.is_none())));
    fx.wheel(1.);
    assert!(fx.zoom().is_some());
}

#[test]
fn full_screen_shows_the_photo_alone() {
    let mut fx = Fixture::new("ui-full-screen");
    fx.open("Varis", 1);
    assert!(!fx.is_full_screen());
    let whole_window = fx.drawn().2;

    fx.act(|window, cx| window.press("f11", cx));
    assert!(fx.read(|view| view.show.is_some()));
    assert!(fx.is_full_screen());
    assert!(!fx.playing());
    fx.act(|window, _| {
        assert!(window.try_find("star").is_none());
        assert!(window.try_find("previous").is_none());
        assert!(window.try_find("show-play").is_some());
    });
    assert_eq!(fx.file(), "foto_02.jpg");
    assert_eq!(fx.drawn().2, whole_window);
    fx.shot("25-full-screen");

    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.file(), "foto_03.jpg");
    fx.act(|window, cx| window.click("show-previous", cx));
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(fx.file(), "foto_01.jpg");

    // Keys that change photos do nothing where nothing shows it.
    fx.act(|window, cx| window.press("delete", cx));
    fx.act(|window, cx| window.press("secondary-8", cx));
    assert_eq!(fx.ini("Varis"), "");

    // The buttons go once the pointer is still, and come back with it.
    fx.wait(Duration::from_secs(4));
    fx.act(|window, _| assert!(window.try_find("show-play").is_none()));
    fx.act(|window, cx| window.hover("picture", cx));
    fx.act(|window, _| assert!(window.try_find("show-play").is_some()));

    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.show.is_none()));
    assert!(!fx.is_full_screen());
    assert_eq!(fx.file(), "foto_01.jpg");
    fx.act(|window, _| assert!(window.try_find("star").is_some()));

    // From the thumbnails it shows the selected photo, and goes back there.
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.viewer.is_none()));
    let row = show(&mut fx, "Varis");
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 3), cx));
    fx.act(|window, cx| window.press("f11", cx));
    assert!(fx.is_full_screen());
    assert_eq!(fx.file(), "foto_04.jpg");
    fx.act(|window, cx| window.click("show-exit", cx));
    assert!(fx.read(|view| view.viewer.is_none() && view.show.is_none()));
    assert!(!fx.is_full_screen());
}

#[test]
fn slideshow_goes_through_the_collection_and_stops() {
    let mut fx = Fixture::new("ui-slideshow");
    let row = show(&mut fx, "Varis");
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 2), cx));
    fx.act(|window, cx| window.press("secondary-4", cx));
    assert!(fx.playing() && fx.is_full_screen());
    assert_eq!(fx.file(), "foto_03.jpg");

    // Each photo stays for the time set, which is remembered.
    fx.act(|window, cx| window.click("show-longer", cx));
    assert_eq!(fx.read(|view| view.settings.slideshow_seconds), 4);
    let settings = std::fs::read_to_string(fx.dir.join("state/settings.ini")).unwrap();
    assert!(settings.contains("[Slideshow]\nseconds=4\n"), "{settings}");
    fx.wait(Duration::from_millis(3500));
    assert_eq!(fx.file(), "foto_03.jpg");
    fx.wait(Duration::from_millis(600));
    assert_eq!(fx.file(), "foto_04.jpg");
    fx.shot("26-slideshow");

    // Paused, it waits; stepped by hand, it goes on from there.
    fx.act(|window, cx| window.press("space", cx));
    assert!(!fx.playing());
    fx.wait(Duration::from_secs(30));
    assert_eq!(fx.file(), "foto_04.jpg");
    fx.act(|window, cx| window.press("space", cx));
    assert!(fx.playing());
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(fx.file(), "foto_03.jpg");
    fx.wait(Duration::from_millis(100));
    fx.wait(Duration::from_millis(4100));
    assert_eq!(fx.file(), "foto_04.jpg");
    fx.wait(Duration::from_millis(100));
    fx.wait(Duration::from_millis(4100));
    assert_eq!(fx.file(), "foto_05.jpg");

    // After the last photo it stops there.
    fx.wait(Duration::from_millis(100));
    fx.wait(Duration::from_millis(4100));
    assert_eq!(fx.file(), "foto_05.jpg");
    assert!(!fx.playing());
    assert!(fx.read(|view| view.show.is_some()));

    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.viewer.is_none() && view.show.is_none()));
    assert!(!fx.is_full_screen());

    // The button plays from the open photo, with its edits: here the crop
    // Picasa recorded for the second one.
    fx.open("Estiu a la Costa Brava", 0);
    fx.act(|window, cx| window.click("slideshow", cx));
    assert!(fx.playing());
    fx.wait(Duration::from_millis(4100));
    assert_eq!(fx.file(), "foto_02.jpg");
    assert_eq!(
        fx.read(|view| view.viewer.as_ref().unwrap().pixels),
        Some((150, 112))
    );
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.viewer.is_some() && view.show.is_none()));
    assert_eq!(fx.read(|view| view.error.clone()), None);
}

#[test]
fn the_dissolve_waits_for_the_photo() {
    let mut fx = Fixture::new("ui-dissolve");
    fx.open("Varis", 1);
    fx.act(|window, cx| window.press("f11", cx));
    let dissolved = fx.read(|view| view.show.as_ref().unwrap().dissolved.clone());

    // The next photo is asked for, and is long in coming: the tests'
    // clock cannot pass while it is read, so the reading is put off.
    fx.cx
        .update_window(fx.window, |_, window, cx| {
            fx.view.update(cx, |view, cx| {
                view.step_show(true, window, cx);
                view.viewer.as_mut().unwrap().task = None;
            });
            window.render_frame(cx);
        })
        .unwrap();
    fx.wait(Duration::from_secs(2));
    assert_eq!(fx.file(), "foto_03.jpg");
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().image.is_none()));
    assert_eq!(dissolved.get(), 0.);

    // Only once it is there does it begin to show through.
    fx.update(MosaicApp::load_viewer_image);
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().image.is_some()));
    assert!(dissolved.get() < 0.2, "{}", dissolved.get());
    fx.wait(Duration::from_millis(300));
    assert!((0.4..0.7).contains(&dissolved.get()), "{}", dissolved.get());
    fx.wait(Duration::from_millis(400));
    assert_eq!(dissolved.get(), 1.);
}

#[test]
fn a_moved_picture_stays_in_a_view_that_grows() {
    let mut fx = Fixture::with_large_photo("ui-zoom-resize");
    let actual = 2600. / fx.scale();
    fx.act(|window, cx| window.press("secondary-t", cx));
    fx.act(|window, cx| window.click("zoom-actual", cx));
    let (x, y, _) = fx.drawn();
    for _ in 0..2 {
        fx.act(|window, cx| window.drag(point(px(x), px(y)), point(px(x + 200.), px(y)), cx));
    }
    let limit = |fx: &mut Fixture| {
        let room = fx.read(|view| view.viewer.as_ref().unwrap().room.get());
        (actual - f32::from(room.size.width)) / 2.
    };
    let narrow = limit(&mut fx);
    assert!((fx.pan().0 - narrow).abs() < 1., "{:?}", fx.pan());

    // Without the tags there is more room, and none of it is left empty.
    fx.act(|window, cx| window.press("secondary-t", cx));
    let wide = limit(&mut fx);
    assert!(wide < narrow - 50., "{wide} {narrow}");
    assert!((fx.pan().0 - wide).abs() < 1., "{:?}", fx.pan());
}

#[test]
fn the_menu_offers_no_zoom_while_a_tool_is_open() {
    use gpui_kit::test::TestQueryExt as _;

    let mut fx = Fixture::new("ui-zoom-menu");
    fx.open("Varis", 0);
    let offered = |fx: &mut Fixture| {
        fx.act(|window, cx| window.click("menu-view", cx));
        let mut disabled = Vec::new();
        fx.act(|window, _| {
            for label in ["Fit Picture to View", "Actual Size", "Full Screen"] {
                disabled.push(window.find_by_label(label).disabled());
            }
        });
        fx.act(|window, cx| window.press("escape", cx));
        disabled
    };
    // What can be chosen says nothing of being disabled.
    assert_eq!(offered(&mut fx), [None, None, None]);
    fx.act(|window, cx| window.click("tool-crop", cx));
    assert_eq!(offered(&mut fx), [Some(true), Some(true), None]);
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(offered(&mut fx), [None, None, None]);
}
