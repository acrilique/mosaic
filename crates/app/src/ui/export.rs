//! Picasa's Export Picture to Folder: the dialog that asks where to and
//! how, and the export itself, which the library does behind the window.

use std::path::{Path, PathBuf};

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, ClickEvent, Context, FontWeight, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, px,
};
use mosaic_library::export::{self, Failure, Quality, SIZES, Size};

use super::dialogs::{Form, field, note};
use super::*;
use crate::state::ExportSettings;

/// What the status bar says meanwhile.
const EXPORTING: &str = "status.exporting";
/// Picasa's own choice of size, and the quality Custom starts from.
const DEFAULT_SIZE: u32 = 1600;
const DEFAULT_CUSTOM: u8 = 90;

/// A name that can be a folder's on any system.
pub(super) fn folder_name(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    name.trim().trim_start_matches('.').to_owned()
}

/// Where on the size slider a number of pixels is, or is nearest to.
fn nearest_stop(longest: u32) -> usize {
    let stops = SIZES.iter().enumerate();
    stops
        .min_by_key(|(_, size)| size.abs_diff(longest))
        .map_or(0, |(index, _)| index)
}

fn text_input(value: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).default_value(value.to_owned()))
}

/// What the dialog asks, as it is set now.
pub(super) struct ExportDialog {
    /// The folder the exported one is made in.
    pub(super) location: Option<PathBuf>,
    pub(super) folder: Entity<InputState>,
    resize: bool,
    /// Which of [`SIZES`] the picture is made to fit in, if `resize`.
    pub(super) size: Entity<SliderState>,
    quality: Quality,
    /// The quality Custom means; kept while another choice is made.
    pub(super) custom: Entity<SliderState>,
    watermark_on: bool,
    pub(super) watermark: Entity<InputState>,
    count: usize,
    _subscriptions: [Subscription; 2],
}

