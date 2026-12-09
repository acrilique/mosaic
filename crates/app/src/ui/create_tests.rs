//! The Create menu, driven through the window like the tests beside
//! these. The desktop is not touched and no movie is encoded: see
//! `Recorded`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Focusable as _, point};
use mosaic_library::collage::{Background, Border, Format, Orientation, Style};
use mosaic_library::export::Size;
use mosaic_library::movie::{Template, Transition};
use mosaic_library::{poster, web};

use super::collage::CollageScreen;
use super::create::{PosterDialog, WebDialog};
use super::movie::MovieScreen;
use super::tests::Fixture;
use super::*;

impl Fixture {
    /// What the last dialog that told of some work said.
    fn said(&mut self) -> Vec<String> {
        self.read(|view| view.report.clone().unwrap_or_default())
    }

    fn remembered(&self) -> String {
        let file = self.dir.join("state/settings.ini");
        std::fs::read_to_string(file)
            .unwrap_or_default()
            .replace("\r\n", "\n")
    }

    fn shows(&mut self, id: impl Into<gpui_kit::ElementId>) -> bool {
        let mut there = false;
        self.act(|window, _| there = window.try_find(id).is_some());
        there
    }

    fn collage(&mut self) -> Entity<CollageScreen> {
        self.read(|view| view.collage().expect("the collage screen"))
    }

    fn movie(&mut self) -> Entity<MovieScreen> {
        self.read(|view| view.movie().expect("the movie maker"))
    }

    /// How many clips and pieces the collage has, which piece is
    /// selected, and whether it is drawn.
    fn collage_state(&mut self) -> (usize, usize, Option<usize>, bool) {
        let screen = self.collage();
        self.cx.update(|cx| {
            let screen = screen.read(cx);
            (
                screen.clips.len(),
                screen.collage.pieces.len(),
                screen.selected,
                screen.preview.is_some(),
            )
        })
    }

    /// The photos of the movie's slides, the slide shown, and whether
    /// it plays.
    fn movie_state(&mut self) -> (Vec<Option<usize>>, usize, bool) {
        let screen = self.movie();
        self.cx.update(|cx| {
            let screen = screen.read(cx);
            let slides = screen.movie.slides.iter();
            (
                slides.map(|slide| slide.photo).collect::<Vec<_>>(),
                screen.current,
                screen.playing,
            )
        })
    }

    /// A place on the collage's page, as a place in the window.
    fn on_page(&mut self, (x, y): (f32, f32)) -> gpui_kit::Point<Pixels> {
        let screen = self.collage();
        let bounds = self.cx.update(|cx| screen.read(cx).bounds.get());
        let height = bounds.size.height;
        point(bounds.origin.x + height * x, bounds.origin.y + height * y)
    }

    fn titles(&mut self) -> Vec<String> {
        self.read(|view| {
            let collections = view.library.collections.iter();
            collections.map(|c| c.title.clone()).collect()
        })
    }
}

fn listing(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn set_as_desktop_hands_over_the_picture_with_its_edits() {
    let mut fx = Fixture::new("ui-desktop");
    let folder = fx.dir.join("photos/2011 Estiu");
    let before = std::fs::read(folder.join("foto_04.jpg")).unwrap();
    let ini = fx.ini("2011 Estiu");
    // The menu is where Picasa had it, between Picture and Tools.
    assert!(fx.shows("menu-create"));

    // It is about one picture: with two, it does not ask.
    fx.select("Estiu a la Costa Brava", &[3, 4]);
    fx.update(MosaicApp::desktop_dialog);
    assert!(!fx.shows("dialog-ok"));
    // foto_04 stands up as stored, and the ini turns it a quarter.
    fx.select("Estiu a la Costa Brava", &[3]);
    fx.update(MosaicApp::desktop_dialog);
    assert!(fx.outside.desktops.lock().unwrap().is_empty());
    fx.shot("36-desktop");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);
    let set = fx.outside.desktops.lock().unwrap().clone();
    assert_eq!(set.len(), 1);
    assert_eq!(
        set[0].parent(),
        Some(fx.dir.join("state/desktop").as_path())
    );
    let picture = image::open(&set[0]).unwrap();
    assert_eq!((picture.width(), picture.height()), (200, 150));
    assert_eq!(
        fx.said(),
        ["The picture is now the background of your desktop."]
    );
    // Neither the photo nor its ini was written to.
    assert_eq!(std::fs::read(folder.join("foto_04.jpg")).unwrap(), before);
    assert_eq!(fx.ini("2011 Estiu"), ini);
    fx.act(|window, cx| window.click("dialog-ok", cx));

    // On a desktop that is not known, the picture is there to be set by
    // hand. The one the desktop took before is still its background,
    // and is not taken from under it.
    let kept = fx.dir.join("state/desktop");
    *fx.outside.desktop_fails.lock().unwrap() = Some(std::io::ErrorKind::Unsupported);
    fx.open("Varis", 0);
    fx.update(MosaicApp::desktop_dialog);
    fx.act(|window, cx| window.click("dialog-ok", cx));
    let set = fx.outside.desktops.lock().unwrap().clone();
    assert_eq!(set.len(), 2);
    assert!(set[0].is_file() && set[1].is_file());
    assert_eq!(
        fx.said(),
        [format!(
            "Mosaic does not know how to set the background of this desktop. The picture is \
             in {}; you can set it from your system's settings.",
            set[1].display()
        )]
    );
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(
        *fx.outside.opened.lock().unwrap(),
        std::slice::from_ref(&kept)
    );
    // Tried again and again, no more than the last two are kept.
    for _ in 0..2 {
        fx.update(MosaicApp::desktop_dialog);
        fx.act(|window, cx| window.click("dialog-ok", cx));
        fx.act(|window, cx| window.click("dialog-cancel", cx));
    }
    let set = fx.outside.desktops.lock().unwrap().clone();
    assert_eq!(set.len(), 4);
    assert!(set[2].is_file() && set[3].is_file());
    assert_eq!(listing(&kept).len(), 2);

    // A desktop that refuses says why; its background is what it was,
    // and the picture it did not take is not left lying.
    *fx.outside.desktop_fails.lock().unwrap() = Some(std::io::ErrorKind::PermissionDenied);
    fx.update(MosaicApp::desktop_dialog);
    fx.act(|window, cx| window.click("dialog-ok", cx));
    let set = fx.outside.desktops.lock().unwrap().clone();
    assert_eq!(set.len(), 5);
    assert_eq!(
        fx.read(|view| view.error.clone()).as_deref(),
        Some("Could not set the desktop background: no")
    );
    assert!(set[2].is_file() && set[3].is_file() && !set[4].exists());
    assert_eq!(listing(&kept).len(), 2);
    // Taken at last, the new picture is the only one.
    *fx.outside.desktop_fails.lock().unwrap() = None;
    fx.update(MosaicApp::desktop_dialog);
    fx.act(|window, cx| window.click("dialog-ok", cx));
    let set = fx.outside.desktops.lock().unwrap().clone();
    let name = |path: &PathBuf| path.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(listing(&kept), [name(&set[5])]);
}

