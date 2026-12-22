//! Picasa's Print: the dialog that lays the photos out on paper and shows
//! the sheets, and the handing over of those sheets to a printer.
//!
//! gpui cannot print. The library writes the sheets as a PDF, which goes
//! to a printer of the system's print service where there is one (CUPS,
//! on Linux and macOS), or else is opened in the system's PDF viewer for
//! the user to print from.

use std::io;
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::Button;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, ClickEvent, Context, FontWeight, ImageSource, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _, Window,
    div, img, px,
};
use image::RgbImage;
use mosaic_library::print::{self, Fit, Label, Layout, Paper, Printers};

use super::dialogs::{Form, note};
use super::*;

/// What the status bar says meanwhile.
const PRINTING: &str = "status.printing";
/// How wide the sheet is shown, and how many pixels it is drawn with.
const PREVIEW_WIDTH: f32 = 300.;
const PREVIEW_PIXELS: u32 = 600;
/// The longest side of the photos the preview is laid out from.
const PROOF_PIXELS: u32 = 480;
const MAX_COPIES: u16 = 99;

/// Where the app reaches outside itself: printers and other programs.
/// The tests put their own in its place, so that none of them prints.
pub trait Outside: Send + Sync {
    fn printers(&self) -> Printers;
    fn print(&self, pdf: &Path, printer: &str, paper: Paper, title: &str) -> io::Result<()>;
    /// Opens a file or a folder with what the system uses for it: a
    /// video with its player. May take a few seconds, and is called off
    /// the window's thread.
    fn open(&self, path: &Path) -> io::Result<()>;
    /// Makes a picture the background of the desktop.
    fn set_desktop(&self, picture: &Path) -> io::Result<()>;
    /// What can write a movie as a video file, if the computer has it.
    fn movie_encoder(&self) -> Option<Arc<dyn mosaic_library::movie::Encoder>>;
    /// What can take a picture or a clip out of a video, if the
    /// computer has it.
    fn video(&self) -> Option<Arc<dyn mosaic_library::video::Tools>>;
    /// What knows of newer versions of the app and can put one in its
    /// place, if this copy of it is one that can be replaced.
    fn updates(&self) -> Option<Arc<dyn crate::update::Updates>>;
}

pub struct System;

impl Outside for System {
    fn printers(&self) -> Printers {
        print::printers()
    }

    fn print(&self, pdf: &Path, printer: &str, paper: Paper, title: &str) -> io::Result<()> {
        print::send(pdf, printer, paper, title)
    }

    fn open(&self, path: &Path) -> io::Result<()> {
        mosaic_library::open::open(path)
    }

    fn set_desktop(&self, picture: &Path) -> io::Result<()> {
        mosaic_library::desktop::set(picture)
    }

    fn movie_encoder(&self) -> Option<Arc<dyn mosaic_library::movie::Encoder>> {
        // Whichever ffmpeg the PATH leads to; none comes with the app.
        let found = mosaic_library::movie::Ffmpeg::find(Path::new("ffmpeg"))?;
        Some(Arc::new(found))
    }

    fn video(&self) -> Option<Arc<dyn mosaic_library::video::Tools>> {
        let found = mosaic_library::video::Ffmpeg::find(Path::new("ffmpeg"))?;
        Some(Arc::new(found))
    }

    fn updates(&self) -> Option<Arc<dyn crate::update::Updates>> {
        crate::update::system()
    }
}

/// What is to be printed, as the dialog was left.
pub(super) struct Job {
    photos: Arc<Vec<print::Photo>>,
    options: print::Options,
    /// `None` opens the sheets in the PDF viewer.
    printer: Option<String>,
    /// What to say afterwards of the photos that were left out.
    held_back: Vec<String>,
}

pub(super) struct PrintDialog {
    photos: Arc<Vec<print::Photo>>,
    held_back: Vec<String>,
    pub(super) options: print::Options,
    printers: Vec<String>,
    pub(super) printer: Option<String>,
    /// The photos small, by their place in `photos`: read when a sheet
    /// they are on is first shown. One that cannot be read has none.
    proofs: Vec<Option<Arc<RgbImage>>>,
    /// Which of the photos reading was tried for.
    tried: Vec<bool>,
    pub(super) page: usize,
    pub(super) preview: Option<Arc<RenderImage>>,
    preview_task: Option<Task<()>>,
    /// Held so that closing the dialog stops the asking.
    _printers: Task<()>,
}

