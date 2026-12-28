//! Albums, captions and tags, files, folders and the index, driven
//! through the window like the tests beside these.

use std::path::{Path, PathBuf};

use gpui_kit::test::TestWindowExt as _;
use mosaic_library::metadata;

use super::tests::{Fixture, show};
use super::*;
use crate::model::{FolderSort, FolderView, Kind};

impl Fixture {
    fn photo(&self, folder: &str, file: &str) -> PathBuf {
        self.dir.join("photos").join(folder).join(file)
    }

    /// The titles of the folders as listed, in order.
    fn folders(&mut self) -> Vec<String> {
        self.read(|view| {
            let folders = view.library.collections.iter();
            folders
                .filter(|c| c.kind == Kind::Folder)
                .map(|c| c.title.clone())
                .collect()
        })
    }

    /// The file names shown under a title, in order.
    fn shown(&mut self, title: &str) -> Vec<String> {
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

    fn sidebar_row(&mut self, title: &str) -> usize {
        let title = title.to_owned();
        self.read(move |view| {
            let collection = view
                .library
                .collections
                .iter()
                .position(|c| c.title == title);
            view.sidebar_rows
                .iter()
                .position(|row| collection.is_some() && row.collection() == collection)
                .expect("listed on the left")
        })
    }

    /// The thumbnail of a photo of a collection, by its place in it.
    pub(super) fn thumb(&mut self, title: &str, photo: usize) -> (&'static str, usize) {
        let first = show(self, title);
        let columns = self.read(|view| view.layout.0);
        ("thumb", (first + photo / columns) * 1000 + photo % columns)
    }

    /// Clicks photos of a collection: the first alone, the rest added.
    pub(super) fn select(&mut self, title: &str, photos: &[usize]) {
        for (n, &photo) in photos.iter().enumerate() {
            let thumb = self.thumb(title, photo);
            self.act(|window, cx| {
                let modifiers = if n == 0 {
                    gpui_kit::Modifiers::default()
                } else {
                    gpui_kit::Modifiers::secondary_key(cx)
                };
                window.click_with_modifiers(thumb, modifiers, cx);
            });
        }
    }

    pub(super) fn error(&mut self) -> Option<String> {
        self.read(|view| view.error.clone())
    }
}

/// Takes what a test deleted back out of the trash.
fn purge_trashed(under: &Path) {
    #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
    {
        let ours: Vec<_> = trash::os_limited::list()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.original_parent.starts_with(under))
            .collect();
        let _ = trash::os_limited::purge_all(ours);
    }
    let _ = under;
}