#[test]
fn a_poster_is_cut_into_pictures_beside_the_photo() {
    let mut fx = Fixture::new("ui-poster");
    let folder = fx.dir.join("photos").join("Varis");
    let before = std::fs::read(folder.join("foto_01.jpg")).unwrap();
    fx.select("Varis", &[0]);
    fx.update(MosaicApp::poster_dialog);
    let dialog: Entity<PosterDialog> = fx.read(|view| {
        view.create
            .poster_dialog
            .clone()
            .unwrap()
            .upgrade()
            .unwrap()
    });
    // Picasa's choices: twice the size at first, and not overlapping.
    let options = fx.cx.update(|cx| dialog.read(cx).options);
    assert_eq!(options, poster::Options::default());
    fx.act(|window, cx| window.click("poster-overlap", cx));
    fx.act(|window, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog.options.percent = 300;
            dialog.options.paper = poster::Paper::FourBySix;
            cx.notify();
        });
        window.refresh();
    });
    fx.shot("37-poster");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);
    let names = listing(&folder);
    assert_eq!(names.len(), 14, "{names:?}");
    assert!(names.contains(&"foto_01_poster_1_1.jpg".to_owned()));
    assert!(names.contains(&"foto_01_poster_3_3.jpg".to_owned()));
    assert_eq!(
        fx.said(),
        [format!(
            "9 pictures of the poster were written to {}.",
            folder.display()
        )]
    );
    // The sheets have the paper's shape, standing as the photo does,
    // and are photos of the folder like any other.
    let sheet = image::open(folder.join("foto_01_poster_2_2.jpg")).unwrap();
    assert_eq!(sheet.width() * 3, sheet.height() * 2);
    assert_eq!(fx.read(|view| view.library.photo_count()), 28 + 9);
    assert_eq!(std::fs::read(folder.join("foto_01.jpg")).unwrap(), before);
    assert_eq!(fx.ini("Varis"), "");
    assert!(
        fx.remembered()
            .contains("[Poster]\nsize=300\npaper=4x6\noverlap=yes\n"),
        "{}",
        fx.remembered()
    );
}

#[test]
fn add_to_screensaver_fills_the_album_and_its_folder() {
    let mut fx = Fixture::new("ui-screensaver");
    let to = fx.dir.join("projects").join("Screensaver");
    assert!(!fx.titles().contains(&"Screensaver".to_owned()));
    fx.select("Varis", &[0, 1]);
    fx.update(MosaicApp::add_to_screensaver);
    assert_eq!(fx.read(|view| view.error.clone()), None);
    // An album like any other, in the ini where Picasa reads it.
    assert!(fx.titles().contains(&"Screensaver".to_owned()));
    let ini = fx.ini("Varis");
    let token = ini
        .split("[.album:")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("the album in the ini")
        .to_owned();
    assert!(
        ini.contains(&format!("token={token}\r\nname=Screensaver\r\n")),
        "{ini}"
    );
    assert!(
        ini.contains(&format!("[foto_02.jpg]\r\nalbums={token}\r\n")),
        "{ini}"
    );
    assert_eq!(
        listing(&to),
        [".mosaic-screensaver", "foto_01.jpg", "foto_02.jpg"]
    );
    assert_eq!(
        fx.said(),
        [
            "2 pictures were added to the album \"Screensaver\".".to_owned(),
            format!(
                "Copies of the 2 pictures of the album are in {}.",
                to.display()
            ),
            "Mosaic has no screensaver of its own. Choose that folder in the settings of your \
             system's screensaver to have it show these pictures."
                .to_owned(),
        ]
    );
    fx.shot("38-screensaver");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(
        *fx.outside.opened.lock().unwrap(),
        std::slice::from_ref(&to)
    );

    // More go to the same album, from another folder too. Two of its
    // photos have one name: both are there, and the one that is cropped
    // is copied as it looks.
    fx.select("Estiu a la Costa Brava", &[1]);
    fx.update(MosaicApp::add_to_screensaver);
    assert_eq!(
        fx.titles().iter().filter(|t| *t == "Screensaver").count(),
        1
    );
    assert!(fx.ini("2011 Estiu").contains(&format!("albums={token}")));
    assert_eq!(listing(&to).len(), 4);
    let sizes: Vec<(u32, u32)> = ["foto_02.jpg", "foto_02-1.jpg"]
        .iter()
        .map(|name| image::image_dimensions(to.join(name)).unwrap())
        .collect();
    assert!(
        sizes.contains(&(150, 112)) && sizes.contains(&(200, 150)),
        "{sizes:?}"
    );
}