impl PrintDialog {
    fn new(
        photos: Vec<print::Photo>,
        held_back: Vec<String>,
        options: print::Options,
        remembered: Option<String>,
        outside: Arc<dyn Outside>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Asking the print service can take a moment.
        let printers = cx.spawn_in(window, async move |dialog, cx| {
            let found = cx.background_spawn(async move { outside.printers() }).await;
            dialog
                .update(cx, |dialog, cx| {
                    // Only a printer chosen before is chosen again: paper
                    // is not spent on the strength of a default.
                    dialog.printer = remembered.filter(|name| found.names.contains(name));
                    dialog.printers = found.names;
                    cx.notify();
                })
                .ok();
        });
        cx.on_release(|dialog, cx| {
            if let Some(image) = dialog.preview.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        let mut dialog = PrintDialog {
            proofs: vec![None; photos.len()],
            tried: vec![false; photos.len()],
            photos: Arc::new(photos),
            held_back,
            options,
            printers: Vec::new(),
            printer: None,
            page: 0,
            preview: None,
            preview_task: None,
            _printers: printers,
        };
        dialog.refresh(window, cx);
        dialog
    }

    pub(super) fn page_count(&self) -> usize {
        print::pages(self.photos.len(), &self.options).len()
    }

    /// Changes how the sheets are laid out, and shows them so.
    pub(super) fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut print::Options),
    ) {
        change(&mut self.options);
        self.options.copies = self.options.copies.clamp(1, MAX_COPIES);
        self.page = self.page.min(self.page_count().saturating_sub(1));
        self.refresh(window, cx);
    }

    pub(super) fn show_page(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page.min(self.page_count().saturating_sub(1));
        self.refresh(window, cx);
    }

