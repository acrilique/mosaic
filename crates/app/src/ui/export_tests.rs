//! Export and Print, driven through the window like the tests beside
//! these. Nothing is printed or opened: see `Recorded`.

use std::path::{Path, PathBuf};

use gpui_kit::test::TestWindowExt as _;
use mosaic_library::export::{Quality, SIZES, Size, jpeg_quality};
use mosaic_library::print::{Label, Layout, Paper};

use super::export::ExportDialog;
use super::print::PrintDialog;
use super::tests::{Fixture, build_library};
use super::*;
use crate::model::tests::temp_dir;

impl Fixture {
    /// A library where one photo of Varis has an edit that is not drawn
    /// here, and another is a PNG with an edit that is.
    fn with_awkward_photos(name: &str) -> Self {
        let dir = temp_dir(name);
        build_library(&dir.join("photos"));
        let varis = dir.join("photos/Varis");
        image::open(varis.join("foto_05.jpg"))
            .unwrap()
            .save(varis.join("foto_06.png"))
            .unwrap();
        std::fs::write(
            varis.join(".picasa.ini"),
            "[foto_01.jpg]\r\nfilters=autolight=1;\r\n[foto_06.png]\r\nfilters=bw=1;\r\n",
        )
        .unwrap();
        Self::start(dir)
    }

    fn export_dialog(&mut self) -> Entity<ExportDialog> {
        self.read(|view| view.export_dialog.clone().unwrap().upgrade().unwrap())
    }

    fn print_dialog(&mut self) -> Entity<PrintDialog> {
        self.read(|view| view.print_dialog.clone().unwrap().upgrade().unwrap())
    }

    fn report(&mut self) -> Vec<String> {
        self.read(|view| view.report.clone().unwrap_or_default())
    }

    fn settings_file(&self) -> String {
        std::fs::read_to_string(self.dir.join("state/settings.ini")).unwrap_or_default()
    }