#[test]
fn export_as_html_page_asks_in_two_steps() {
    let mut fx = Fixture::new("ui-web");
    let exports = fx.dir.join("projects").join("HTML Exports");
    fx.select("Estiu a la Costa Brava", &[0]);
    fx.update(MosaicApp::web_dialog);
    let dialog: Entity<WebDialog> =
        fx.read(|view| view.create.web_dialog.clone().unwrap().upgrade().unwrap());
    let state = |fx: &mut Fixture, dialog: &Entity<WebDialog>| {
        let dialog = dialog.clone();
        fx.cx.update(|cx| {
            let dialog = dialog.read(cx);
            (
                dialog.location.clone(),
                dialog.folder.read(cx).value().to_string(),
                dialog.title.read(cx).value().to_string(),
                dialog.size,
                dialog.template,
            )
        })
    };
    // The whole folder, under its name, at Picasa's 640 pixels.
    assert_eq!(
        state(&mut fx, &dialog),
        (
            Some(exports.clone()),
            "Estiu a la Costa Brava".to_owned(),
            "Estiu a la Costa Brava".to_owned(),
            Size::LongestSide(640),
            web::Template::TwoPageGrey
        )
    );
    fx.shot("39-web");
    fx.act(|window, cx| window.click(("web-size", 320usize), cx));
    // Next: the templates. Back, and what was chosen is still chosen.
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert!(!exports.exists());
    fx.act(|window, cx| window.click(("web-template", 3usize), cx));
    fx.shot("40-web-template");
    fx.act(|window, cx| window.click("web-back", cx));
    assert!(fx.shows(("web-size", 320usize)));
    assert_eq!(state(&mut fx, &dialog).3, Size::LongestSide(320));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(state(&mut fx, &dialog).4, web::Template::OnePageBlack);
    fx.act(|window, cx| window.click(("web-template", 1usize), cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);

    let to = exports.join("Estiu a la Costa Brava");
    let names = listing(&to);
    assert_eq!(names.len(), 12, "{names:?}");
    assert!(names.contains(&"index.html".to_owned()) && names.contains(&"target8.html".to_owned()));
    assert_eq!(listing(&to.join("images")).len(), 9);
    assert_eq!(listing(&to.join("thumbnails")).len(), 9);
    let index = std::fs::read_to_string(to.join("index.html")).unwrap();
    assert!(index.contains("<h1>Estiu a la Costa Brava</h1>") && index.contains("#000000"));
    // The photo that is cropped is exported cropped, and none is
    // larger than was asked.
    let cropped = image::open(to.join("images/foto_02.jpg")).unwrap();
    assert_eq!((cropped.width(), cropped.height()), (150, 112));
    assert_eq!(
        fx.said(),
        [format!("9 pictures exported to {}.", to.display())]
    );
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(*fx.outside.opened.lock().unwrap(), [to.join("index.html")]);
    assert!(
        fx.remembered().contains(&format!(
            "[Web]\nlocation={}\nsize=320\ntemplate=two-black\n",
            exports.display()
        )),
        "{}",
        fx.remembered()
    );
}

#[test]
fn the_pictures_of_a_pile_are_dragged_turned_and_removed() {
    let mut fx = Fixture::new("ui-collage");
    fx.select("Nadal 2014", &[0, 1, 2, 3]);
    fx.update(MosaicApp::collage_screen);
    let screen = fx.collage();
    let state = Fixture::collage_state;
    // Picasa's picture pile of the four, with nothing selected; the
    // library's menus are away while it is made.
    assert_eq!(state(&mut fx), (4, 4, None, true));
    assert_eq!(
        fx.cx.update(|cx| screen.read(cx).collage.settings.style),
        Style::PicturePile
    );
    assert!(!fx.shows("menu-file") && fx.shows("collage-create"));
    fx.shot("41-collage");

    // A picture is put where it can be found, then dragged: it comes
    // along by the point it was taken at.
    fx.act(|_, cx| {
        screen.update(cx, |screen, _| {
            for (index, piece) in screen.collage.pieces.iter_mut().enumerate() {
                (piece.x, piece.y) = (0.3 + 0.3 * index as f32, 0.25);
                (piece.scale, piece.angle) = (0.2, 0.);
            }
        });
    });
    let (from, to) = (fx.on_page((0.62, 0.27)), fx.on_page((0.72, 0.67)));
    fx.act(|window, cx| window.drag(from, to, cx));
    let piece = fx.cx.update(|cx| screen.read(cx).collage.pieces[1]);
    assert!(
        (piece.x - 0.7).abs() < 0.02 && (piece.y - 0.65).abs() < 0.02,
        "{piece:?}"
    );
    assert_eq!(state(&mut fx).2, Some(1));
    // Its handle, off its right side, pulled round and outwards: the
    // picture turns and grows.
    let handle = fx.cx.update(|cx| {
        let screen = screen.read(cx);
        screen.collage.placed(&screen.shapes())[1].handle()
    });
    let (from, to) = (fx.on_page(handle), fx.on_page((piece.x, piece.y + 0.3)));
    fx.act(|window, cx| window.drag(from, to, cx));
    let turned = fx.cx.update(|cx| screen.read(cx).collage.pieces[1]);
    assert!(
        (turned.angle - std::f32::consts::FRAC_PI_2).abs() < 0.05,
        "{turned:?}"
    );
    assert!(turned.scale > piece.scale * 1.5, "{turned:?}");
    assert!((turned.x - piece.x).abs() < 0.001);
    fx.shot("42-collage-turned");
    // To the top of the pile, which is the end of the pieces.
    fx.act(|window, cx| window.click("collage-top", cx));
    assert_eq!(state(&mut fx).2, Some(3));

    // Delete takes the selected picture off the collage and nothing off
    // the disk; a click on the empty page selects nothing.
    fx.act(|window, cx| window.press("delete", cx));
    assert_eq!(state(&mut fx), (4, 3, None, true));
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);
    assert!(!fx.shows("dialog-ok"));
    fx.act(|window, cx| window.press("delete", cx));
    assert_eq!(state(&mut fx).1, 3);
}

