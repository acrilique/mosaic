//! Drives the real window headlessly: clicks, keys, and what ends up on disk.
//!
//! Set `MOSAIC_SCREENSHOTS` to a directory to also save pictures of the
//! window at each stage (needs a GPU; skipped with a note if there is none).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, px, size};
use image::{Rgb, RgbImage};

use super::*;
use crate::model::tests::temp_dir;

struct Fixture {
    dir: PathBuf,
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    view: Entity<MosaicApp>,
    shots: Option<PathBuf>,
}

/// A picture with some structure, so thumbnails are easy to tell apart.
fn picture(width: u32, height: u32, seed: u32) -> RgbImage {
    let hue = |offset: u32| ((seed * 47 + offset) % 200 + 40) as f32;
    RgbImage::from_fn(width, height, |x, y| {
        let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
        let sun = ((fx - 0.7).powi(2) + (fy - 0.3).powi(2)).sqrt() < 0.12;
        if sun {
            Rgb([250, 230, 150])
        } else if fy > 0.62 {
            Rgb([
                (hue(0) * 0.4) as u8,
                (hue(60) * (1.3 - fy)) as u8,
                (hue(120) * 0.5) as u8,
            ])
        } else {
            Rgb([
                (hue(0) * fy) as u8,
                (hue(60) * (0.5 + fy / 2.)) as u8,
                (hue(120) + 15.) as u8,
            ])
        }
    })
}

/// Three folders from different years, one with Picasa data.
fn build_library(root: &Path) {
    let mut seed = 0;
    for (folder, count, ini) in [
        (
            "2011 Estiu",
            9,
            "[Picasa]\r\nname=Estiu a la Costa Brava\r\ndate=40725.000000\r\n\
             description=Vacances amb la família\r\n\
             [Contacts2]\r\n8e62398ebda8c1a5=Maria;;\r\n\
             [.album:abc]\r\nname=Millors fotos\r\ntoken=abc\r\n\
             [foto_01.jpg]\r\nstar=yes\r\nalbums=abc\r\n\
             faces=rect64(3f845bcb59418507),8e62398ebda8c1a5\r\n\
             [foto_02.jpg]\r\ncaption=A la platja\r\nfilters=crop64=1,20002000e000e000;enhance=1;\r\n\
             [foto_04.jpg]\r\nalbums=abc\r\nrotate=rotate(1)\r\n",
        ),
        (
            "2014 Nadal",
            14,
            "[Picasa]\r\nname=Nadal 2014\r\ndate=42000.000000\r\n",
        ),
        ("Varis", 5, ""),
    ] {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 1..=count {
            seed += 1;
            let (w, h) = if seed % 4 == 0 {
                (150, 200)
            } else {
                (200, 150)
            };
            picture(w, h, seed)
                .save(dir.join(format!("foto_{n:02}.jpg")))
                .unwrap();
        }
        if !ini.is_empty() {
            std::fs::write(dir.join(".picasa.ini"), ini).unwrap();
        }
    }
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = temp_dir(name);
        let photos = dir.join("photos");
        build_library(&photos);

        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(|cx| {
            gpui_kit::init(cx);
            init(cx);
        });
        let cache = dir.join("cache");
        let (window, view) = cx
            .update(|cx| {
                gpui_kit::open_window(
                    gpui_kit::WindowOptions {
                        window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                            origin: gpui_kit::Point::default(),
                            size: size(px(1100.), px(700.)),
                        })),
                        focus: false,
                        show: false,
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| MosaicApp::new(vec![photos], None, cache, window, cx)),
                )
            })
            .unwrap();
        let shots = std::env::var_os("MOSAIC_SCREENSHOTS").map(PathBuf::from);
        let mut fixture = Fixture {
            dir,
            cx,
            window,
            view,
            shots,
        };
        fixture.settle();
        fixture
    }

    /// Lets the scan and thumbnail loading finish, redrawing as they do.
    fn settle(&mut self) {
        for _ in 0..6 {
            self.cx.run_until_parked();
            self.cx
                .update_window(self.window, |_, window, cx| window.render_frame(cx))
                .unwrap();
        }
    }

    fn act(&mut self, action: impl FnOnce(&mut Window, &mut App)) {
        self.cx
            .update_window(self.window, |_, window, cx| action(window, cx))
            .unwrap();
        self.settle();
    }

    fn read<R>(&mut self, read: impl FnOnce(&MosaicApp) -> R) -> R {
        let view = self.view.clone();
        self.cx.update(|cx| read(view.read(cx)))
    }

    fn shot(&mut self, name: &str) {
        let Some(dir) = self.shots.clone() else {
            return;
        };
        match self.cx.capture_screenshot(self.window) {
            Ok(image) => {
                std::fs::create_dir_all(&dir).unwrap();
                image.save(dir.join(format!("{name}.png"))).unwrap();
            }
            Err(e) => eprintln!("no screenshot of {name}: {e}"),
        }
    }

    fn ini(&self, folder: &str) -> String {
        std::fs::read_to_string(self.dir.join("photos").join(folder).join(".picasa.ini"))
            .unwrap_or_default()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Clicks a collection in the left-hand list, which scrolls it to the top,
/// and returns the row of the thumbnail view holding its first photos.
fn show(fx: &mut Fixture, title: &str) -> usize {
    let sidebar_row = fx.read(|view| {
        let collection = view
            .library
            .collections
            .iter()
            .position(|c| c.title == title)
            .unwrap();
        view.sidebar_rows
            .iter()
            .position(|row| *row == SidebarRow::Item(collection))
            .unwrap()
    });
    fx.act(|window, cx| window.click(("sidebar-row", sidebar_row), cx));
    fx.read(|view| first_thumb_row(view, title))
}

fn first_thumb_row(view: &MosaicApp, title: &str) -> usize {
    let collection = view
        .library
        .collections
        .iter()
        .position(|c| c.title == title)
        .expect("collection");
    view.rows
        .iter()
        .position(
            |row| matches!(row, Row::Thumbs { collection: c, start: 0, .. } if *c == collection),
        )
        .expect("row")
}

#[test]
fn library_view_selects_stars_and_rotates() {
    let mut fx = Fixture::new("ui-library");
    let titles = fx.read(|view| {
        view.library
            .collections
            .iter()
            .map(|c| c.title.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        titles,
        [
            "Starred Photos",
            "Millors fotos",
            "Maria",
            "Varis",
            "Nadal 2014",
            "Estiu a la Costa Brava"
        ]
    );
    // It opens on the folders, with the list on the left following along.
    assert_eq!(fx.read(|view| view.current.clone()), Some(Key::Folder(2)));
    fx.shot("1-library");

    // Click, then ctrl-click: two photos of "Varis" in the tray.
    let row = show(&mut fx, "Varis");
    fx.act(|window, cx| window.click(("thumb", row * 1000), cx));
    assert_eq!(fx.read(|view| view.selected.len()), 1);
    fx.act(|window, cx| {
        window.click_with_modifiers(
            ("thumb", row * 1000 + 2),
            gpui_kit::Modifiers::control(),
            cx,
        );
    });
    assert_eq!(fx.read(|view| view.selected.len()), 2);

    // The star button stars both, on disk, and they join Starred Photos.
    assert_eq!(fx.ini("Varis"), "");
    fx.act(|window, cx| window.click("star", cx));
    assert_eq!(
        fx.ini("Varis"),
        "[foto_01.jpg]\r\nstar=yes\r\n[foto_03.jpg]\r\nstar=yes\r\n"
    );
    assert_eq!(fx.read(|view| view.library.collections[0].photos.len()), 3);
    assert_eq!(fx.read(|view| view.error.clone()), None);
    fx.shot("2-selected-and-starred");

    // Pressing it again, with everything starred, removes the stars and the file's entries.
    fx.act(|window, cx| window.click("star", cx));
    assert_eq!(fx.ini("Varis"), "");

    // Rotation is added to what Picasa already recorded.
    let row = show(&mut fx, "Estiu a la Costa Brava");
    assert_eq!(fx.read(|view| view.current.clone()), Some(Key::Folder(0)));
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 3), cx));
    fx.act(|window, cx| window.click("rotate-cw", cx));
    assert!(
        fx.ini("2011 Estiu")
            .contains("[foto_04.jpg]\r\nalbums=abc\r\nrotate=rotate(2)\r\n")
    );
    fx.act(|window, cx| window.click("rotate-ccw", cx));
    assert!(fx.ini("2011 Estiu").contains("rotate=rotate(1)"));

    // The starred filter leaves only starred photos; the search narrows further.
    fx.act(|window, cx| window.click("filter-starred", cx));
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);
    let shown: usize = fx.read(|view| {
        view.library
            .collections
            .iter()
            .filter(|c| c.kind == model::Kind::Folder)
            .map(|c| c.photos.len())
            .sum()
    });
    assert_eq!(shown, 1);
    fx.shot("3-starred-filter");
}

