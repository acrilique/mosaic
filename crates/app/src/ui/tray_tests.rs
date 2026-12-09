//! Picasa's Photo Tray: Hold, Clear and Add To, what each command takes
//! of it, and what becomes of held photos when the library changes.

use std::path::Path;

use gpui_kit::component::WindowExt as _;
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Focusable as _, MouseButton};

use super::tests::Fixture;
use super::*;

/// No photo at all.
const NONE: [&str; 0] = [];

/// A photo as its folder on the disk and its file.
fn name(path: &Path) -> String {
    let folder = path.parent().and_then(Path::file_name).unwrap_or_default();
    let file = path.file_name().unwrap_or_default();
    format!("{}/{}", folder.to_string_lossy(), file.to_string_lossy())
}

fn names(view: &MosaicApp, photos: &[PhotoId]) -> Vec<String> {
    let photos = photos.iter();
    photos
        .map(|&id| name(&view.library.photo(id).path))
        .collect()
}

fn held(fx: &mut Fixture) -> Vec<String> {
    fx.read(|view| names(view, view.tray.held()))
}

fn in_tray(fx: &mut Fixture) -> Vec<String> {
    fx.read(|view| names(view, &view.tray_photos()))
}

fn selected(fx: &mut Fixture) -> Vec<String> {
    fx.read(|view| names(view, &view.selected))
}

fn asking(fx: &mut Fixture) -> bool {
    let mut asking = false;
    fx.act(|window, cx| asking = window.has_active_dialog(cx));
    asking
}

/// Whether the tray's three buttons can be pressed: Hold, Clear, Add To.
fn enabled(fx: &mut Fixture) -> [bool; 3] {
    let mut enabled = [false; 3];
    fx.act(|window, _| {
        enabled = ["tray-hold", "tray-clear", "add-to-album"]
            .map(|id| window.find(id).disabled() != Some(true));
    });
    enabled
}

fn shown(fx: &mut Fixture, title: &str) -> Vec<String> {
    let title = title.to_owned();
    fx.read(move |view| {
        let c = view.library.collections.iter().find(|c| c.title == title);
        c.map_or_default(|c| names(view, &c.photos))
    })
}

fn listing(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .collect();
    names.sort();
    names
}

fn hold(fx: &mut Fixture, title: &str, photos: &[usize]) {
    fx.select(title, photos);
    fx.act(|window, cx| window.press("ctrl-h", cx));
}