impl ExportDialog {
    fn new(
        settings: &ExportSettings,
        location: Option<PathBuf>,
        folder: &str,
        count: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (resize, longest) = match settings.size {
            Size::Original => (false, DEFAULT_SIZE),
            Size::LongestSide(longest) => (true, longest),
        };
        let size = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max((SIZES.len() - 1) as f32)
                .step(1.)
                .default_value(nearest_stop(longest) as f32)
        });
        let level = match settings.quality {
            Quality::Custom(level) => level,
            _ => DEFAULT_CUSTOM,
        };
        let custom = cx.new(|_| {
            SliderState::new()
                .min(1.)
                .max(100.)
                .step(1.)
                .default_value(f32::from(level))
        });
        // The numbers beside the sliders follow them.
        let follow = |slider: &Entity<SliderState>, cx: &mut Context<Self>| {
            cx.subscribe(slider, |_, _, _: &SliderEvent, cx| cx.notify())
        };
        let subscriptions = [follow(&size, cx), follow(&custom, cx)];
        ExportDialog {
            location,
            folder: text_input(folder, window, cx),
            resize,
            size,
            quality: settings.quality,
            custom,
            watermark_on: settings.watermark_on,
            watermark: text_input(&settings.watermark, window, cx),
            count,
            _subscriptions: subscriptions,
        }
    }

    fn longest(&self, cx: &App) -> u32 {
        let index = self.size.read(cx).value().end().round() as usize;
        SIZES[index.min(SIZES.len() - 1)]
    }

    pub(super) fn size(&self, cx: &App) -> Size {
        if self.resize {
            Size::LongestSide(self.longest(cx))
        } else {
            Size::Original
        }
    }

    pub(super) fn quality(&self, cx: &App) -> Quality {
        match self.quality {
            Quality::Custom(_) => Quality::Custom(self.custom.read(cx).value().end().round() as u8),
            quality => quality,
        }
    }

    /// The dialog's answers, in the form they are remembered in.
    fn settings(&self, cx: &App) -> ExportSettings {
        ExportSettings {
            location: self.location.clone(),
            size: self.size(cx),
            quality: self.quality(cx),
            watermark: self.watermark.read(cx).value().trim().to_owned(),
            watermark_on: self.watermark_on,
        }
    }

    fn browse(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr!("export.choose")),
        });
        cx.spawn_in(window, async move |dialog, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            dialog
                .update(cx, |dialog, cx| {
                    dialog.location = paths.into_iter().next().or(dialog.location.take());
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    fn render_quality(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let with_level =
            |name: SharedString, level: u8| SharedString::from(format!("{name} ({level})"));
        let choices = [
            (
                "export-automatic",
                tr!("export.automatic"),
                Quality::Automatic,
            ),
            (
                "export-normal",
                with_level(tr!("export.normal"), Quality::NORMAL),
                Quality::Normal,
            ),
            (
                "export-maximum",
                with_level(tr!("export.maximum"), Quality::MAXIMUM),
                Quality::Maximum,
            ),
            (
                "export-minimum",
                with_level(tr!("export.minimum"), Quality::MINIMUM),
                Quality::Minimum,
            ),
            (
                "export-custom",
                tr!("export.custom"),
                Quality::Custom(DEFAULT_CUSTOM),
            ),
        ];
        let custom = matches!(self.quality, Quality::Custom(_));
        let chosen = std::mem::discriminant(&self.quality);
        let radios = choices.into_iter().map(|(id, label, quality)| {
            Radio::new(id)
                .label(label)
                .checked(std::mem::discriminant(&quality) == chosen)
                .on_click(cx.listener(move |dialog, _: &bool, _, cx| {
                    // Custom keeps the value its slider is at.
                    dialog.quality = quality;
                    cx.notify();
                }))
        });
        let value = self.custom.read(cx).value().end().round();
        v_flex()
            .gap_1p5()
            .child(h_flex().gap_4().flex_wrap().children(radios))
            .when(custom, |this| {
                this.child(
                    h_flex()
                        .gap_3()
                        .child(div().w(px(260.)).child(Slider::new(&self.custom)))
                        .child(SharedString::from(format!("{value}"))),
                )
            })
    }
}

fn heading(text: SharedString) -> impl IntoElement {
    div().font_weight(FontWeight::BOLD).child(text)
}

impl Render for ExportDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let location = self.location.as_ref().map_or_else(
            || tr!("export.no_location"),
            |location| SharedString::from(location.display().to_string()),
        );
        let pixels = t!("export.pixels", n = self.longest(cx)).into_owned();
        let resize = self.resize;
        let size = |id: &'static str, label: SharedString, choice: bool| {
            Radio::new(id)
                .label(label)
                .checked(resize == choice)
                .on_click(cx.listener(move |dialog, _: &bool, _, cx| {
                    dialog.resize = choice;
                    cx.notify();
                }))
        };
        v_flex()
            .gap_3()
            .text_size(px(13.))
            .child(note(i18n::plural("export.count", self.count as u64)))
            .child(field(
                tr!("export.location"),
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .bg(color(LIGHTBOX))
                            .border_1()
                            .border_color(color(BORDER))
                            .truncate()
                            .child(location),
                    )
                    .child(
                        Button::new("export-browse")
                            .label(tr!("export.browse"))
                            .on_click(cx.listener(|_, _: &ClickEvent, window, cx| {
                                Self::browse(window, cx);
                            })),
                    ),
            ))
            .child(field(tr!("export.folder"), Input::new(&self.folder)))
            .child(heading(tr!("export.size")))
            .child(
                h_flex()
                    .gap_4()
                    .child(size("export-original", tr!("export.original"), false))
                    .child(size("export-resize", tr!("export.resize"), true)),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .w(px(260.))
                            .child(Slider::new(&self.size).disabled(!resize)),
                    )
                    .child(
                        div()
                            .when(!resize, |this| this.text_color(color(MUTED)))
                            .child(SharedString::from(pixels)),
                    ),
            )
            .child(heading(tr!("export.quality")))
            .child(self.render_quality(cx))
            .child(heading(tr!("export.watermark")))
            .child(
                Checkbox::new("export-watermark")
                    .label(tr!("export.add_watermark"))
                    .checked(self.watermark_on)
                    .on_click(cx.listener(|dialog, checked: &bool, _, cx| {
                        dialog.watermark_on = *checked;
                        cx.notify();
                    })),
            )
            .child(Input::new(&self.watermark).disabled(!self.watermark_on))
    }
}

impl MosaicApp {
    /// The name of the album or folder being looked at.
    pub(super) fn selection_title(&self) -> Option<String> {
        let key = self.selection_key().or_else(|| self.current.clone())?;
        let collection = self.library.position(&key)?;
        Some(self.library.collections[collection].title.clone())
    }