#[test]
fn viewer_opens_steps_and_closes() {
    let mut fx = Fixture::new("ui-viewer");
    let row = show(&mut fx, "Estiu a la Costa Brava");
    fx.act(|window, cx| window.double_click(("thumb", row * 1000 + 1), cx));
    let shown = |fx: &mut Fixture| {
        fx.read(|view| {
            let viewer = view.viewer.as_ref().expect("viewer open");
            (
                view.library.photo(viewer.id).file_name.clone(),
                viewer.pixels,
                viewer.failed,
            )
        })
    };
    // foto_02 is 200x150 with a crop of the middle three quarters.
    assert_eq!(
        shown(&mut fx),
        ("foto_02.jpg".to_owned(), Some((150, 112)), false)
    );
    fx.shot("4-viewer");

    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(shown(&mut fx).0, "foto_03.jpg");
    fx.act(|window, cx| window.click("previous", cx));
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(shown(&mut fx).0, "foto_01.jpg");
    // At the first photo, stepping back stays put.
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(shown(&mut fx).0, "foto_01.jpg");

    // Rotating in the viewer reloads the picture turned.
    fx.act(|window, cx| window.click("rotate-cw", cx));
    assert_eq!(shown(&mut fx).1, Some((150, 200)));
    fx.act(|window, cx| window.click("rotate-ccw", cx));
    assert_eq!(shown(&mut fx).1, Some((200, 150)));

    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.viewer.is_none()));

    // Clicking a list entry brings its collection to the top.
    show(&mut fx, "Nadal 2014");
    assert_eq!(fx.read(|view| view.current.clone()), Some(Key::Folder(1)));
}