    /// Keeps a file beside the screenshots, when those are kept.
    fn keep_beside_shots(&self, file: &Path, name: &str) {
        if let Some(dir) = &self.shots {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::copy(file, dir.join(name)).unwrap();
        }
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

/// How many pages a PDF says it has, and the size of the first.
fn pdf_pages(path: &Path) -> (usize, String) {
    let bytes = std::fs::read(path).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4"), "{}", path.display());
    let text = String::from_utf8_lossy(&bytes);
    let media = text.split("/MediaBox [").nth(1).unwrap();
    (
        text.matches("/Type /Page ").count(),
        media[..media.find(']').unwrap()].to_owned(),
    )
}

#[test]
fn export_writes_copies_with_their_edits() {
    let mut fx = Fixture::new("ui-export");
    let folder = fx.dir.join("photos/2011 Estiu");
    let ini = fx.ini("2011 Estiu");
    let before: Vec<Vec<u8>> = ["foto_01.jpg", "foto_02.jpg", "foto_04.jpg"]
        .iter()
        .map(|name| std::fs::read(folder.join(name)).unwrap())
        .collect();

    // foto_01 has no edits, foto_02 is cropped, foto_04 turned.
    fx.select("Estiu a la Costa Brava", &[0, 1, 3]);
    fx.act(|window, cx| window.press("secondary-shift-s", cx));
    let dialog = fx.export_dialog();
    // Where the app was told exports go, in a folder named as the one
    // the photos are from is shown.
    let exports = fx.dir.join("exports");
    let (location, name) = {
        let dialog = dialog.clone();
        fx.cx.update(|cx| {
            let dialog = dialog.read(cx);
            (
                dialog.location.clone(),
                dialog.folder.read(cx).value().to_string(),
            )
        })
    };
    assert_eq!(location, Some(exports.clone()));
    assert_eq!(name, "Estiu a la Costa Brava");
    fx.shot("27-export");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);
    assert!(!fx.read(|view| view.busy));

    let to = exports.join("Estiu a la Costa Brava");
    assert_eq!(listing(&to), ["foto_01.jpg", "foto_02.jpg", "foto_04.jpg"]);
    // Untouched, it is the same file; edited, the edits are in the copy.
    assert_eq!(std::fs::read(to.join("foto_01.jpg")).unwrap(), before[0]);
    let cropped = image::open(to.join("foto_02.jpg")).unwrap();
    assert_eq!((cropped.width(), cropped.height()), (150, 112));
    let turned = image::open(to.join("foto_04.jpg")).unwrap();
    assert_eq!((turned.width(), turned.height()), (200, 150));
    assert_eq!(
        fx.report(),
        [format!("3 pictures exported to {}.", to.display())]
    );
    // Neither the photos nor their ini were written to.
    for (name, bytes) in ["foto_01.jpg", "foto_02.jpg", "foto_04.jpg"]
        .iter()
        .zip(&before)
    {
        assert_eq!(&std::fs::read(folder.join(name)).unwrap(), bytes);
    }
    assert_eq!(fx.ini("2011 Estiu"), ini);
    assert_eq!(listing(&folder).len(), 10);
    fx.shot("28-export-done");
    // The button of the report shows the folder; here, it is only noted.
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(
        *fx.outside.opened.lock().unwrap(),
        std::slice::from_ref(&to)
    );
}

#[test]
fn export_settings_are_used_and_remembered() {
    let mut fx = Fixture::new("ui-export-settings");
    let exports = fx.dir.join("exports");
    let to = exports.join("Estiu a la Costa Brava");
    let original = std::fs::read(fx.dir.join("photos/2011 Estiu/foto_01.jpg")).unwrap();
    fx.select("Estiu a la Costa Brava", &[0, 1, 3]);
    fx.update(MosaicApp::export_dialog);
    fx.act(|window, cx| window.click("dialog-ok", cx));
    fx.act(|window, cx| window.click("dialog-cancel", cx));

    // Again, smaller than the smallest of them, at the lowest quality
    // and with a watermark: nothing exported before is replaced.
    let first = std::fs::read(to.join("foto_02.jpg")).unwrap();
    fx.act(|window, cx| window.click("export", cx));
    let dialog = fx.export_dialog();
    fx.act(|window, cx| window.click("export-resize", cx));
    fx.act(|window, cx| window.click("export-minimum", cx));
    fx.act(|window, cx| window.click("export-watermark", cx));
    fx.act({
        let dialog = dialog.clone();
        move |window, cx| {
            dialog.update(cx, |dialog, cx| {
                dialog
                    .size
                    .update(cx, |size, cx| size.set_value(0., window, cx));
                dialog.watermark.update(cx, |watermark, cx| {
                    watermark.set_value("© Família Simó", window, cx);
                });
            });
        }
    });
    let settings = {
        let dialog = dialog.clone();
        fx.cx.update(|cx| {
            let dialog = dialog.read(cx);
            (dialog.size(cx), dialog.quality(cx))
        })
    };
    assert_eq!(settings, (Size::LongestSide(SIZES[0]), Quality::Minimum));
    fx.shot("29-export-settings");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(
        listing(&to),
        [
            "foto_01-1.jpg",
            "foto_01.jpg",
            "foto_02-1.jpg",
            "foto_02.jpg",
            "foto_04-1.jpg",
            "foto_04.jpg"
        ]
    );
    assert_eq!(std::fs::read(to.join("foto_02.jpg")).unwrap(), first);
    // Written again even without edits, since a quality was asked for.
    let again = std::fs::read(to.join("foto_01-1.jpg")).unwrap();
    assert_eq!(jpeg_quality(&again), Some(Quality::MINIMUM));
    assert_ne!(again, original);

    // The choices are remembered, by the next run too.
    let remembered = fx.settings_file();
    let expected = format!(
        "[Export]\nlocation={}\nsize=320\nquality=minimum\nwatermark=© Família Simó\n\
         watermark_on=yes\n",
        exports.display()
    );
    assert!(
        remembered.replace("\r\n", "\n").contains(&expected),
        "{remembered}"
    );
    let mut fx = fx.restart();
    fx.select("Varis", &[0]);
    fx.act(|window, cx| window.press("secondary-shift-s", cx));
    let dialog = fx.export_dialog();
    let shown = fx.cx.update(|cx| {
        let dialog = dialog.read(cx);
        (
            dialog.size(cx),
            dialog.quality(cx),
            dialog.watermark.read(cx).value().to_string(),
            dialog.folder.read(cx).value().to_string(),
        )
    });
    assert_eq!(
        shown,
        (
            Size::LongestSide(320),
            Quality::Minimum,
            "© Família Simó".to_owned(),
            "Varis".to_owned()
        )
    );
    // A name that could not be a folder's is refused, and nothing made.
    fx.act(|window, cx| {
        dialog.update(cx, |dialog, cx| {
            dialog
                .folder
                .update(cx, |folder, cx| folder.set_value("a/b", window, cx));
        });
    });
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(
        fx.error().as_deref(),
        Some("\"a/b\" cannot be used as a name.")
    );
    assert_eq!(listing(&exports), ["Estiu a la Costa Brava"]);
}

#[test]
fn export_says_what_it_left_out_or_changed() {
    let mut fx = Fixture::with_awkward_photos("ui-export-awkward");
    // foto_01 (an edit that is not drawn), foto_02, and the PNG.
    fx.select("Varis", &[0, 1, 5]);
    fx.update(MosaicApp::export_dialog);
    fx.act(|window, cx| window.click("dialog-ok", cx));
    let to = fx.dir.join("exports").join("Varis");
    assert_eq!(listing(&to), ["foto_02.jpg", "foto_06.jpg"]);
    assert_eq!(
        fx.report(),
        [
            format!("2 pictures exported to {}.", to.display()),
            "1 picture in another format was exported as a JPEG.".to_owned(),
            "foto_01.jpg was left out: it has edits Mosaic cannot show yet (Auto contrast)."
                .to_owned(),
        ]
    );
    let grey = image::open(to.join("foto_06.jpg")).unwrap().to_rgb8();
    assert!(grey.pixels().all(|p| p[0].abs_diff(p[2]) < 8));
    fx.shot("30-export-left-out");

    // The open photo is exported alone, from the viewer too.
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    fx.open("Varis", 2);
    fx.act(|window, cx| window.press("secondary-shift-s", cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(listing(&to), ["foto_02.jpg", "foto_03.jpg", "foto_06.jpg"]);
}

#[test]
fn export_keeps_out_of_the_folder_the_photos_are_in() {
    let mut fx = Fixture::new("ui-export-own");
    let photos = fx.dir.join("photos");
    let varis = photos.join("Varis");
    fx.select("Varis", &[0, 1]);
    // Asked to export beside the folder under the folder's own name,
    // which is the folder: the name the dialog offers, wherever the
    // library is the place chosen.
    let export_to = |fx: &mut Fixture, location: PathBuf, name: &'static str| {
        fx.update(MosaicApp::export_dialog);
        let dialog = fx.export_dialog();
        fx.act(|window, cx| {
            dialog.update(cx, |dialog, cx| {
                dialog.location = Some(location);
                dialog
                    .folder
                    .update(cx, |folder, cx| folder.set_value(name, window, cx));
            });
        });
        fx.act(|window, cx| window.click("export-minimum", cx));
        fx.act(|window, cx| window.click("dialog-ok", cx));
    };
    export_to(&mut fx, photos.join("Varis/.."), "Varis");
    let refused = format!(
        "Nothing was exported: {} is the folder the pictures are in. \
         Choose another location or folder name.",
        photos.join("Varis/..").join("Varis").display()
    );
    assert_eq!(fx.error(), Some(refused));
    assert_eq!(fx.report(), Vec::<String>::new());
    assert_eq!(listing(&varis).len(), 5);

    // Another folder of the library is allowed, and said to be one.
    export_to(&mut fx, photos.clone(), "2014 Nadal");
    assert_eq!(fx.error(), None);
    let to = photos.join("2014 Nadal");
    assert_eq!(
        fx.report(),
        [
            format!("2 pictures exported to {}.", to.display()),
            "That folder is inside your library, so the copies show there as pictures too."
                .to_owned()
        ]
    );
    // Their names were taken there, by two of its fourteen photos; the
    // ini is the seventeenth file.
    assert_eq!(listing(&to).len(), 17);
    assert!(to.join("foto_01-1.jpg").is_file() && to.join("foto_02-1.jpg").is_file());
    assert_eq!(listing(&varis).len(), 5);
}

#[test]
fn print_lays_out_the_sheets_and_hands_them_over() {
    let mut fx = Fixture::new("ui-print");
    fx.select("Nadal 2014", &[0, 1, 2, 3, 4, 5]);
    fx.act(|window, cx| window.press("secondary-p", cx));
    let dialog = fx.print_dialog();
    // Whatever paper this computer's country uses.
    fx.act(|window, cx| window.click("print-a4", cx));
    let state = |fx: &mut Fixture, dialog: &Entity<PrintDialog>| {
        let dialog = dialog.clone();
        fx.cx.update(|cx| {
            let dialog = dialog.read(cx);
            (
                dialog.options.layout,
                dialog.options.copies,
                dialog.page_count(),
                dialog.page,
                dialog.printer.clone(),
            )
        })
    };
    // Picasa's 4 by 6, two to a sheet; and no printer until one is asked
    // for, so that nothing is printed by pressing Enter.
    assert_eq!(state(&mut fx, &dialog), (Layout::FourBySix, 1, 3, 0, None));
    let sheet = {
        let dialog = dialog.clone();
        fx.cx
            .update(|cx| dialog.read(cx).preview.clone().expect("a preview"))
    };
    assert_eq!(sheet.size(0).width.0, 600);
    assert_eq!(sheet.size(0).height.0, 849);
    fx.shot("31-print");

    fx.act(|window, cx| window.click("print-wallet", cx));
    assert_eq!(state(&mut fx, &dialog), (Layout::Wallet, 1, 1, 0, None));
    fx.act(|window, cx| window.click("print-more", cx));
    fx.act(|window, cx| window.click("print-name", cx));
    fx.act(|window, cx| window.click("print-crop", cx));
    fx.act(|window, cx| window.click("print-next", cx));
    // The other printer of the two the system has.
    fx.act(|window, cx| window.click(("print-to", 2usize), cx));
    assert_eq!(
        state(&mut fx, &dialog),
        (Layout::Wallet, 2, 2, 1, Some("Photo-Inkjet".to_owned()))
    );
    fx.shot("32-print-wallet");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);

    let pdf = fx.dir.join("cache/print/Nadal 2014.pdf");
    assert_eq!(
        *fx.outside.printed.lock().unwrap(),
        [(pdf.clone(), "Photo-Inkjet".to_owned(), Paper::A4)]
    );
    assert!(fx.outside.opened.lock().unwrap().is_empty());
    assert_eq!(pdf_pages(&pdf), (2, "0 0 595.28 841.89".to_owned()));
    assert_eq!(fx.report(), ["2 pages sent to Photo-Inkjet."]);
    fx.keep_beside_shots(&pdf, "print-wallet.pdf");
    fx.shot("33-print-sent");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    let remembered = fx.settings_file().replace("\r\n", "\n");
    assert!(
        remembered.contains(
            "[Print]\npaper=a4\nlayout=wallet\nfit=crop\nlabel=name\nprinter=Photo-Inkjet\n"
        ),
        "{remembered}"
    );

    // Folder > Print Contact Sheet: all fourteen photos of the folder,
    // named, on one sheet; this time for the PDF viewer.
    fx.update(MosaicApp::contact_sheet_dialog);
    let dialog = fx.print_dialog();
    assert_eq!(
        state(&mut fx, &dialog),
        (
            Layout::ContactSheet,
            1,
            1,
            0,
            Some("Photo-Inkjet".to_owned())
        )
    );
    let label = {
        let dialog = dialog.clone();
        fx.cx.update(|cx| dialog.read(cx).options.label)
    };
    assert_eq!(label, Label::FileName);
    fx.shot("34-contact-sheet");
    fx.act(|window, cx| window.click(("print-to", 0usize), cx));
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.outside.printed.lock().unwrap().len(), 1);
    assert_eq!(
        *fx.outside.opened.lock().unwrap(),
        std::slice::from_ref(&pdf)
    );
    assert_eq!(pdf_pages(&pdf).0, 1);
    assert_eq!(
        fx.report(),
        ["1 page opened in your PDF viewer. Print from there, at actual size."]
    );
    fx.keep_beside_shots(&pdf, "contact-sheet.pdf");
    // "Open Again", for a viewer that did not come up.
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.outside.opened.lock().unwrap().len(), 2);
    // A contact sheet is asked for by name: it is not how photos are
    // printed from then on.
    let remembered = fx.settings_file().replace("\r\n", "\n");
    assert!(
        remembered.contains("[Print]\npaper=a4\nlayout=wallet\nfit=crop\nlabel=name\nprinter=\n"),
        "{remembered}"
    );
}

#[test]
fn print_leaves_out_what_it_cannot_draw() {
    let mut fx = Fixture::with_awkward_photos("ui-print-awkward");
    fx.select("Varis", &[0, 1, 5]);
    fx.act(|window, cx| window.click("print", cx));
    let dialog = fx.print_dialog();
    fx.act(|window, cx| window.click("print-page", cx));
    let pages = fx.cx.update(|cx| dialog.read(cx).page_count());
    assert_eq!(pages, 2);
    fx.shot("35-print-left-out");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    let pdf: PathBuf = fx.dir.join("cache/print/Varis.pdf");
    assert_eq!(pdf_pages(&pdf).0, 2);
    assert_eq!(
        fx.report(),
        [
            "2 pages opened in your PDF viewer. Print from there, at actual size.",
            "foto_01.jpg was left out: it has edits Mosaic cannot show yet (Auto contrast)."
        ]
    );
    assert!(fx.outside.printed.lock().unwrap().is_empty());
}