    /// Draws the sheet being looked at, behind the window.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheets = print::pages(self.photos.len(), &self.options);
        let on_sheet: Vec<usize> = sheets
            .get(self.page)
            .map_or_default(|sheet| sheet.iter().map(|slot| slot.photo).collect());
        let mut proofs: Vec<Option<Arc<RgbImage>>> = vec![None; self.photos.len()];
        let mut unread = Vec::new();
        for &photo in &on_sheet {
            if self.tried[photo] {
                proofs[photo].clone_from(&self.proofs[photo]);
            } else if !unread.contains(&photo) {
                unread.push(photo);
            }
        }
        let (photos, options, page) = (self.photos.clone(), self.options.clone(), self.page);
        cx.notify();
        // Replacing the task abandons a drawing the choices have overtaken.
        self.preview_task = Some(cx.spawn_in(window, async move |dialog, cx| {
            let (read, sheet) = cx
                .background_spawn(async move {
                    let read: Vec<(usize, Option<Arc<RgbImage>>)> = unread
                        .into_iter()
                        .map(|photo| {
                            let proof = print::proof(&photos[photo], PROOF_PIXELS);
                            (photo, proof.ok().map(Arc::new))
                        })
                        .collect();
                    for (photo, proof) in &read {
                        proofs[*photo].clone_from(proof);
                    }
                    let sheet = print::preview(&photos, &proofs, &options, page, PREVIEW_PIXELS);
                    (
                        read,
                        sheet.map(|sheet| images::to_render_image(sheet.into())),
                    )
                })
                .await;
            dialog
                .update_in(cx, |dialog, window, cx| {
                    for (photo, proof) in read {
                        dialog.proofs[photo] = proof;
                        dialog.tried[photo] = true;
                    }
                    if let Some(old) = std::mem::replace(&mut dialog.preview, sheet) {
                        cx.drop_image(old, Some(window));
                    }
                    cx.notify();
                })
                .ok();
        }));
    }

    fn job(&self) -> Job {
        Job {
            photos: self.photos.clone(),
            options: self.options.clone(),
            printer: self.printer.clone(),
            held_back: self.held_back.clone(),
        }
    }

    fn render_layouts(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let layouts = [
            ("print-wallet", tr!("print.wallet"), Layout::Wallet),
            ("print-3x5", tr!("print.3x5"), Layout::ThreeByFive),
            ("print-4x6", tr!("print.4x6"), Layout::FourBySix),
            ("print-5x7", tr!("print.5x7"), Layout::FiveBySeven),
            ("print-8x10", tr!("print.8x10"), Layout::EightByTen),
            ("print-page", tr!("print.full_page"), Layout::FullPage),
            (
                "print-contact",
                tr!("print.contact_sheet"),
                Layout::ContactSheet,
            ),
        ];
        let chosen = self.options.layout;
        v_flex()
            .gap_1()
            .children(layouts.into_iter().map(|(id, label, layout)| {
                Radio::new(id)
                    .label(label)
                    .checked(layout == chosen)
                    .on_click(cx.listener(move |dialog, _: &bool, window, cx| {
                        dialog.change(window, cx, |options| options.layout = layout);
                    }))
            }))
    }

    fn render_choices(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let options = &self.options;
        // A contact sheet always shows its pictures whole.
        let sheet = options.layout == Layout::ContactSheet;
        let fit = |id: &'static str, label: SharedString, fit: Fit| {
            Radio::new(id)
                .label(label)
                .checked(options.fit == fit && !sheet || sheet && fit == Fit::Shrink)
                .disabled(sheet)
                .on_click(cx.listener(move |dialog, _: &bool, window, cx| {
                    dialog.change(window, cx, |options| options.fit = fit);
                }))
        };
        let label = |id: &'static str, text: SharedString, label: Label| {
            Radio::new(id)
                .label(text)
                .checked(options.label == label)
                .on_click(cx.listener(move |dialog, _: &bool, window, cx| {
                    dialog.change(window, cx, |options| options.label = label);
                }))
        };
        let paper = |id: &'static str, text: SharedString, paper: Paper| {
            Radio::new(id)
                .label(text)
                .checked(options.paper == paper)
                .on_click(cx.listener(move |dialog, _: &bool, window, cx| {
                    dialog.change(window, cx, |options| options.paper = paper);
                }))
        };
        let copies = options.copies;
        let step = |id: &'static str, glyph: Glyph, by: i32| {
            let to = (i32::from(copies) + by).clamp(1, i32::from(MAX_COPIES)) as u16;
            Button::new(id)
                .icon(glyph)
                .disabled(to == copies)
                .on_click(cx.listener(move |dialog, _: &ClickEvent, window, cx| {
                    dialog.change(window, cx, |options| options.copies = to);
                }))
        };
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_4()
                    .child(fit("print-shrink", tr!("print.shrink"), Fit::Shrink))
                    .child(fit("print-crop", tr!("print.crop"), Fit::Crop)),
            )
            .child(heading(tr!("print.text")))
            .child(
                h_flex()
                    .gap_4()
                    .child(label("print-no-text", tr!("print.no_text"), Label::None))
                    .child(label("print-caption", tr!("print.caption"), Label::Caption))
                    .child(label("print-name", tr!("print.file_name"), Label::FileName)),
            )
            .child(heading(tr!("print.paper")))
            .child(
                h_flex()
                    .gap_4()
                    .child(paper("print-a4", "A4".into(), Paper::A4))
                    .child(paper("print-letter", tr!("print.letter"), Paper::Letter)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(heading(tr!("print.copies")))
                    .child(div().flex_1())
                    .child(step("print-fewer", Glyph::Minus, -1))
                    .child(div().w(px(24.)).text_center().child(copies.to_string()))
                    .child(step("print-more", Glyph::Plus, 1)),
            )
    }

    fn render_printers(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = self.printer.clone();
        let target = |index: usize, label: SharedString, printer: Option<String>| {
            Radio::new(("print-to", index))
                .label(label)
                .checked(printer == chosen)
                .on_click(cx.listener(move |dialog, _: &bool, _, cx| {
                    dialog.printer.clone_from(&printer);
                    cx.notify();
                }))
        };
        let printers = self.printers.iter().enumerate().map(|(index, name)| {
            target(
                index + 1,
                SharedString::from(name.clone()),
                Some(name.clone()),
            )
        });
        v_flex()
            .id("print-printers")
            .gap_1()
            .max_h(px(96.))
            .overflow_y_scroll()
            .children(printers.collect::<Vec<_>>())
            .child(target(0, tr!("print.viewer"), None))
    }

    fn render_preview(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (width, height) = self.options.paper.size();
        let shown = (PREVIEW_WIDTH, PREVIEW_WIDTH * height / width);
        let count = self.page_count();
        let page = self.page;
        let turn = |id: &'static str, glyph: Glyph, to: Option<usize>| {
            Button::new(id)
                .icon(glyph)
                .disabled(to.is_none_or(|to| to >= count))
                .on_click(cx.listener(move |dialog, _: &ClickEvent, window, cx| {
                    if let Some(to) = to {
                        dialog.show_page(to, window, cx);
                    }
                }))
        };
        v_flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                div()
                    .id("print-preview")
                    .w(px(shown.0))
                    .h(px(shown.1))
                    .bg(color(PANEL))
                    .border_1()
                    .border_color(color(BORDER))
                    .children(self.preview.clone().map(|sheet| {
                        img(ImageSource::Render(sheet))
                            .size_full()
                            .object_fit(ObjectFit::Fill)
                    }))
                    .test_support(),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(turn(
                        "print-previous",
                        Glyph::ChevronLeft,
                        page.checked_sub(1),
                    ))
                    .child(SharedString::from(
                        t!("print.page", page = (page + 1).min(count), pages = count).into_owned(),
                    ))
                    .child(turn("print-next", Glyph::ChevronRight, Some(page + 1))),
            )
    }
}