#[test]
fn the_collage_takes_more_photos_and_is_created() {
    let mut fx = Fixture::new("ui-collage-create");
    fx.select("Nadal 2014", &[0, 1, 2, 3]);
    fx.update(MosaicApp::collage_screen);
    let screen = fx.collage();
    let state = Fixture::collage_state;
    fx.act(|window, cx| {
        screen.update(cx, |screen, cx| {
            screen.selected = Some(3);
            screen.remove_selected(window, cx);
        });
    });
    assert_eq!(state(&mut fx), (4, 3, None, true));

    // In the styles with places, a picture dragged onto another trades
    // places with it.
    fx.act(|window, cx| {
        screen.update(cx, |screen, cx| screen.set_style(Style::Grid, window, cx));
    });
    let (photos, placed) = fx.cx.update(|cx| {
        let screen = screen.read(cx);
        let photos: Vec<usize> = screen.collage.pieces.iter().map(|p| p.photo).collect();
        (photos, screen.collage.placed(&screen.shapes()))
    });
    let (from, to) = (
        fx.on_page((placed[0].x, placed[0].y)),
        fx.on_page((placed[2].x, placed[2].y)),
    );
    fx.act(|window, cx| window.drag(from, to, cx));
    let swapped: Vec<usize> = fx.cx.update(|cx| {
        screen
            .read(cx)
            .collage
            .pieces
            .iter()
            .map(|p| p.photo)
            .collect()
    });
    assert_eq!(swapped, [photos[2], photos[1], photos[0]]);
    assert_eq!(state(&mut fx).2, Some(2));
    fx.act(|window, cx| window.click("collage-shuffle", cx));
    assert_eq!(state(&mut fx), (4, 3, None, true));
    fx.shot("43-collage-grid");

    // The Clips tab puts the one that was removed back.
    fx.act(|window, cx| window.click("collage-tab-clips", cx));
    fx.act(|window, cx| window.click("clips-add", cx));
    assert_eq!(state(&mut fx).1, 4);
    // Get More: the library again, to select in; then back with them.
    fx.act(|window, cx| window.click("clips-more", cx));
    assert!(fx.shows("menu-file") && fx.shows("back-to-screen"));
    fx.select("Varis", &[0, 1]);
    fx.shot("44-collage-get-more");
    fx.act(|window, cx| window.click("back-to-screen", cx));
    assert_eq!(state(&mut fx), (6, 4, None, true));
    assert!(!fx.shows("menu-file"));
    fx.act(|window, cx| window.click(("clip", 4usize), cx));
    fx.act(|window, cx| window.click("clips-add", cx));
    assert_eq!(state(&mut fx).1, 5);
    // The other one is not wanted after all.
    fx.act(|window, cx| window.click(("clip", 5usize), cx));
    fx.act(|window, cx| window.click("clips-remove", cx));
    assert_eq!(state(&mut fx), (5, 5, None, true));
    fx.shot("45-collage-clips");

    fx.act(|window, cx| window.click("collage-tab-settings", cx));
    fx.act(|window, cx| window.click("collage-portrait", cx));
    fx.act(|window, cx| window.click("collage-shadows", cx));
    fx.act(|window, cx| window.click(("collage-colour", 1usize), cx));
    // Created, it is not asked whether to lose it.
    fx.act(|window, cx| window.click("collage-create", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);
    assert!(fx.read(|view| view.collage().is_none() && !view.busy));
    assert!(!fx.shows("dialog-ok"));

    // Written into Collages, which is shown in the library from now on,
    // at the picture just made.
    let collages = fx.dir.join("projects/Collages");
    assert_eq!(listing(&collages), ["collage.jpg"]);
    let made = image::open(collages.join("collage.jpg")).unwrap().to_rgb8();
    assert_eq!(made.dimensions(), (2000, 3000));
    assert_eq!(made.get_pixel(3, 3).0, [0, 0, 0]);
    assert!(fx.titles().contains(&"Collages".to_owned()));
    let selected = fx.read(|view| {
        let selected = view.selected.iter();
        selected
            .map(|&id| view.library.photo(id).path.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(selected, [collages.join("collage.jpg")]);
    assert_eq!(
        std::fs::read_to_string(fx.dir.join("state/folders.txt"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    let settings = fx.remembered();
    assert!(
        settings.contains(
            "[Collage]\nstyle=grid\nborder=white\nbackground=000000\nformat=4x6\n\
             orientation=portrait\nshadows=no\ncaptions=no\n"
        ),
        "{settings}"
    );
    fx.shot("46-collage-made");
    // No photo was touched.
    assert_eq!(
        fx.ini("2014 Nadal"),
        "[Picasa]\r\nname=Nadal 2014\r\ndate=42000.000000\r\n"
    );
}

#[test]
fn a_collage_can_be_the_desktop_and_keys_in_its_menus_stay_there() {
    let mut fx = Fixture::new("ui-collage-desktop");
    fx.select("Varis", &[0, 1, 2]);
    fx.update(MosaicApp::collage_screen);
    let screen = fx.collage();
    let pieces = |fx: &mut Fixture| {
        let screen = fx.collage();
        fx.cx.update(|cx| screen.read(cx).collage.pieces.len())
    };
    fx.act(|_, cx| screen.update(cx, |screen, _| screen.selected = Some(0)));
    fx.act(|window, cx| window.click("collage-shadows", cx));
    // With the list of styles open, Delete and Escape are the list's:
    // the picture stays on the collage, the screen stays open and it is
    // not asked whether to leave it.
    fx.act(|window, cx| window.click("collage-style", cx));
    fx.act(|window, cx| window.press("delete", cx));
    assert_eq!(pieces(&mut fx), 3);
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.collage().is_some()));
    assert_eq!(pieces(&mut fx), 3);
    assert!(!fx.shows("dialog-ok"));
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);

    // A page of the screen's own shape, with a photo behind the others,
    // and a polaroid edge; made and set in one go.
    fx.act(|window, cx| {
        screen.update(cx, |screen, cx| {
            screen.change(window, cx, |settings| {
                settings.format = Format::Display(640, 400);
                settings.border = Border::Polaroid;
            });
        });
    });
    fx.act(|window, cx| window.click("collage-background", cx));
    // The picture kept for a photo that was the desktop's before.
    let kept = fx.dir.join("state/desktop");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("desktop-0001-abcd.jpg"), b"the last one").unwrap();
    let settings = fx.cx.update(|cx| screen.read(cx).collage.settings);
    assert!(matches!(settings.background, Background::Picture(_)));
    assert_eq!(settings.orientation, Orientation::Landscape);
    fx.shot("47-collage-polaroid");
    fx.act(|window, cx| window.click("collage-desktop", cx));
    let made = fx.dir.join("projects/Collages/collage.jpg");
    assert_eq!(
        *fx.outside.desktops.lock().unwrap(),
        std::slice::from_ref(&made)
    );
    let picture = image::open(&made).unwrap();
    assert_eq!((picture.width(), picture.height()), (640, 400));
    assert_eq!(
        fx.said(),
        ["The picture is now the background of your desktop."]
    );
    // The desktop has the collage now, where it is: nothing is kept
    // for it any more.
    assert_eq!(listing(&kept), Vec::<String>::new());
    // The photo used as the background is not what the next collage
    // starts with.
    assert!(
        fx.remembered().contains("format=display\n")
            && fx.remembered().contains("background=ffffff\n")
    );
    fx.act(|window, cx| window.click("dialog-ok", cx));

    // Escape on the screen itself leaves it at once, while nothing was
    // done there; and nothing is made.
    let collages = fx.dir.join("projects/Collages");
    fx.select("Varis", &[0, 1]);
    fx.update(MosaicApp::collage_screen);
    fx.act(|window, cx| window.click("collage-tab-clips", cx));
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.collage().is_none()));
    assert!(!fx.shows("dialog-ok"));
    assert_eq!(listing(&collages), ["collage.jpg"]);

    // A desktop that refuses the collage keeps what it had, and what
    // is kept for that; the collage is made all the same.
    std::fs::write(kept.join("desktop-0001-abcd.jpg"), b"the last one").unwrap();
    *fx.outside.desktop_fails.lock().unwrap() = Some(std::io::ErrorKind::PermissionDenied);
    fx.update(MosaicApp::collage_screen);
    fx.act(|window, cx| window.click("collage-desktop", cx));
    assert_eq!(
        fx.read(|view| view.error.clone()).as_deref(),
        Some("Could not set the desktop background: no")
    );
    assert_eq!(listing(&collages), ["collage-1.jpg", "collage.jpg"]);
    assert_eq!(listing(&kept), ["desktop-0001-abcd.jpg"]);
}

/// Something done to a collage.
type Work = fn(&mut CollageScreen, &mut Window, &mut Context<CollageScreen>);

#[test]
fn a_collage_that_was_worked_on_is_not_left_without_asking() {
    let mut fx = Fixture::new("ui-collage-close");
    fx.select("Varis", &[0, 1, 2]);
    fx.update(MosaicApp::collage_screen);
    let screen = fx.collage();
    let pieces = |fx: &mut Fixture| {
        let screen = fx.collage();
        fx.cx.update(|cx| screen.read(cx).collage.pieces.clone())
    };
    let changed = |fx: &mut Fixture| {
        let screen = fx.collage();
        fx.cx.update(|cx| screen.read(cx).changed())
    };
    // Looking is not doing: another tab, a picture selected.
    fx.act(|window, cx| window.click("collage-tab-clips", cx));
    fx.act(|window, cx| window.click("collage-tab-settings", cx));
    fx.act(|_, cx| screen.update(cx, |screen, _| screen.selected = Some(0)));
    assert!(!changed(&mut fx));
    // Nor is a setting changed and put back.
    fx.act(|window, cx| window.click("collage-shadows", cx));
    assert!(changed(&mut fx));
    fx.act(|window, cx| window.click("collage-shadows", cx));
    assert!(!changed(&mut fx));

    // The pictures scattered anew: Escape asks before that is lost.
    fx.act(|window, cx| window.click("collage-scramble", cx));
    let scattered = pieces(&mut fx);
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.collage().is_some()));
    assert!(fx.shows("dialog-ok") && fx.shows("dialog-cancel"));
    fx.shot("54-collage-close");
    // Escape again is the question's own: it goes, and the collage is
    // there as it was, with nothing asked anew.
    fx.act(|window, cx| window.press("escape", cx));
    assert!(!fx.shows("dialog-ok"));
    assert!(fx.read(|view| view.collage().is_some()));
    assert_eq!(pieces(&mut fx), scattered);
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);

    // The Close button asks the same, and Cancel stays.
    fx.act(|window, cx| window.click("collage-close", cx));
    assert!(fx.shows("dialog-ok"));
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    assert!(fx.read(|view| view.collage().is_some()));
    assert_eq!(pieces(&mut fx), scattered);
    // Delete, with the question up, is not the collage's.
    fx.act(|_, cx| screen.update(cx, |screen, _| screen.selected = Some(0)));
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.shows("dialog-ok"));
    fx.act(|window, cx| window.press("delete", cx));
    assert_eq!(pieces(&mut fx).len(), 3);
    // Answered, the screen is left and nothing was made.
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert!(fx.read(|view| view.collage().is_none()));
    assert!(!fx.shows("dialog-ok") && fx.shows("menu-file"));
    assert_eq!(listing(&fx.dir.join("projects/Collages")).len(), 0);

    // Each kind of work counts: a picture moved, one removed, a photo
    // dropped from those to choose from.
    let works: [Work; 3] = [
        |screen, _, _| screen.collage.move_to(0, (0.4, 0.4)),
        |screen, window, cx| {
            screen.selected = Some(1);
            screen.remove_selected(window, cx);
        },
        |screen, window, cx| {
            screen.picked = vec![2];
            screen.drop_picked(window, cx);
        },
    ];
    for work in works {
        fx.select("Varis", &[0, 1, 2]);
        fx.update(MosaicApp::collage_screen);
        let screen = fx.collage();
        fx.act(|window, cx| screen.update(cx, |screen, cx| work(screen, window, cx)));
        fx.act(|window, cx| window.click("collage-close", cx));
        assert!(fx.read(|view| view.collage().is_some()));
        fx.act(|window, cx| window.click("dialog-ok", cx));
        assert!(fx.read(|view| view.collage().is_none()));
    }
}

