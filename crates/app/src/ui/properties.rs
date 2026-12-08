//! Picasa's Properties panel, which lists what a file says of itself,
//! and its "Histogram & Camera Information" box under the edit panel.

use std::time::SystemTime;

use chrono::{DateTime, Local};
use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FontWeight, ImageSource, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Window, div, img, px,
};
use mosaic_library::histogram::Histogram;
use mosaic_library::properties::{self, Field, Properties, Value};

use super::*;
use crate::model::{format_date, format_size};

pub(super) const PANEL_WIDTH: f32 = 236.;
/// The histogram is drawn at this size and shown at it.
const PLOT_WIDTH: u32 = 208;
const PLOT_HEIGHT: u32 = 56;

/// A file as it was when it was read: written again, it is another.
#[derive(Debug, Clone, PartialEq)]
struct Version {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

/// What was read of the file the panel and the histogram box are about.
#[derive(Default)]
pub(super) struct Shown {
    of: Option<Version>,
    /// `None` until it is read, and of a file that cannot be.
    pub(super) read: Option<Arc<Properties>>,
    /// Held so that another file's takes its place.
    task: Option<Task<()>>,
}

/// What the panel is about.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Subject {
    Photo(PhotoId),
    Several(Vec<PhotoId>),
    /// Nothing is selected: the album or folder being looked at.
    Collection(usize),
    Nothing,
}

/// The histogram of a picture, drawn. Off the UI thread: every pixel
/// of the picture is counted.
pub(super) fn plot(picture: &image::DynamicImage) -> Arc<RenderImage> {
    let plot = Histogram::of(picture).plot(PLOT_WIDTH, PLOT_HEIGHT);
    images::to_render_image(image::DynamicImage::ImageRgba8(plot))
}

fn label(field: Field) -> String {
    let key = format!("properties.field.{}", field.key());
    i18n::lookup(&key).unwrap_or(key)
}

fn date_and_time(time: SystemTime) -> String {
    let time = DateTime::<Local>::from(time);
    format!(
        "{}  {}",
        format_date(time.date_naive()),
        time.format("%H:%M:%S")
    )
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Text(text) => text.clone(),
        Value::Term(term) => {
            let key = format!("properties.term.{term}");
            i18n::lookup(&key).unwrap_or(key)
        }
        Value::Bytes(bytes) => format_size(*bytes),
        Value::Pixels(width, height) => {
            t!("properties.pixels", width = width, height = height).into_owned()
        }
        Value::Time(time) => date_and_time(*time),
        Value::Seconds(seconds) => video::clock(*seconds),
    }
}