fn heading(text: SharedString) -> impl IntoElement {
    div().font_weight(FontWeight::BOLD).child(text)
}

impl Render for PrintDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let held_back = self.held_back.len() as u64;
        h_flex()
            .gap_4()
            .items_start()
            .text_size(px(13.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(heading(tr!("print.layout")))
                    .child(self.render_layouts(cx))
                    .child(self.render_choices(cx))
                    .child(heading(tr!("print.printer")))
                    .child(self.render_printers(cx))
                    .when(self.printer.is_none(), |this| {
                        this.child(note(tr!("print.viewer_hint")))
                    })
                    .when(held_back > 0, |this| {
                        this.child(note(i18n::plural("print.held_back", held_back)))
                    }),
            )
            .child(self.render_preview(cx))
    }
}

/// A name a file can have on any system.
fn file_name(title: &str) -> String {
    let name = export::folder_name(title);
    if name.is_empty() {
        "Mosaic".to_owned()
    } else {
        name
    }
}

/// Writes the sheets into `dir`, which holds nothing but the sheets of the
/// print before. Those are cleared away first, as far as they can be: a
/// viewer may still have one open.
fn write_sheets(dir: &Path, job: &Job, title: &str) -> io::Result<(PathBuf, print::Report)> {
    std::fs::create_dir_all(dir)?;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
    let name = file_name(title);
    let mut number = 0;
    let (file, path) = loop {
        let path = dir.join(match number {
            0 => format!("{name}.pdf"),
            n => format!("{name}-{n}.pdf"),
        });
        match std::fs::File::create_new(&path) {
            Ok(file) => break (file, path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    };
    let report = print::write_pdf(&job.photos, &job.options, io::BufWriter::new(file))?;
    Ok((path, report))
}

impl MosaicApp {
    /// Picasa's Print, for the selected photos or the open one.
    pub(super) fn print_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.ordered_tray();
        self.open_print_dialog(&targets, false, window, cx);
    }

    /// Picasa's Print Contact Sheet: every photo of the album or folder
    /// being looked at, small, with its name.
    pub(super) fn contact_sheet_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.selection_key().or_else(|| self.current.clone());
        let Some(collection) = key.and_then(|key| self.library.position(&key)) else {
            return;
        };
        let photos = self.library.collections[collection].photos.clone();
        self.open_print_dialog(&photos, true, window, cx);
    }

    fn open_print_dialog(
        &mut self,
        targets: &[PhotoId],
        contact_sheet: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if targets.is_empty() || self.busy {
            return;
        }
        // A photo with an edit that is not drawn here would be printed
        // as Picasa never showed it: it is left out, and said to be.
        let (photos, held_back) = self.drawable(targets);
        let remembered = self.settings.print.clone();
        let mut options = print::Options {
            paper: remembered.paper,
            layout: remembered.layout,
            fit: remembered.fit,
            label: remembered.label,
            copies: 1,
            title: self.selection_title(),
        };
        if contact_sheet {
            options.layout = Layout::ContactSheet;
            options.label = Label::FileName;
        }
        let outside = self.outside.clone();
        let dialog = cx.new(|cx| {
            PrintDialog::new(
                photos,
                held_back,
                options,
                remembered.printer,
                outside,
                window,
                cx,
            )
        });
        self.print_dialog = Some(dialog.downgrade());
        let mut form = Form::new(tr!("print.title"), tr!("print.ok"));
        form.width = 700.;
        let shown = dialog.clone();
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| shown.clone().into_any_element(),
            move |view, window, cx| {
                let job = dialog.read(cx).job();
                let print = &mut view.settings.print;
                print.paper = job.options.paper;
                print.fit = job.options.fit;
                print.printer.clone_from(&job.printer);
                // Asked for as a contact sheet, it says nothing of how
                // photos are printed the rest of the time.
                if !contact_sheet {
                    print.layout = job.options.layout;
                    print.label = job.options.label;
                }
                view.save_settings();
                view.print(job, window, cx);
            },
        );
    }

    /// Writes the sheets off the UI thread and hands them over, then says
    /// what became of it.
    fn print(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || job.photos.is_empty() {
            return;
        }
        self.busy = true;
        self.busy_with = PRINTING;
        self.error = None;
        cx.notify();
        let dir = self.print_dir.clone();
        let outside = self.outside.clone();
        let title = job.options.title.clone().unwrap_or_default();
        cx.spawn_in(window, async move |view, cx| {
            let printed = cx
                .background_spawn(async move {
                    let (pdf, report) = write_sheets(&dir, &job, &title)?;
                    if let Some(printer) = &job.printer {
                        outside.print(&pdf, printer, job.options.paper, &file_name(&title))?;
                    }
                    io::Result::Ok((pdf, report, job))
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                // First, so that the dialog is not one more thing waiting.
                view.end_busy(window, cx);
                match printed {
                    Ok((pdf, report, job)) => view.report_print(&pdf, &report, job, window, cx),
                    Err(e) => view.error = Some(t!("error.print", error = e).into_owned()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Hands a file or a folder to the system, and says so when the
    /// system had nothing to open it with.
    pub(super) fn open_outside(&mut self, path: &Path, cx: &mut Context<Self>) {
        let outside = self.outside.clone();
        let path = path.to_owned();
        cx.spawn(async move |view, cx| {
            let asked = path.clone();
            let opened = cx
                .background_spawn(async move { outside.open(&asked) })
                .await;
            if opened.is_err() {
                view.update(cx, |view, cx| {
                    let file = path.file_name().unwrap_or(path.as_os_str());
                    let file = file.to_string_lossy();
                    view.notice = None;
                    view.error = Some(t!("error.open", file = file).into_owned());
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn report_print(
        &mut self,
        pdf: &Path,
        report: &print::Report,
        job: Job,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pages = i18n::plural("print.pages", report.pages as u64);
        let first = if let Some(printer) = &job.printer {
            t!("print.sent", pages = pages, printer = printer)
        } else {
            self.open_outside(pdf, cx);
            t!("print.opened", pages = pages)
        };
        let mut lines = vec![first.into_owned()];
        lines.extend(job.held_back);
        for (path, error) in &report.failed {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            lines.push(t!("error.file", file = file, error = error).into_owned());
        }
        // The viewer may have come up behind the window, or not at all.
        let shown = job
            .printer
            .is_none()
            .then(|| (tr!("print.open_again"), pdf.to_owned()));
        self.report_dialog(tr!("print.title"), lines, shown, window, cx);
    }
}