#[test]
fn the_movie_maker_plays_and_arranges_its_slides() {
    let mut fx = Fixture::new("ui-movie");
    fx.select("Nadal 2014", &[0, 1, 2]);
    fx.update(MosaicApp::movie_screen);
    let screen = fx.movie();
    let state = Fixture::movie_state;
    // A cover slide with what the photos are of, then the photos.
    assert_eq!(
        state(&mut fx),
        (vec![None, Some(0), Some(1), Some(2)], 0, false)
    );
    let (cover, transition, ready, preview) = fx.cx.update(|cx| {
        let screen = screen.read(cx);
        (
            screen.movie.slides[0].text.text.clone(),
            screen.movie.settings.transition,
            screen.job().is_some(),
            screen.preview.is_some(),
        )
    });
    assert!(cover.starts_with("Nadal 2014, "), "{cover}");
    assert_eq!(transition, Transition::PanAndZoom);
    assert!(ready && preview);
    assert!(!fx.shows("menu-file") && fx.shows("movie-create"));
    fx.shot("48-movie");

    // Short slides, so that the test is too.
    fx.act(|window, cx| {
        screen.update(cx, |screen, cx| {
            screen.change(window, cx, |settings| {
                settings.seconds = 1.;
                settings.overlap = 0.5;
                settings.size = (320, 240);
            });
        });
    });
    // Played, the preview moves on through the slides and stops at the
    // end.
    fx.act(|window, cx| window.click("movie-play", cx));
    assert!(state(&mut fx).2);
    for _ in 0..10 {
        fx.cx.advance_clock(Duration::from_millis(80));
        fx.settle();
    }
    let (time, current) = fx
        .cx
        .update(|cx| (screen.read(cx).time, screen.read(cx).current));
    assert!(
        (time - 0.8).abs() < 0.01 && current == 1,
        "{time} {current}"
    );
    fx.act(|window, cx| window.click("movie-play", cx));
    assert!(!state(&mut fx).2);
    fx.act(|window, cx| window.click("movie-play", cx));
    for _ in 0..40 {
        fx.cx.advance_clock(Duration::from_millis(80));
        fx.settle();
    }
    assert_eq!(state(&mut fx).1, 3);
    assert!(!state(&mut fx).2);

    // A slide dragged along the strip goes where it is let go.
    fx.act(|window, cx| window.drag_to(("slide", 1usize), ("slide", 3usize), cx));
    assert_eq!(
        state(&mut fx),
        (vec![None, Some(1), Some(2), Some(0)], 3, false)
    );
    // A text slide after the one shown, with its text typed in the
    // Slide tab.
    fx.act(|window, cx| window.click("movie-add-text", cx));
    assert_eq!(state(&mut fx).0, [None, Some(1), Some(2), Some(0), None]);
    assert_eq!(
        fx.cx.update(|cx| screen.read(cx).tab),
        super::movie::Tab::Slide
    );
    let field = fx.cx.update(|cx| screen.read(cx).text.clone());
    fx.act(|window, cx| field.read(cx).focus_handle(cx).focus(window, cx));
    fx.act(|window, cx| window.input("Fi", cx));
    // Delete in the field is the field's: the slide stays, the screen
    // too, and nothing is asked. Escape only leaves the field.
    fx.act(|window, cx| window.press("delete", cx));
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(state(&mut fx).0.len(), 5);
    assert!(fx.read(|view| view.movie().is_some()));
    assert!(!fx.shows("dialog-ok"));
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);
    fx.act(|window, cx| window.click("movie-bold", cx));
    fx.act(|window, cx| window.click(("movie-colour", 5usize), cx));
    fx.act(|window, cx| {
        screen.update(cx, |screen, cx| {
            screen.change_text(window, cx, |text| text.template = Template::Bottom);
        });
    });
    let text = fx
        .cx
        .update(|cx| screen.read(cx).movie.slides[4].text.clone());
    assert_eq!(
        (text.text.as_str(), text.bold, text.template),
        ("Fi", true, Template::Bottom)
    );
    assert_eq!(text.colour, super::edit::PALETTE[5]);
    fx.shot("49-movie-slide");
}