#[test]
fn photos_are_held_across_folders_released_and_cleared() {
    let mut fx = Fixture::new("ui-tray-hold");
    // With nothing in it the tray has nothing to hold, clear or add.
    assert_eq!(enabled(&mut fx), [false; 3]);
    fx.act(|window, cx| window.click("tray-hold", cx));
    fx.act(|window, cx| window.click("tray-clear", cx));
    assert_eq!(in_tray(&mut fx), NONE);
    assert!(!asking(&mut fx));
    fx.shot("70-tray-empty");

    // What is selected is in the tray, and stays there once held.
    fx.select("Varis", &[0, 1]);
    assert_eq!(in_tray(&mut fx), ["Varis/foto_01.jpg", "Varis/foto_02.jpg"]);
    assert_eq!(held(&mut fx), NONE);
    assert_eq!(enabled(&mut fx), [true; 3]);
    fx.shot("71-tray-selection");
    fx.act(|window, cx| window.press("ctrl-h", cx));
    assert_eq!(held(&mut fx), ["Varis/foto_01.jpg", "Varis/foto_02.jpg"]);
    // Held already: there is nothing more for Hold to do.
    assert_eq!(enabled(&mut fx), [false, true, true]);

    fx.select("Nadal 2014", &[3]);
    assert_eq!(selected(&mut fx), ["2014 Nadal/foto_04.jpg"]);
    assert_eq!(
        in_tray(&mut fx),
        [
            "Varis/foto_01.jpg",
            "Varis/foto_02.jpg",
            "2014 Nadal/foto_04.jpg"
        ]
    );
    assert_eq!(held(&mut fx).len(), 2);
    // The status bar counts what the commands will take.
    assert_eq!(fx.read(|view| view.targets().len()), 3);
    fx.shot("72-tray-held-and-selected");
    fx.act(|window, cx| window.click("tray-hold", cx));
    assert_eq!(held(&mut fx).len(), 3);

    // A held photo that is selected again is in the tray once.
    fx.select("Varis", &[1, 4]);
    assert_eq!(
        in_tray(&mut fx),
        [
            "Varis/foto_01.jpg",
            "Varis/foto_02.jpg",
            "2014 Nadal/foto_04.jpg",
            "Varis/foto_05.jpg"
        ]
    );

    // Clear takes out the photo picked in the tray, and no other: it
    // is neither held nor selected any more.
    fx.act(|window, cx| window.click(("tray-thumb", 1usize), cx));
    fx.shot("73-tray-picked");
    fx.act(|window, cx| window.click("tray-clear", cx));
    assert!(!asking(&mut fx));
    assert_eq!(
        held(&mut fx),
        ["Varis/foto_01.jpg", "2014 Nadal/foto_04.jpg"]
    );
    assert_eq!(selected(&mut fx), ["Varis/foto_05.jpg"]);
    // One that was only selected is taken out the same way.
    fx.act(|window, cx| window.click(("tray-thumb", 2usize), cx));
    fx.act(|window, cx| window.click("tray-clear", cx));
    assert_eq!(selected(&mut fx), NONE);
    assert_eq!(held(&mut fx).len(), 2);
    assert_eq!(enabled(&mut fx), [false, true, true]);

    // With none picked Clear empties the tray, after asking: what is
    // held may have taken a while to gather.
    fx.select("Estiu a la Costa Brava", &[2]);
    fx.act(|window, cx| window.click("tray-clear", cx));
    assert!(asking(&mut fx));
    fx.shot("74-tray-clear");
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    assert_eq!(in_tray(&mut fx).len(), 3);
    fx.act(|window, cx| window.click("tray-clear", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(in_tray(&mut fx), NONE);
    assert_eq!(selected(&mut fx), NONE);
    assert_eq!(enabled(&mut fx), [false; 3]);

    // A selection alone is cleared without a question.
    fx.select("Varis", &[0]);
    fx.act(|window, cx| window.click("tray-clear", cx));
    assert_eq!(in_tray(&mut fx), NONE);
    assert!(!asking(&mut fx));

    // A photo dragged into the tray is held, as in Picasa; it need not
    // be selected.
    let thumb = fx.thumb("Varis", 2);
    fx.act(|window, cx| window.drag_to(thumb, "photo-tray", cx));
    assert_eq!(held(&mut fx), ["Varis/foto_03.jpg"]);
    assert!(fx.read(|view| view.viewer.is_none()));
    assert_eq!(fx.error(), None);
}

#[test]
fn a_tray_with_many_photos_shows_them_smaller() {
    let mut fx = Fixture::new("ui-tray-many");
    fx.select("Varis", &[0]);
    fx.act(|window, cx| window.press("ctrl-a", cx));
    fx.act(|window, cx| window.press("ctrl-h", cx));
    fx.select("Nadal 2014", &[0]);
    fx.act(|window, cx| window.press("ctrl-a", cx));
    fx.act(|window, cx| window.press("ctrl-h", cx));
    assert_eq!(held(&mut fx).len(), 19);
    fx.shot("75-tray-many");
    // Each has its place in the tray, the last one too.
    fx.act(|window, cx| window.click(("tray-thumb", 18usize), cx));
    fx.act(|window, cx| window.click("tray-clear", cx));
    assert_eq!(held(&mut fx).len(), 18);
    assert!(!held(&mut fx).contains(&"2014 Nadal/foto_14.jpg".to_owned()));

    // More than can be made out: the rest are counted.
    fx.select("Estiu a la Costa Brava", &[0]);
    fx.act(|window, cx| window.press("ctrl-a", cx));
    assert_eq!(in_tray(&mut fx).len(), 27);
    fx.select("Millors fotos", &[0]);
    fx.act(|window, cx| window.press("ctrl-h", cx));
    fx.select("Estiu a la Costa Brava", &[0]);
    fx.act(|window, cx| window.press("ctrl-a", cx));
    // The album's photos are the folder's own.
    assert_eq!(in_tray(&mut fx).len(), 27);
    fx.shot("76-tray-full");
}

#[test]
fn what_is_about_the_photos_takes_the_whole_tray() {
    let mut fx = Fixture::new("ui-tray-commands");
    hold(&mut fx, "Varis", &[0]);
    fx.select("Nadal 2014", &[0, 1]);
    let three = [
        ("Varis", "foto_01.jpg"),
        ("2014 Nadal", "foto_01.jpg"),
        ("2014 Nadal", "foto_02.jpg"),
    ];

    // The star and the turns beside the tray.
    fx.act(|window, cx| window.click("star", cx));
    fx.act(|window, cx| window.press("ctrl-right", cx));
    for (folder, file) in three {
        assert_eq!(
            fx.section(folder, file),
            "star=yes\r\nrotate=rotate(1)\r\n",
            "{folder}/{file}"
        );
    }
    assert_eq!(fx.section("2014 Nadal", "foto_03.jpg"), "");

    // Add To, from the tray's own button.
    fx.act(|window, cx| window.click("add-to-album", cx));
    let mut entry = gpui_kit::Point::default();
    fx.act(|window, _| entry = window.find_by_label("Millors fotos").bounds().center());
    fx.act(|window, cx| {
        window.pointer_down(entry, MouseButton::Left, cx);
        window.pointer_up(entry, MouseButton::Left, cx);
    });
    assert_eq!(fx.error(), None);
    for (folder, file) in three {
        assert!(
            fx.section(folder, file).contains("albums=abc\r\n"),
            "{folder}/{file}"
        );
    }
    assert_eq!(shown(&mut fx, "Millors fotos").len(), 5);

    // File > New Album.
    fx.act(|window, cx| window.press("ctrl-n", cx));
    fx.act(|window, cx| window.input("Triades", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(
        shown(&mut fx, "Triades"),
        [
            "2014 Nadal/foto_01.jpg",
            "2014 Nadal/foto_02.jpg",
            "Varis/foto_01.jpg"
        ]
    );

    // Export: two of them have one name, and neither is lost.
    fx.act(|window, cx| window.click("export", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(
        listing(&fx.dir.join("exports/Nadal 2014")),
        ["foto_01-1.jpg", "foto_01.jpg", "foto_02.jpg"]
    );
    // (What the export says when it ends.)
    fx.act(|window, cx| window.click("dialog-cancel", cx));

    // Print lays out all three.
    fx.act(|window, cx| window.click("print", cx));
    let sheets = fx.read(|view| view.print_dialog.clone().unwrap().upgrade().unwrap());
    fx.act(|window, cx| window.click("print-page", cx));
    assert_eq!(fx.cx.update(|cx| sheets.read(cx).page_count()), 3);
    fx.act(|window, cx| window.click("dialog-cancel", cx));

    // The held photos are still held when all that is done.
    assert_eq!(held(&mut fx), ["Varis/foto_01.jpg"]);
    assert_eq!(in_tray(&mut fx).len(), 3);

    // A new name numbers them across their folders.
    fx.act(|window, cx| window.press("f2", cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("Triat", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(
        in_tray(&mut fx),
        [
            "Varis/Triat.jpg",
            "2014 Nadal/Triat-1.jpg",
            "2014 Nadal/Triat-2.jpg"
        ]
    );
    assert_eq!(held(&mut fx), ["Varis/Triat.jpg"]);
}

#[test]
fn deleting_and_hiding_are_about_the_selection() {
    let mut fx = Fixture::new("ui-tray-selection");
    hold(&mut fx, "Varis", &[0, 1]);

    // Hidden: the one selected, not the ones held from elsewhere.
    fx.select("Nadal 2014", &[0]);
    fx.update(|view, window, cx| view.set_hidden(true, window, cx));
    assert_eq!(fx.section("2014 Nadal", "foto_01.jpg"), "hidden=yes\r\n");
    assert_eq!(fx.ini("Varis"), "");
    assert_eq!(held(&mut fx), ["Varis/foto_01.jpg", "Varis/foto_02.jpg"]);

    // Out of an album: likewise.
    fx.select("Millors fotos", &[0]);
    fx.act(|window, cx| window.press("delete", cx));
    assert!(!asking(&mut fx));
    assert_eq!(shown(&mut fx, "Millors fotos"), ["2011 Estiu/foto_04.jpg"]);
    assert_eq!(held(&mut fx).len(), 2);

    // A held photo that is hidden leaves the tray, as it leaves the
    // selection: it would be exported or printed unseen.
    fx.select("Varis", &[1]);
    fx.update(|view, window, cx| view.set_hidden(true, window, cx));
    assert_eq!(fx.section("Varis", "foto_02.jpg"), "hidden=yes\r\n");
    assert_eq!(held(&mut fx), ["Varis/foto_01.jpg"]);

    // Delete from Disk asks about the selection and takes no more.
    fx.select("Nadal 2014", &[0, 1]);
    fx.act(|window, cx| window.press("delete", cx));
    assert!(asking(&mut fx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert!(fx.dir.join("photos/Varis/foto_01.jpg").is_file());
    if let Some(error) = fx.error() {
        // Some build machines have nowhere to put a trash.
        eprintln!("not deleted: {error}");
        return;
    }
    assert!(!fx.dir.join("photos/2014 Nadal/foto_02.jpg").exists());
    assert!(!fx.dir.join("photos/2014 Nadal/foto_03.jpg").exists());
    assert_eq!(held(&mut fx), ["Varis/foto_01.jpg"]);
    assert_eq!(in_tray(&mut fx), ["Varis/foto_01.jpg"]);
    #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
    {
        let ours: Vec<_> = trash::os_limited::list()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.original_parent.starts_with(&fx.dir))
            .collect();
        let _ = trash::os_limited::purge_all(ours);
    }
}

#[test]
fn held_photos_move_together_onto_a_folder() {
    let mut fx = Fixture::new("ui-tray-move");
    hold(&mut fx, "Nadal 2014", &[6]);
    hold(&mut fx, "Estiu a la Costa Brava", &[8]);
    fx.select("Nadal 2014", &[5]);
    let varis = fx.read(|view| {
        let mut collections = view.library.collections.iter();
        let collection = collections.position(|c| c.title == "Varis").unwrap();
        let mut rows = view.sidebar_rows.iter();
        rows.position(|row| row.collection() == Some(collection))
            .unwrap()
    });
    // Dragged by the selected one, everything in the tray comes along.
    let thumb = fx.thumb("Nadal 2014", 5);
    fx.act(|window, cx| window.drag_to(thumb, ("sidebar-row", varis), cx));
    assert!(asking(&mut fx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    // Held where they are now, and the one that was selected still is.
    assert_eq!(held(&mut fx), ["Varis/foto_07.jpg", "Varis/foto_09.jpg"]);
    assert_eq!(selected(&mut fx), ["Varis/foto_06.jpg"]);
    assert_eq!(shown(&mut fx, "Varis").len(), 8);
    assert_eq!(shown(&mut fx, "Nadal 2014").len(), 12);
    assert_eq!(shown(&mut fx, "Estiu a la Costa Brava").len(), 8);
    assert_eq!(in_tray(&mut fx).len(), 3);
}

#[test]
fn the_tray_follows_the_library_as_it_changes() {
    let mut fx = Fixture::new("ui-tray-library");
    hold(&mut fx, "Varis", &[1, 2, 3]);
    hold(&mut fx, "Nadal 2014", &[0, 13]);
    hold(&mut fx, "Estiu a la Costa Brava", &[4]);
    let varis = fx.dir.join("photos/Varis");
    let nadal = fx.dir.join("photos/2014 Nadal");

    // Renamed from the app, a held photo is held under its new name.
    fx.select("Varis", &[1]);
    let path = varis.join("foto_02.jpg");
    fx.update(move |view, window, cx| view.rename(&[path], "Zebra", false, false, window, cx));
    assert_eq!(fx.error(), None);
    assert_eq!(
        held(&mut fx),
        [
            "Varis/Zebra.jpg",
            "Varis/foto_03.jpg",
            "Varis/foto_04.jpg",
            "2014 Nadal/foto_01.jpg",
            "2014 Nadal/foto_14.jpg",
            "2011 Estiu/foto_05.jpg"
        ]
    );

    // Moved to another folder, likewise.
    let (path, to) = (varis.join("Zebra.jpg"), nadal.clone());
    fx.update(move |view, window, cx| view.move_photos(&[path], &to, window, cx));
    assert_eq!(fx.error(), None);
    assert_eq!(held(&mut fx)[0], "2014 Nadal/Zebra.jpg");
    assert_eq!(held(&mut fx).len(), 6);

    // Files that come and go behind the app's back shift every photo's
    // place in its folder: the held ones are still the same files.
    std::fs::copy(varis.join("foto_01.jpg"), varis.join("aaa.jpg")).unwrap();
    std::fs::copy(nadal.join("foto_02.jpg"), nadal.join("aaa.jpg")).unwrap();
    std::fs::remove_file(nadal.join("foto_01.jpg")).unwrap();
    let dirs = vec![varis.clone(), nadal.clone()];
    fx.update(move |view, window, cx| view.folders_changed(dirs, window, cx));
    assert_eq!(
        held(&mut fx),
        [
            "2014 Nadal/Zebra.jpg",
            "Varis/foto_03.jpg",
            "Varis/foto_04.jpg",
            "2014 Nadal/foto_14.jpg",
            "2011 Estiu/foto_05.jpg"
        ]
    );

    // Hidden by another program: let go of, as long as hidden photos
    // are not shown.
    std::fs::write(varis.join(".picasa.ini"), "[foto_04.jpg]\r\nhidden=yes\r\n").unwrap();
    let dirs = vec![varis.clone()];
    fx.update(move |view, window, cx| view.folders_changed(dirs, window, cx));
    assert_eq!(held(&mut fx).len(), 4);
    assert!(!held(&mut fx).contains(&"Varis/foto_04.jpg".to_owned()));

    // A search or a filter hides nothing from the tray: gathering what
    // several searches find is what it is for.
    fx.type_in(|view| view.search.clone(), "platja");
    assert_eq!(shown(&mut fx, "Varis").len(), 0);
    assert_eq!(held(&mut fx).len(), 4);
    fx.update(|view, _, cx| view.change_filter(cx, |filter| filter.query.clear()));

    // A folder taken out of the library takes its photos out of the tray.
    fx.update(move |view, window, cx| {
        let mut roots = view.roots.clone();
        state::set_mode(&mut roots, &nadal, Some(Mode::Excluded));
        view.set_roots(roots, window, cx);
    });
    assert_eq!(
        held(&mut fx),
        ["Varis/foto_03.jpg", "2011 Estiu/foto_05.jpg"]
    );
    assert_eq!(in_tray(&mut fx), held(&mut fx));

    // Looked through again from nothing, they are still the same files.
    fx.update(|view, window, cx| view.rescan(true, window, cx));
    assert_eq!(
        held(&mut fx),
        ["Varis/foto_03.jpg", "2011 Estiu/foto_05.jpg"]
    );
    assert_eq!(fx.error(), None);
}

#[test]
fn with_a_photo_open_the_tray_gathers_and_the_keys_are_the_photos() {
    let mut fx = Fixture::new("ui-tray-viewer");
    hold(&mut fx, "Nadal 2014", &[0]);
    fx.open("Varis", 0);
    // The open photo is in the tray beside what is held.
    assert_eq!(
        in_tray(&mut fx),
        ["2014 Nadal/foto_01.jpg", "Varis/foto_01.jpg"]
    );
    assert_eq!(enabled(&mut fx), [true; 3]);
    // Photos are held as they are looked at, one after the other.
    fx.act(|window, cx| window.press("ctrl-h", cx));
    fx.act(|window, cx| window.press("right", cx));
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(
        in_tray(&mut fx),
        [
            "2014 Nadal/foto_01.jpg",
            "Varis/foto_01.jpg",
            "Varis/foto_03.jpg"
        ]
    );
    assert_eq!(held(&mut fx).len(), 2);
    fx.shot("77-tray-viewer");

    // A star, a turn and an edit are the open photo's alone.
    fx.act(|window, cx| window.click("star", cx));
    fx.act(|window, cx| window.press("ctrl-right", cx));
    fx.update(|view, window, cx| view.batch_edit("bw", window, cx));
    assert_eq!(
        fx.ini("Varis"),
        "[foto_03.jpg]\r\nstar=yes\r\nrotate=rotate(1)\r\nfilters=bw=1;\r\n"
    );
    assert_eq!(
        fx.ini("2014 Nadal"),
        "[Picasa]\r\nname=Nadal 2014\r\ndate=42000.000000\r\n"
    );

    // What gathers takes the tray: Export, here.
    fx.act(|window, cx| window.click("export", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(
        listing(&fx.dir.join("exports/Varis")),
        ["foto_01-1.jpg", "foto_01.jpg", "foto_03.jpg"]
    );
    fx.act(|window, cx| window.click("dialog-cancel", cx));

    // Clear lets go of what is held; the open photo stays open, and in
    // the tray.
    fx.act(|window, cx| window.click("tray-clear", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(held(&mut fx), NONE);
    assert_eq!(in_tray(&mut fx), ["Varis/foto_03.jpg"]);
    assert_eq!(fx.viewed().as_deref(), Some("foto_03.jpg"));
    assert_eq!(enabled(&mut fx), [true, false, true]);
}

// A field on a Mac has Control+H for itself: it deletes backwards there.
#[test]
#[cfg_attr(target_os = "macos", ignore = "Control+H is the field's own on a Mac")]
fn hold_from_a_field_holds_and_does_nothing_else() {
    let mut fx = Fixture::new("ui-tray-keys");
    fx.select("Varis", &[0, 1]);
    fx.type_in(|view| view.search.clone(), "foto_0");
    fx.act(|window, cx| window.press("ctrl-h", cx));
    // Held, and the field is as it was, with the keys still its own.
    assert_eq!(held(&mut fx), ["Varis/foto_01.jpg", "Varis/foto_02.jpg"]);
    let field = fx.read(|view| view.search.clone());
    let mut typing = false;
    fx.act(|window, cx| typing = field.read(cx).focus_handle(cx).is_focused(window));
    assert!(typing);
    assert_eq!(
        fx.cx.update(|cx| field.read(cx).value().to_string()),
        "foto_0"
    );
    assert_eq!(selected(&mut fx).len(), 2);
    assert!(fx.read(|view| view.viewer.is_none()));
    assert!(!asking(&mut fx));
    assert_eq!(fx.ini("Varis"), "");

    // In the menu of Add To the key holds too, and picks nothing there.
    fx.select("Nadal 2014", &[2]);
    fx.act(|window, cx| window.click("add-to-album", cx));
    fx.act(|window, cx| window.press("ctrl-h", cx));
    assert_eq!(held(&mut fx).len(), 3);
    assert_eq!(selected(&mut fx), ["2014 Nadal/foto_03.jpg"]);
    assert!(fx.read(|view| view.viewer.is_none()));
    assert!(!asking(&mut fx));
    assert!(!fx.ini("2014 Nadal").contains("albums"));
    assert_eq!(fx.error(), None);
}

#[test]
fn a_collage_and_a_movie_take_the_tray_and_get_more_into_it() {
    let mut fx = Fixture::new("ui-tray-create");
    hold(&mut fx, "Varis", &[0, 1]);
    fx.select("Nadal 2014", &[0]);
    fx.update(MosaicApp::collage_screen);
    let screen = fx.read(|view| view.collage().expect("the collage screen"));
    let clips = |fx: &mut Fixture| fx.cx.update(|cx| screen.read(cx).clips.len());
    assert_eq!(clips(&mut fx), 3);

    // Get More: back in the library, photos are held from two folders,
    // and all of them come along, the ones it had once.
    fx.update(MosaicApp::get_more);
    assert_eq!(in_tray(&mut fx).len(), 3);
    hold(&mut fx, "Estiu a la Costa Brava", &[0]);
    fx.select("Nadal 2014", &[4, 5]);
    fx.shot("78-tray-get-more");
    fx.act(|window, cx| window.click("back-to-screen", cx));
    assert_eq!(clips(&mut fx), 6);
    assert_eq!(fx.error(), None);
    fx.update(MosaicApp::close_screen);

    // The Movie Maker begins with a slide for each photo of the tray.
    assert_eq!(in_tray(&mut fx).len(), 5);
    fx.update(MosaicApp::movie_screen);
    let screen = fx.read(|view| view.movie().expect("the movie maker"));
    let photos = fx.cx.update(|cx| {
        let slides = screen.read(cx).movie.slides.iter();
        slides.filter(|slide| slide.photo.is_some()).count()
    });
    assert_eq!(photos, 5);
    fx.update(MosaicApp::close_screen);

    // Add to Screensaver, of the same menu.
    fx.update(MosaicApp::add_to_screensaver);
    assert_eq!(fx.error(), None);
    assert_eq!(shown(&mut fx, "Screensaver").len(), 5);
}