impl MosaicApp {
    /// As in Picasa, the panels on the right take each other's place.
    pub(super) fn toggle_properties_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.properties_panel = !self.settings.properties_panel;
        if self.settings.properties_panel {
            self.settings.tags_panel = false;
            if self.settings.people_panel {
                self.settings.people_panel = false;
                self.cancel_face_tool(window, cx);
            }
        }
        self.save_settings();
        // The thumbnails have more or less room now.
        self.library_will_change();
        cx.notify();
    }

    pub(super) fn on_toggle_properties(
        &mut self,
        _: &ToggleProperties,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_properties_panel(window, cx);
    }

    /// Properties in the menu of a right click: the panel is shown, and
    /// stays if it already was.
    pub(super) fn show_properties_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.properties_panel {
            self.toggle_properties_panel(window, cx);
        }
    }

    pub(super) fn toggle_histogram(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.histogram = !self.settings.histogram;
        self.save_settings();
        if self.settings.histogram {
            // Counted with the picture, which is drawn again for it.
            self.refresh_picture(window, cx);
        } else if let Some(plot) = self.viewer.as_mut().and_then(|v| v.histogram.take()) {
            cx.drop_image(plot, Some(window));
        }
        cx.notify();
    }

    pub(super) fn properties_subject(&self) -> Subject {
        match self.targets().as_slice() {
            [id] => Subject::Photo(*id),
            [] => {
                let current = self.current.as_ref();
                let collection = current.and_then(|key| self.library.position(key));
                collection.map_or(Subject::Nothing, Subject::Collection)
            }
            several => Subject::Several(several.to_vec()),
        }
    }

    /// Reads the file the panel or the histogram box is about, behind
    /// the window, if it is not the one last read.
    pub(super) fn sync_properties(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let boxed = self.settings.histogram && self.viewer.is_some() && !self.viewing_video();
        let subject = match self.properties_subject() {
            Subject::Photo(id) if self.settings.properties_panel || boxed => Some(id),
            _ => None,
        };
        let wanted = subject.map(|id| {
            let photo = self.library.photo(id);
            Version {
                path: photo.path.clone(),
                size: photo.size,
                modified: photo.modified,
            }
        });
        if wanted == self.properties.of {
            return;
        }
        self.properties = Shown {
            of: wanted.clone(),
            ..Shown::default()
        };
        let Some(wanted) = wanted else {
            return;
        };
        let path = wanted.path.clone();
        self.properties.task = Some(cx.spawn_in(window, async move |view, cx| {
            let read = cx
                .background_spawn(async move { properties::read(&path) })
                .await;
            view.update(cx, |view, cx| {
                if view.properties.of.as_ref() == Some(&wanted) {
                    view.properties.read = read.ok().map(Arc::new);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// The lines of a file: what was read of it or, until that is
    /// there, what the library knows of every file.
    fn photo_lines(&self, id: PhotoId) -> Vec<(String, String)> {
        let photo = self.library.photo(id);
        let mut rows = if let Some(read) = &self.properties.read {
            read.rows.clone()
        } else {
            let folder = photo.path.parent().unwrap_or(&photo.path);
            let row = |field, value| properties::Property { field, value };
            vec![
                row(Field::Location, Value::Text(folder.display().to_string())),
                row(Field::FileSize, Value::Bytes(photo.size)),
                row(Field::FileDate, Value::Time(photo.modified)),
            ]
        };
        // Of a kind of video that is not read here, ffmpeg says the rest.
        let still = self.viewer.as_ref().filter(|viewer| viewer.id == id);
        if let Some(still) = still.and_then(|viewer| viewer.video.as_ref()) {
            let has = |rows: &[properties::Property], field| rows.iter().any(|r| r.field == field);
            let after = rows.iter().position(|row| row.field == Field::FileSize);
            let mut at = after.map_or(rows.len(), |at| at + 1);
            let size = still.probe.map(|probe| probe.size).or(still.facts.size);
            if let Some((width, height)) = size.filter(|_| !has(&rows, Field::Dimensions)) {
                let value = Value::Pixels(width, height);
                let field = Field::Dimensions;
                rows.insert(at, properties::Property { field, value });
            }
            if has(&rows, Field::Dimensions) {
                at += 1;
            }
            if still.seconds() > 0. && !has(&rows, Field::Duration) {
                let value = Value::Seconds(still.seconds());
                let field = Field::Duration;
                rows.insert(at, properties::Property { field, value });
            }
        }
        rows.iter()
            .map(|row| (label(row.field), value_text(&row.value)))
            .collect()
    }

    /// What the panel says: whose properties they are, and each with
    /// its value.
    pub(super) fn properties_listed(&self) -> (String, Vec<(String, String)>) {
        let size = |photos: &[PhotoId]| {
            let bytes = photos.iter().map(|&id| self.library.photo(id).size).sum();
            (label(Field::FileSize), format_size(bytes))
        };
        let location = |folder: &std::path::Path| {
            let folder = folder.display().to_string();
            (label(Field::Location), folder)
        };
        match self.properties_subject() {
            Subject::Photo(id) => {
                let name = self.library.photo(id).file_name.clone();
                (name, self.photo_lines(id))
            }
            Subject::Several(photos) => {
                let folder = |id: &PhotoId| self.library.photo(*id).path.parent();
                let first = photos.first().and_then(folder);
                let together = photos.iter().all(|id| folder(id) == first);
                let mut rows = Vec::new();
                rows.extend(first.filter(|_| together).map(location));
                rows.push(size(&photos));
                let name = i18n::plural("count.pictures", photos.len() as u64);
                (name, rows)
            }
            Subject::Collection(collection) => {
                let collection = &self.library.collections[collection];
                let mut rows = Vec::new();
                if let Key::Folder(folder) = &collection.key {
                    rows.push(location(folder));
                }
                let count = collection.photos.len().to_string();
                rows.push((t!("properties.pictures").into_owned(), count));
                rows.push(size(&collection.photos));
                (collection.title.clone(), rows)
            }
            Subject::Nothing => (String::new(), Vec::new()),
        }
    }

    /// What the tab of this name used to say of a photo, which Picasa
    /// had nowhere: the edits its ini lists, and which of them are not
    /// drawn here.
    fn render_edit_list(&self, id: PhotoId) -> Div {
        let info = self.library.info(id);
        let saved = self.library.photo(id).original.is_some();
        v_flex()
            .gap_0p5()
            .pt_1()
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .child(tr!("properties.edits")),
            )
            .when(info.edit_names.is_empty(), |this| {
                this.child(
                    div()
                        .pl_2()
                        .text_color(color(MUTED))
                        .child(tr!("properties.no_edits")),
                )
            })
            .children(info.edit_names.iter().map(|(name, shown)| {
                // Translations can be too long for one line of the panel.
                h_flex()
                    .pl_2()
                    .flex_wrap()
                    .gap_x_1()
                    .child(SharedString::from(name.clone()))
                    .when(!shown, |this| {
                        this.child(
                            div()
                                .text_color(color(MUTED))
                                .child(tr!("properties.not_shown")),
                        )
                    })
            }))
            .when(saved, |this| {
                this.child(
                    div()
                        .pl_2()
                        .text_color(color(MUTED))
                        .child(tr!("properties.saved_in_picasa")),
                )
            })
    }

    pub(super) fn render_properties_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let subject = self.properties_subject();
        let (name, rows) = self.properties_listed();
        // As Picasa laid them out: the name of each over its value,
        // with a line between one and the next.
        let rows = rows.into_iter().map(|(label, value)| {
            v_flex()
                .py_0p5()
                .border_b_1()
                .border_color(color(CHROME))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(SharedString::from(label)),
                )
                .child(
                    div()
                        .pl_2()
                        .text_color(color(MUTED))
                        .child(SharedString::from(value)),
                )
        });
        let edits = match subject {
            Subject::Photo(id) if !self.is_video(id) => Some(self.render_edit_list(id)),
            _ => None,
        };
        v_flex()
            .id("properties-panel")
            .w(px(PANEL_WIDTH))
            .flex_shrink_0()
            .p_2()
            .gap_2()
            .bg(color(PANEL))
            .border_l_1()
            .border_color(color(BORDER))
            .child(
                h_flex()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(MUTED))
                            .child(tr!("properties.title")),
                    )
                    .child(
                        Button::new("properties-close")
                            .ghost()
                            .xsmall()
                            .icon(Glyph::X)
                            .tooltip(tr!("properties.close"))
                            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                                view.toggle_properties_panel(window, cx);
                            })),
                    ),
            )
            .child(if subject == Subject::Nothing {
                div()
                    .text_size(px(12.))
                    .text_color(color(MUTED))
                    .child(tr!("properties.none_selected"))
            } else {
                div()
                    .font_weight(FontWeight::BOLD)
                    .child(SharedString::from(t!("properties.of", name = name)))
            })
            .child(
                v_flex()
                    .id("properties-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .children(edits),
            )
            .into_any_element()
    }

    /// Picasa's button beside the film strip.
    pub(super) fn histogram_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("histogram")
            .ghost()
            .icon(Glyph::ChartArea)
            .tooltip(tr!("histogram.toggle"))
            .when(self.settings.histogram, ButtonVariants::primary)
            .selected(self.settings.histogram)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.toggle_histogram(window, cx);
            }))
    }

    /// The camera's line of the box, as Picasa set it: what it is and
    /// its lens on the left, how it was set on the right.
    pub(super) fn camera_lines(&self) -> (Vec<String>, Vec<String>) {
        let Some(read) = &self.properties.read else {
            return (Vec::new(), Vec::new());
        };
        let camera = &read.camera;
        let focal = camera.focal_length.as_ref();
        let focal = focal.map(|length| t!("histogram.focal_length", length = length).into_owned());
        let equivalent = camera.focal_length_35.as_ref();
        let equivalent =
            equivalent.map(|length| t!("histogram.equivalent", length = length).into_owned());
        let iso = camera.iso.as_ref();
        let iso = iso.map(|iso| t!("histogram.iso", iso = iso).into_owned());
        let left = [camera.name.clone(), focal, equivalent];
        let right = [camera.exposure.clone(), camera.aperture.clone(), iso];
        (
            left.into_iter().flatten().collect(),
            right.into_iter().flatten().collect(),
        )
    }

    /// Picasa's "Histogram & Camera Information", at the foot of the
    /// edit panel.
    pub(super) fn render_histogram(&self) -> Option<Div> {
        if !self.settings.histogram {
            return None;
        }
        let plot = self.viewer.as_ref()?.histogram.clone();
        let (left, right) = self.camera_lines();
        let lines = |lines: Vec<String>| {
            v_flex().children(
                lines
                    .into_iter()
                    .map(|line| div().child(SharedString::from(line))),
            )
        };
        let frame = div()
            .w(px(PLOT_WIDTH as f32))
            .h(px(PLOT_HEIGHT as f32))
            .border_b_1()
            .border_color(color(BORDER));
        Some(
            v_flex()
                .mt_1()
                .p_1p5()
                .gap_1()
                .rounded(px(3.))
                .bg(color(LIGHTBOX))
                .border_1()
                .border_color(color(CHROME_DARK))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(12.))
                        .child(tr!("histogram.title")),
                )
                .child(frame.when_some(plot, |this, plot| {
                    this.child(
                        img(ImageSource::Render(plot))
                            .w(px(PLOT_WIDTH as f32))
                            .h(px(PLOT_HEIGHT as f32))
                            .object_fit(ObjectFit::Fill),
                    )
                }))
                .child(
                    h_flex()
                        .items_start()
                        .gap_2()
                        .text_size(px(11.))
                        .line_height(px(14.))
                        .child(lines(left).flex_1().min_w_0())
                        .child(lines(right).flex_shrink_0()),
                ),
        )
    }
}