#[test]
fn a_movie_that_was_worked_on_is_not_left_without_asking() {
    let mut fx = Fixture::new("ui-movie-worked");
    fx.select("Nadal 2014", &[0, 1, 2]);
    fx.update(MosaicApp::movie_screen);
    let state = Fixture::movie_state;
    fx.act(|window, cx| window.click("movie-add-text", cx));
    let slides = [None, None, Some(0), Some(1), Some(2)];
    assert_eq!(state(&mut fx).0, slides);
    // Close asks before the new slide is lost, and so does Escape;
    // Escape in the question only takes the question away.
    fx.act(|window, cx| window.click("movie-close", cx));
    assert!(fx.shows("dialog-ok") && fx.read(|view| view.movie().is_some()));
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    fx.update(|view, window, cx| view.focus.focus(window, cx));
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.shows("dialog-ok"));
    fx.shot("55-movie-close");
    fx.act(|window, cx| window.press("escape", cx));
    assert!(!fx.shows("dialog-ok"));
    assert_eq!(state(&mut fx).0, slides);
    assert!(fx.read(|view| view.movie().is_some()));
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);
    fx.act(|window, cx| window.click("movie-close", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert!(fx.read(|view| view.movie().is_none()));
    assert!(!fx.shows("dialog-ok") && fx.shows("menu-file"));
    assert!(!fx.dir.join("projects/Movies").exists());
}

#[test]
fn a_movie_that_was_only_looked_at_is_left_at_once() {
    let mut fx = Fixture::new("ui-movie-close");
    fx.select("Nadal 2014", &[0, 1, 2]);
    fx.update(MosaicApp::movie_screen);
    let screen = fx.movie();
    let changed = |fx: &mut Fixture| {
        let screen = fx.movie();
        fx.cx.update(|cx| screen.read(cx).changed())
    };
    // The tabs, another slide, playing: none of it is work.
    fx.act(|window, cx| window.click("movie-tab-slide", cx));
    fx.act(|window, cx| window.click(("slide", 2usize), cx));
    fx.act(|window, cx| window.click("movie-play", cx));
    fx.cx.advance_clock(Duration::from_millis(80));
    fx.settle();
    fx.act(|window, cx| window.click("movie-play", cx));
    assert!(!changed(&mut fx));
    // Text typed on a slide is, until it is taken out again.
    let field = fx.cx.update(|cx| screen.read(cx).text.clone());
    fx.act(|window, cx| field.read(cx).focus_handle(cx).focus(window, cx));
    fx.act(|window, cx| window.input("a", cx));
    assert!(changed(&mut fx));
    // Escape in the field leaves the field and asks nothing.
    fx.act(|window, cx| window.press("escape", cx));
    assert!(!fx.shows("dialog-ok") && fx.read(|view| view.movie().is_some()));
    fx.act(|window, cx| field.read(cx).focus_handle(cx).focus(window, cx));
    fx.act(|window, cx| window.press("backspace", cx));
    assert!(!changed(&mut fx));
    // So are a setting, a slide moved and a slide added.
    fx.act(|window, cx| window.click("movie-tab-movie", cx));
    fx.act(|window, cx| window.click("movie-full-frame", cx));
    assert!(changed(&mut fx));
    fx.act(|window, cx| window.click("movie-full-frame", cx));
    fx.act(|window, cx| window.drag_to(("slide", 1usize), ("slide", 2usize), cx));
    assert!(changed(&mut fx));
    fx.act(|window, cx| window.drag_to(("slide", 2usize), ("slide", 1usize), cx));
    assert!(!changed(&mut fx));
    // With the list of transitions open, Escape is the list's, even
    // with something to lose.
    fx.act(|window, cx| window.click("movie-captions", cx));
    fx.act(|window, cx| window.click("movie-transition", cx));
    fx.act(|window, cx| window.press("escape", cx));
    assert!(!fx.shows("dialog-ok") && fx.read(|view| view.movie().is_some()));
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);
    fx.act(|window, cx| window.click("movie-captions", cx));

    // As it was opened, Escape leaves it without a word.
    fx.update(|view, window, cx| view.focus.focus(window, cx));
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.movie().is_none()));
    assert!(!fx.shows("dialog-ok") && fx.shows("menu-file"));
}