#[test]
fn albums_are_made_filled_emptied_and_deleted() {
    let mut fx = Fixture::new("ui-albums");
    fx.select("Varis", &[0, 2]);
    // Picasa's New Album: asks for a name and takes the selection.
    fx.act(|window, cx| window.press("secondary-n", cx));
    fx.act(|window, cx| window.input("Viatges", cx));
    fx.shot("13-new-album");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.shown("Viatges"), ["foto_01.jpg", "foto_03.jpg"]);
    let token = fx.read(|view| view.library.album_list()[1].token.clone());
    let ini = fx.ini("Varis");
    assert!(
        ini.starts_with(&format!(
            "[.album:{token}]\r\ntoken={token}\r\nname=Viatges\r\ndate=20"
        )),
        "{ini}"
    );
    assert_eq!(
        fx.section("Varis", "foto_03.jpg"),
        format!("albums={token}\r\n")
    );
    assert_eq!(
        fx.read(|view| view.current.clone()),
        Some(Key::Album(token.clone()))
    );

    // Dragging onto the album adds; onto Starred Photos, stars.
    let thumb = fx.thumb("Nadal 2014", 1);
    let album = fx.sidebar_row("Viatges");
    fx.act(|window, cx| window.drag_to(thumb, ("sidebar-row", album), cx));
    assert_eq!(fx.shown("Viatges").len(), 3);
    assert_eq!(
        fx.section("2014 Nadal", "foto_02.jpg"),
        format!("albums={token}\r\n")
    );
    assert!(fx.ini("2014 Nadal").contains(&format!(
        "[.album:{token}]\r\ntoken={token}\r\nname=Viatges"
    )));
    let starred = fx.sidebar_row("Starred Photos");
    let thumb = fx.thumb("Nadal 2014", 4);
    fx.act(|window, cx| window.drag_to(thumb, ("sidebar-row", starred), cx));
    assert_eq!(fx.section("2014 Nadal", "foto_05.jpg"), "star=yes\r\n");
    fx.shot("14-album");

    // Renamed in its properties, everywhere it is defined.
    let edited = token.clone();
    fx.update(move |view, window, cx| view.album_dialog(Some(&edited), window, cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("Viatges d'estiu", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.shown("Viatges d'estiu").len(), 3);
    for folder in ["Varis", "2014 Nadal"] {
        assert!(
            fx.ini(folder).contains("name=Viatges d'estiu\r\n"),
            "{folder}"
        );
    }

    // In an album the Delete key takes photos out of it, not off the disk.
    fx.select("Viatges d'estiu", &[0, 1, 2]);
    fx.act(|window, cx| window.press("delete", cx));
    assert!(fx.photo("Varis", "foto_01.jpg").is_file());
    assert_eq!(fx.section("Varis", "foto_03.jpg"), "");
    assert!(!fx.ini("Varis").contains(".album"));
    // Empty, it is still an album: the app keeps its own list of them.
    assert_eq!(fx.shown("Viatges d'estiu"), [""; 0]);
    assert!(fx.read(|view| view.library.position(&Key::Album(token.clone())).is_some()));

    // A photo put back through the button's menu, then the album deleted.
    fx.select("Varis", &[1]);
    let added = token.clone();
    fx.update(move |view, _, cx| {
        let targets = view.targets();
        view.add_to_album(&added, &targets, cx);
    });
    assert_eq!(fx.shown("Viatges d'estiu"), ["foto_02.jpg"]);
    let mut fx = fx.restart();
    assert_eq!(fx.shown("Viatges d'estiu"), ["foto_02.jpg"]);
    let deleted = token.clone();
    fx.update(move |view, window, cx| view.delete_album_dialog(&deleted, window, cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert!(fx.read(|view| view.library.position(&Key::Album(token.clone())).is_none()));
    assert_eq!(fx.ini("Varis"), "");
    assert_eq!(fx.error(), None);
}

#[test]
fn captions_and_tags_go_into_the_photo() {
    let mut fx = Fixture::new("ui-tags");
    let file = fx.photo("Varis", "foto_01.jpg");
    fx.open("Varis", 0);
    fx.update(|view, window, cx| {
        view.photo_caption.update(cx, |input, cx| {
            input.set_value("Capvespre a Dénia", window, cx);
        });
        view.commit_caption(window, cx);
    });
    assert_eq!(fx.error(), None);
    let written = metadata::read(&file).unwrap();
    assert_eq!(written.caption.as_deref(), Some("Capvespre a Dénia"));
    assert!(image::open(&file).is_ok());

    fx.act(|window, cx| window.click("tags", cx));
    fx.update(|view, window, cx| {
        view.new_tag.update(cx, |input, cx| {
            input.set_value("mar, posta de sol", window, cx);
        });
    });
    fx.act(|window, cx| window.click("tag-add", cx));
    fx.shot("15-caption-and-tags");
    let written = metadata::read(&file).unwrap();
    assert_eq!(written.tags, ["mar", "posta de sol"]);
    assert_eq!(written.caption.as_deref(), Some("Capvespre a Dénia"));
    assert_eq!(
        fx.read(MosaicApp::target_tags),
        [("mar".to_owned(), 1), ("posta de sol".to_owned(), 1)]
    );

    // Both are searched, and the search finds nothing else.
    fx.act(|window, cx| window.press("escape", cx));
    for query in ["posta", "dénia"] {
        fx.update(move |view, _, cx| view.change_filter(cx, |f| f.query = query.into()));
        assert_eq!(fx.shown("Varis"), ["foto_01.jpg"], "{query}");
        assert_eq!(fx.folders(), ["Varis"]);
    }
    fx.update(|view, _, cx| view.change_filter(cx, |f| f.query.clear()));

    // A tag for several photos at once; removing it from all of them.
    fx.select("Varis", &[0, 1]);
    fx.update(|view, window, cx| {
        view.new_tag
            .update(cx, |input, cx| input.set_value("mar", window, cx));
        view.add_typed_tag(window, cx);
    });
    assert_eq!(
        metadata::read(&fx.photo("Varis", "foto_02.jpg"))
            .unwrap()
            .tags,
        ["mar"]
    );
    assert_eq!(
        fx.read(MosaicApp::target_tags),
        [("mar".to_owned(), 2), ("posta de sol".to_owned(), 1)]
    );
    fx.shot("16-tags-panel");
    fx.act(|window, cx| window.click(("tag-remove", 0usize), cx));
    assert_eq!(metadata::read(&file).unwrap().tags, ["posta de sol"]);
    assert_eq!(
        metadata::read(&fx.photo("Varis", "foto_02.jpg"))
            .unwrap()
            .tags,
        [""; 0]
    );
    assert_eq!(fx.error(), None);

    // The next run knows it all without opening a photo.
    let mut fx = fx.restart();
    let id = fx.read(|view| view.library.id_of(&file).unwrap());
    assert_eq!(
        fx.read(|view| view.library.info(id).tags.clone()),
        ["posta de sol"]
    );
}

#[test]
fn photos_are_renamed_moved_hidden_and_deleted() {
    let mut fx = Fixture::new("ui-files");
    // Picasa's batch rename: one name, numbered.
    fx.select("Estiu a la Costa Brava", &[0, 1, 3]);
    fx.act(|window, cx| window.press("f2", cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("Platja", cx));
    fx.shot("17-rename");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(
        fx.shown("Estiu a la Costa Brava")[5..],
        ["foto_09.jpg", "Platja-1.jpg", "Platja-2.jpg", "Platja.jpg"]
    );
    // What the ini said of each photo still says it under the new name.
    assert!(
        fx.section("2011 Estiu", "Platja.jpg")
            .starts_with("star=yes\r\nalbums=abc\r\n")
    );
    assert_eq!(
        fx.section("2011 Estiu", "Platja-1.jpg"),
        "caption=A la platja\r\nfilters=crop64=1,20002000e000e000;enhance=1;\r\n"
    );
    assert_eq!(fx.section("2011 Estiu", "foto_01.jpg"), "");
    assert_eq!(fx.read(|view| view.selected.len()), 3);
    assert_eq!(fx.shown("Millors fotos"), ["Platja-2.jpg", "Platja.jpg"]);

    // Dragged onto a folder, photos move there, once confirmed: all three,
    // since the one dragged is one of the selected.
    let thumb = fx.thumb("Estiu a la Costa Brava", 8);
    let target = fx.sidebar_row("Varis");
    fx.act(|window, cx| window.drag_to(thumb, ("sidebar-row", target), cx));
    assert!(fx.photo("2011 Estiu", "Platja.jpg").is_file());
    fx.shot("18-move");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert!(!fx.photo("2011 Estiu", "Platja.jpg").exists());
    assert!(fx.photo("Varis", "Platja.jpg").is_file());
    assert!(
        fx.section("Varis", "Platja.jpg")
            .starts_with("star=yes\r\nalbums=abc\r\n")
    );
    assert!(
        fx.ini("Varis")
            .contains("[.album:abc]\r\nname=Millors fotos")
    );
    assert_eq!(
        fx.shown("Varis")[5..],
        ["Platja-1.jpg", "Platja-2.jpg", "Platja.jpg"]
    );
    assert_eq!(fx.shown("Estiu a la Costa Brava").len(), 6);
    assert_eq!(fx.shown("Maria Simó"), ["Platja.jpg"]);
    assert_eq!(fx.read(|view| view.selected.len()), 3);

    // Move to New Folder makes the folder beside the photos' own.
    fx.select("Varis", &[0, 1]);
    fx.update(MosaicApp::move_to_new_folder_dialog);
    fx.act(|window, cx| window.input("Triades", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.shown("Triades"), ["foto_01.jpg", "foto_02.jpg"]);
    assert!(fx.photo("Triades", "foto_02.jpg").is_file());

    // Hidden photos are not shown until asked for.
    fx.select("Varis", &[0]);
    fx.update(|view, window, cx| view.set_hidden(true, window, cx));
    assert_eq!(fx.section("Varis", "foto_03.jpg"), "hidden=yes\r\n");
    assert_eq!(fx.shown("Varis").len(), 5);
    fx.update(|view, _, cx| view.change_view(cx, |v| v.show_hidden = true));
    assert_eq!(fx.shown("Varis").len(), 6);
    fx.shot("19-hidden");
    fx.select("Varis", &[0]);
    fx.update(|view, window, cx| view.set_hidden(false, window, cx));
    assert_eq!(fx.section("Varis", "foto_03.jpg"), "");

    // Delete asks, then sends to the trash.
    fx.select("Varis", &[0, 1]);
    fx.act(|window, cx| window.press("delete", cx));
    assert!(fx.photo("Varis", "foto_03.jpg").is_file());
    fx.act(|window, cx| window.click("dialog-ok", cx));
    if let Some(error) = fx.error() {
        // Some build machines have nowhere to put a trash.
        eprintln!("not deleted: {error}");
        return;
    }
    assert!(!fx.photo("Varis", "foto_03.jpg").exists());
    assert_eq!(
        fx.shown("Varis"),
        ["foto_05.jpg", "Platja-1.jpg", "Platja-2.jpg", "Platja.jpg"]
    );
    assert_eq!(fx.read(|view| view.selected.len()), 0);
    purge_trashed(&fx.dir);
}

#[test]
fn the_viewer_follows_what_happens_to_its_photo() {
    let mut fx = Fixture::new("ui-viewer-files");
    let name = |fx: &mut Fixture| {
        fx.read(|view| {
            view.viewer
                .as_ref()
                .map(|v| view.library.photo(v.id).file_name.clone())
        })
    };
    fx.open("Varis", 1);
    fx.act(|window, cx| window.press("f2", cx));
    fx.act(|window, cx| window.press("secondary-a", cx));
    fx.act(|window, cx| window.input("Gat", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(name(&mut fx).as_deref(), Some("Gat.jpg"));
    assert!(fx.photo("Varis", "Gat.jpg").is_file());

    // Hidden, it makes way for the next one.
    fx.update(|view, window, cx| view.set_hidden(true, window, cx));
    assert_eq!(fx.section("Varis", "Gat.jpg"), "hidden=yes\r\n");
    // (The renamed photo was the last of its folder.)
    assert_eq!(name(&mut fx).as_deref(), Some("foto_05.jpg"));

    // So it does when its file goes from the disk behind the app's back.
    std::fs::remove_file(fx.photo("Varis", "foto_05.jpg")).unwrap();
    let dir = fx.dir.join("photos/Varis");
    fx.update(move |view, window, cx| view.folders_changed(vec![dir], window, cx));
    assert_eq!(name(&mut fx).as_deref(), Some("foto_04.jpg"));
    assert_eq!(fx.shown("Varis").len(), 3);
    assert_eq!(fx.error(), None);
}

/// The folders' part of the list in the tree view, each row as its depth
/// and name, directories with a slash.
fn tree_rows(fx: &mut Fixture) -> Vec<String> {
    fx.read(|view| {
        let start = view
            .sidebar_rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Group(Kind::Folder, _)))
            .unwrap();
        view.sidebar_rows[start + 1..]
            .iter()
            .map(|row| match row {
                SidebarRow::Dir { path, depth, .. } => {
                    format!("{depth} {}/", path.file_name().unwrap().to_string_lossy())
                }
                SidebarRow::Item {
                    collection, depth, ..
                } => format!("{depth} {}", view.library.collections[*collection].title),
                _ => String::new(),
            })
            .collect()
    })
}

#[test]
fn folder_views_sort_orders_and_the_date_filter() {
    let mut fx = Fixture::new("ui-views");
    assert_eq!(
        fx.folders(),
        ["Varis", "Nadal 2014", "Estiu a la Costa Brava"]
    );
    fx.update(|view, _, cx| view.change_view(cx, |v| v.folder_sort = FolderSort::Name));
    assert_eq!(
        fx.folders(),
        ["Estiu a la Costa Brava", "Nadal 2014", "Varis"]
    );
    fx.update(|view, _, cx| view.change_view(cx, |v| v.reverse = true));
    assert_eq!(
        fx.folders(),
        ["Varis", "Nadal 2014", "Estiu a la Costa Brava"]
    );

    // The tree: the folder the library starts from, with its folders in it.
    std::fs::create_dir_all(fx.dir.join("photos/Varis/2020/gener")).unwrap();
    std::fs::copy(
        fx.photo("Varis", "foto_01.jpg"),
        fx.photo("Varis/2020/gener", "neu.jpg"),
    )
    .unwrap();
    let varis = fx.dir.join("photos/Varis");
    fx.update(move |view, window, cx| view.folders_changed(vec![varis], window, cx));
    fx.act(|window, cx| window.click("folders-tree", cx));
    fx.shot("20-tree");
    assert_eq!(
        tree_rows(&mut fx),
        [
            "0 photos/",
            "1 Estiu a la Costa Brava",
            "1 Nadal 2014",
            "1 Varis",
            "2 2020/",
            "3 gener"
        ]
    );
    // Folding a directory away.
    let dir_row = fx.read(|view| {
        view.sidebar_rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Dir { depth: 2, .. }))
            .unwrap()
    });
    fx.act(|window, cx| window.click(("sidebar-row", dir_row), cx));
    assert_eq!(tree_rows(&mut fx).len(), 5);
    assert_eq!(fx.read(|view| view.settings.view.folders), FolderView::Tree);

    // The slider leaves out the older photos: at its end, all but the newest day's.
    fx.act(|window, cx| window.click("folders-flat", cx));
    let stamp =
        |day: u64| std::time::UNIX_EPOCH + Duration::from_secs(1_500_000_000 + day * 86_400);
    for (folder, day) in [
        ("2011 Estiu", 0),
        ("2014 Nadal", 50),
        ("Varis", 100),
        ("Varis/2020/gener", 100),
    ] {
        let dir = fx.dir.join("photos").join(folder);
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.path().extension().is_some_and(|e| e == "jpg") {
                let file = std::fs::File::options().write(true).open(entry.path());
                file.unwrap().set_modified(stamp(day)).unwrap();
            }
        }
    }
    fx.update(|view, window, cx| view.rescan(false, window, cx));
    fx.update(|view, window, cx| {
        view.date_slider
            .update(cx, |slider, cx| slider.set_value(0.4, window, cx));
        view.set_date_filter(0.4, cx);
    });
    fx.shot("21-date-filter");
    let since = fx.read(|view| view.library.filter().since).expect("a day");
    assert_eq!(since, chrono::NaiveDate::from_ymd_opt(2017, 8, 23).unwrap());
    assert_eq!(fx.shown("Estiu a la Costa Brava"), [""; 0]);
    assert_eq!(fx.shown("Nadal 2014").len(), 14);
    assert_eq!(fx.shown("Varis").len(), 5);
    fx.update(|view, _, cx| view.set_date_filter(0., cx));
    assert_eq!(fx.shown("Estiu a la Costa Brava").len(), 9);

    // All of it is how the next run starts.
    let mut fx = fx.restart();
    let view = fx.read(|view| view.settings.view);
    assert!(view.reverse && view.folder_sort == FolderSort::Name);
    assert_eq!(fx.folders()[0], "Varis");
}

#[test]
fn folders_are_followed_managed_and_indexed() {
    let mut fx = Fixture::new("ui-folders");
    let photos = fx.dir.join("photos");
    let index = fx.dir.join("cache/index.bin");
    let indexed = mosaic_library::index::load(&index);
    assert_eq!(indexed.len(), 3);
    assert!(
        indexed
            .iter()
            .flat_map(|f| &f.photos)
            .all(|p| p.embedded.is_some())
    );

    // What happens on disk shows without a refresh, once reported.
    std::fs::copy(
        fx.photo("Varis", "foto_01.jpg"),
        fx.photo("Varis", "nova.jpg"),
    )
    .unwrap();
    std::fs::create_dir_all(photos.join("Hivern")).unwrap();
    std::fs::copy(
        fx.photo("Varis", "foto_01.jpg"),
        fx.photo("Hivern", "neu.jpg"),
    )
    .unwrap();
    std::fs::write(
        photos.join("2014 Nadal/.picasa.ini"),
        "[Picasa]\r\nname=Nadal a casa\r\n[foto_01.jpg]\r\nstar=yes\r\n",
    )
    .unwrap();
    std::fs::remove_dir_all(photos.join("2011 Estiu")).unwrap();
    let changed = vec![
        photos.join("Varis"),
        photos.clone(),
        photos.join("2014 Nadal"),
    ];
    fx.select("Varis", &[1]);
    fx.update(move |view, window, cx| view.folders_changed(changed, window, cx));
    // All three are from today now; ones of the same day go by path.
    assert_eq!(fx.folders(), ["Nadal a casa", "Hivern", "Varis"]);
    assert_eq!(fx.shown("Varis").len(), 6);
    assert_eq!(fx.shown("Starred Photos"), ["foto_01.jpg"]);
    // The selection is still the photo it was.
    let selected = fx.read(|view| view.library.photo(view.selected[0]).file_name.clone());
    assert_eq!(selected, "foto_02.jpg");
    assert_eq!(mosaic_library::index::load(&index).len(), 3);

    // The Folder Manager: a folder inside the library is left out...
    fx.update(MosaicApp::folder_manager_dialog);
    fx.shot("22-folder-manager");
    let manager = fx.read(|view| view.folder_manager.clone().unwrap().upgrade().unwrap());
    let (hivern, varis) = (photos.join("Hivern"), photos.join("Varis"));
    fx.update(move |_, _, cx| {
        manager.update(cx, |manager, _| {
            manager.select(&hivern);
            manager.choose(None);
            manager.select(&varis);
            manager.choose(Some(Mode::Once));
        });
    });
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.folders(), ["Nadal a casa", "Varis"]);
    let saved = std::fs::read_to_string(fx.dir.join("state/folders.txt")).unwrap();
    let line = |prefix: &str, folder: &str| format!("{prefix}{}\n", photos.join(folder).display());
    assert_eq!(
        saved,
        format!("{}\n", photos.display()) + &line("exclude\t", "Hivern") + &line("once\t", "Varis")
    );

    // ... and one scanned once keeps what was found, whatever happens
    // there, until a refresh is asked for.
    std::fs::remove_file(fx.photo("Varis", "nova.jpg")).unwrap();
    let varis = photos.join("Varis");
    fx.update(move |view, window, cx| view.folders_changed(vec![varis], window, cx));
    fx.update(|view, window, cx| view.rescan(false, window, cx));
    assert_eq!(fx.shown("Varis").len(), 6);
    fx.update(|view, window, cx| view.rescan(true, window, cx));
    assert_eq!(fx.shown("Varis").len(), 5);

    // Remove from Mosaic, from the folder's own menu.
    let nadal = photos.join("2014 Nadal");
    fx.update(move |view, window, cx| view.remove_folder_dialog(&nadal, window, cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.folders(), ["Varis"]);
    assert!(photos.join("2014 Nadal/foto_01.jpg").is_file());

    // The next run shows the same from the index, before looking at the disk.
    let mut fx = fx.restart();
    assert_eq!(fx.folders(), ["Varis"]);
    assert_eq!(fx.error(), None);
}

#[test]
fn changes_on_disk_show_by_themselves() {
    let dir = crate::model::tests::temp_dir("ui-watch");
    super::tests::build_library(&dir.join("photos"));
    let mut fx = Fixture::start_watching(dir, true);
    assert_eq!(fx.shown("Varis").len(), 5);
    std::fs::copy(
        fx.photo("Varis", "foto_01.jpg"),
        fx.photo("Varis", "nova.jpg"),
    )
    .unwrap();
    std::fs::create_dir_all(fx.dir.join("photos/Hivern")).unwrap();
    std::fs::copy(
        fx.photo("Varis", "foto_01.jpg"),
        fx.photo("Hivern", "neu.jpg"),
    )
    .unwrap();
    // The system tells in its own time, and the app waits a little more
    // for the changes to end. (The clock of a test only moves when told.)
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while (fx.shown("Varis").len(), fx.shown("Hivern").len()) != (6, 1) {
        assert!(std::time::Instant::now() < deadline, "{:?}", fx.folders());
        std::thread::sleep(Duration::from_millis(50));
        fx.settle();
        fx.cx.advance_clock(SETTLE);
        fx.settle();
    }
    assert_eq!(fx.error(), None);
}

#[test]
fn a_right_click_is_about_the_photo_under_it() {
    use gpui_kit::test::TestQueryExt as _;

    let mut fx = Fixture::new("ui-menu");
    fx.select("Varis", &[0, 1]);
    // On one of the selected photos, the selection stays; elsewhere, the
    // photo under the pointer becomes it.
    let inside = fx.thumb("Varis", 1);
    fx.act(|window, cx| window.right_click(inside, cx));
    assert_eq!(fx.read(|view| view.selected.len()), 2);
    fx.act(|window, cx| window.press("escape", cx));
    let outside = fx.thumb("Varis", 3);
    fx.act(|window, cx| window.right_click(outside, cx));
    fx.shot("23-photo-menu");
    let selected = fx.read(|view| {
        let names = view.selected.iter();
        names
            .map(|&id| view.library.photo(id).file_name.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(selected, ["foto_04.jpg"]);
    // The menu is Picasa's: albums, the star, hiding, then the file itself.
    let labels = fx
        .cx
        .update_window(fx.window, |_, window, _| {
            [
                "View and Edit",
                "Add to Album",
                "Hide",
                "Rename…",
                "Delete from Disk",
            ]
            .map(|label| window.try_find_by_label(label).is_some())
        })
        .unwrap();
    assert_eq!(labels, [true; 5]);
}

#[test]
fn a_long_list_on_the_left_is_dragged_by_its_scrollbar() {
    let dir = crate::model::tests::temp_dir("ui-sidebar-scrollbar");
    let photos = dir.join("photos");
    super::tests::build_library(&photos);
    for n in 0..40 {
        let folder = photos.join(format!("Carpeta {n:02}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy(photos.join("Varis/foto_01.jpg"), folder.join("foto_01.jpg")).unwrap();
    }
    let mut fx = Fixture::start(dir);
    let list = |fx: &mut Fixture| {
        fx.read(|view| {
            let handle = view.sidebar_scroll.0.borrow().base_handle.clone();
            (handle.bounds(), handle.offset().y, handle.max_offset().y)
        })
    };
    fx.update(|view, _, cx| {
        view.sidebar_scroll
            .scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
        cx.notify();
    });
    let (bounds, top, most) = list(&mut fx);
    assert_eq!(top, px(0.));
    assert!(most > px(0.));
    let current = fx.read(|view| view.current.clone());
    fx.shot("sidebar-scrollbar");

    let from = point(bounds.right() - px(7.), bounds.top() + px(20.));
    let to = point(from.x, bounds.bottom());
    fx.act(|window, cx| window.drag(from, to, cx));
    assert_eq!(list(&mut fx).1, -most);
    // The rows under the bar were not clicked, and the list stays put.
    assert_eq!(fx.read(|view| view.current.clone()), current);
    fx.shot("sidebar-scrollbar-end");
}