    /// Picasa's Export Picture to Folder, for the selected photos or the
    /// open one.
    pub(super) fn export_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.target_paths();
        if paths.is_empty() || self.busy {
            return;
        }
        // As in Picasa, the new folder is named after where the photos are.
        let name = folder_name(&self.selection_title().unwrap_or_default());
        let settings = self.settings.export.clone();
        let location = settings
            .location
            .clone()
            .or_else(|| self.export_dir.clone());
        let count = paths.len();
        let dialog = cx.new(|cx| ExportDialog::new(&settings, location, &name, count, window, cx));
        self.export_dialog = Some(dialog.downgrade());
        let mut form = Form::new(tr!("export.title"), tr!("export.ok"));
        form.width = 520.;
        let shown = dialog.clone();
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| shown.clone().into_any_element(),
            move |view, window, cx| {
                let (settings, folder) = {
                    let dialog = dialog.read(cx);
                    (
                        dialog.settings(cx),
                        dialog.folder.read(cx).value().trim().to_owned(),
                    )
                };
                view.settings.export = settings.clone();
                view.save_settings();
                let Some(location) = settings.location else {
                    view.error = Some(t!("error.export_nowhere").into_owned());
                    cx.notify();
                    return;
                };
                if folder.is_empty() || folder != folder_name(&folder) {
                    view.error = Some(t!("error.bad_name", name = folder).into_owned());
                    cx.notify();
                    return;
                }
                let to = location.join(folder);
                if export::in_own_folder(&paths, &to).is_some() {
                    let folder = to.display();
                    view.error = Some(t!("error.export_own_folder", folder = folder).into_owned());
                    cx.notify();
                    return;
                }
                let options = export::Options {
                    size: settings.size,
                    quality: settings.quality,
                    watermark: settings.watermark_on.then_some(settings.watermark),
                };
                view.export(&paths, &to, options, window, cx);
            },
        );
    }

    /// Exports off the UI thread, then says what became of it.
    pub(super) fn export(
        &mut self,
        paths: &[PathBuf],
        to: &Path,
        options: export::Options,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        // A caption still being typed belongs in the exported file too.
        self.commit_caption(window, cx);
        if self.busy {
            let (paths, to) = (paths.to_vec(), to.to_owned());
            self.pending.push(Box::new(move |view, window, cx| {
                view.export(&paths, &to, options, window, cx);
            }));
            return;
        }
        self.busy = true;
        self.busy_with = EXPORTING;
        self.error = None;
        cx.notify();
        let (paths, to) = (paths.to_vec(), to.to_owned());
        cx.spawn_in(window, async move |view, cx| {
            let folder = to.clone();
            let exported = cx
                .background_spawn(async move { export::export_all(&paths, &folder, &options) })
                .await;
            view.update_in(cx, |view, window, cx| {
                // First, so that the dialog is not one more thing waiting.
                view.end_busy(window, cx);
                match exported {
                    Ok(report) => view.report_export(&to, &report, window, cx),
                    Err(e) => view.error = Some(organise::file_error(&to, &e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn report_export(
        &mut self,
        to: &Path,
        report: &export::Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = to.display().to_string();
        let done = i18n::plural("export.done", report.exported.len() as u64);
        let mut lines = vec![done.replace("%{folder}", &folder)];
        // Allowed, as in Picasa, but not left for the user to wonder at.
        if !report.exported.is_empty() && self.in_library(to) {
            lines.push(t!("export.in_library").into_owned());
        }
        let converted = report.exported.iter().filter(|e| e.converted).count();
        if converted > 0 {
            lines.push(i18n::plural("export.converted", converted as u64));
        }
        for (path, failure) in &report.skipped {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            lines.push(match failure {
                Failure::Unsupported(edits) => {
                    let edits: Vec<String> = edits.iter().map(|e| edit::edit_name(e)).collect();
                    t!("export.unsupported", file = file, edits = edits.join(", ")).into_owned()
                }
                Failure::Other(error) => t!("error.file", file = file, error = error).into_owned(),
            });
        }
        let shown = (!report.exported.is_empty()).then(|| (tr!("export.show"), to.to_owned()));
        self.report_dialog(tr!("export.title"), lines, shown, window, cx);
    }
}