#[test]
fn the_movie_maker_takes_clips_and_audio_and_creates() {
    let mut fx = Fixture::new("ui-movie-create");
    fx.select("Nadal 2014", &[0, 1, 2]);
    fx.update(MosaicApp::movie_screen);
    let screen = fx.movie();
    let state = Fixture::movie_state;
    fx.act(|window, cx| {
        screen.update(cx, |screen, cx| {
            screen.change(window, cx, |settings| {
                settings.seconds = 1.;
                settings.overlap = 0.5;
                settings.size = (320, 240);
            });
        });
    });

    // Out of the field, Delete takes the slide shown out of the movie.
    fx.act(|window, cx| window.click(("slide", 1usize), cx));
    fx.update(|view, window, cx| view.focus.focus(window, cx));
    fx.act(|window, cx| window.press("delete", cx));
    assert_eq!(state(&mut fx).0, [None, Some(1), Some(2)]);
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);
    // Its photo is still among the clips, to be put back at the end.
    fx.act(|window, cx| window.click("movie-tab-clips", cx));
    fx.act(|window, cx| window.click("clips-add", cx));
    assert_eq!(state(&mut fx).0, [None, Some(1), Some(2), Some(0)]);
    fx.shot("50-movie-clips");

    // An audio track the photos are to fill: thirty seconds, says the
    // encoder, so each slide stays twelve (four of them, half shared).
    fx.act(|window, cx| {
        screen.update(cx, |screen, cx| {
            screen.set_audio(Some(PathBuf::from("/music/nadala.mp3")), window, cx);
            screen.change(window, cx, |settings| {
                settings.sync = mosaic_library::movie::Sync::FitPhotos;
            });
        });
    });
    let timing = fx.cx.update(|cx| screen.read(cx).timing());
    assert!((timing.total - 30.).abs() < 0.01 && (timing.seconds - 12.).abs() < 0.01);
    fx.act(|window, cx| window.click("movie-tab-movie", cx));
    fx.shot("51-movie-audio");
    fx.act(|window, cx| window.click("movie-clear", cx));
    assert!((fx.cx.update(|cx| screen.read(cx).timing()).total - 2.5).abs() < 0.01);

    // Created, it is not asked whether to lose it: what is said next
    // is where the movie is.
    fx.act(|window, cx| window.click("movie-create", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);
    assert!(fx.read(|view| view.movie().is_none() && !view.busy));
    let made = fx
        .dir
        .join("projects")
        .join("Movies")
        .join("Nadal 2014.mp4");
    assert!(made.is_file());
    let movies = fx.outside.movies.lock().unwrap().clone();
    assert_eq!(movies.len(), 1);
    let (spec, frames) = &movies[0];
    assert_eq!(
        (spec.size, spec.fps, spec.audio.clone()),
        ((320, 240), 30, None)
    );
    assert_eq!(*frames, 75);
    assert_eq!(
        fx.said(),
        [format!(
            "The movie was written to {} (0:03).",
            made.display()
        )]
    );
    // It is among the photos now, as Picasa's movies were: its folder
    // has joined the library, and it is the one selected there.
    let shown = fx.read(|view| {
        let movies = view
            .library
            .collections
            .iter()
            .find(|c| c.title == "Movies");
        let listed = movies.map_or_default(|c| c.photos.clone());
        let name = |id: &PhotoId| view.library.photo(*id).file_name.clone();
        let selected: Vec<String> = view.selected.iter().map(name).collect();
        (listed.iter().map(name).collect::<Vec<_>>(), selected)
    });
    assert_eq!(shown.0, ["Nadal 2014.mp4"]);
    assert_eq!(shown.1, ["Nadal 2014.mp4"]);
    fx.shot("52-movie-made");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(
        *fx.outside.opened.lock().unwrap(),
        std::slice::from_ref(&made)
    );
    let settings = fx.remembered();
    assert!(
        settings.contains(
            "[Movie]\ntransition=pan-zoom\nseconds=1.0\noverlap=0.50\nsize=320x240\n\
             captions=no\nfull_frame=no\n"
        ),
        "{settings}"
    );
}

#[test]
fn without_an_encoder_the_movie_maker_says_so() {
    let fx = Fixture::new("ui-movie-none");
    // foto_01 of Varis is given an edit that is not drawn here.
    let ini = fx.dir.join("photos/Varis/.picasa.ini");
    let mut fx = fx.restart_after(|| {
        std::fs::write(ini, "[foto_01.jpg]\r\nfilters=autolight=1;\r\n").unwrap();
    });
    fx.outside
        .no_encoder
        .store(true, std::sync::atomic::Ordering::Relaxed);
    fx.select("Varis", &[0, 1, 2]);
    fx.update(MosaicApp::movie_screen);
    let screen = fx.movie();
    let (slides, encoder, ready) = fx.cx.update(|cx| {
        let screen = screen.read(cx);
        (
            screen.movie.slides.len(),
            matches!(screen.encoder, super::movie::Found::Nothing),
            screen.job().is_some(),
        )
    });
    // The photo that cannot be drawn is left out, and said to be.
    assert_eq!(slides, 3);
    assert_eq!(
        fx.read(|view| view.error.clone()).as_deref(),
        Some("foto_01.jpg was left out: it has edits Mosaic cannot show yet (Auto contrast).")
    );
    // The movie can be put together and looked at, not written.
    assert!(encoder && !ready);
    fx.shot("53-movie-no-encoder");
    fx.act(|window, cx| window.click("movie-create", cx));
    assert!(fx.read(|view| view.movie().is_some() && !view.busy));
    assert!(!fx.dir.join("projects/Movies").exists());
    fx.act(|window, cx| window.click("movie-close", cx));
    assert!(fx.read(|view| view.movie().is_none()));
    assert!(fx.shows("menu-file"));
}
