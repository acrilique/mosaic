use chrono::{DateTime, Local};
use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{
    Disableable as _, Icon, IconName, Selectable as _, Sizable as _, h_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    ClickEvent, Context, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
    px,
};

use super::*;
use crate::model::{format_date, format_size};

const TRAY_THUMB: f32 = 40.;
const TRAY_SHOWN: usize = 4;

impl MosaicApp {
    pub(super) fn render_status(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let text = if let Some(error) = &self.error {
            error.clone()
        } else if let Some(notice) = self.notice.as_ref().filter(|_| !self.busy) {
            notice.clone()
        } else if let Some(progress) = &self.create.movie_progress {
            let percent = progress.percent.load(std::sync::atomic::Ordering::Relaxed);
            t!("status.movie", percent = percent).into_owned()
        } else if self.busy {
            t!(self.busy_with).into_owned()
        } else {
            match self.targets().as_slice() {
                [] if self.loading => t!("library.loading").into_owned(),
                [] => {
                    let pictures = self.library.photo_count() as u64;
                    let folders = self.library.folders.len() as u64;
                    t!(
                        "status.library",
                        pictures = i18n::plural("count.pictures", pictures),
                        folders = i18n::plural("count.folders", folders)
                    )
                    .into_owned()
                }
                [id] => {
                    let photo = self.library.photo(*id);
                    let date = DateTime::<Local>::from(photo.modified);
                    let unsaved = if self.library.info(*id).edits.is_identity() {
                        String::new()
                    } else {
                        format!("      {}", t!("status.unsaved"))
                    };
                    format!(
                        "{}      {}  {}      {}{unsaved}",
                        photo.file_name,
                        format_date(date.date_naive()),
                        date.format("%H:%M"),
                        format_size(photo.size),
                    )
                }
                many => {
                    let bytes = many.iter().map(|&id| self.library.photo(id).size).sum();
                    format!(
                        "{}      {}",
                        i18n::plural("count.selected", many.len() as u64),
                        format_size(bytes)
                    )
                }
            }
        };
        h_flex()
            .h(px(STATUS_HEIGHT))
            .px_3()
            .flex_shrink_0()
            .bg(color(STATUS))
            .border_t_1()
            .border_color(color(BORDER))
            .text_size(px(12.))
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(self.error.is_some(), |this| this.text_color(color(ERROR)))
                    .child(SharedString::from(text)),
            )
            .children(self.render_movie_stop(cx))
            .children(self.render_face_scan(cx))
    }

    /// Picasa's Back to Collage and Back to Movie Maker, in the tray
    /// while more photos are picked for one of them.
    fn back_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let label = if !self.create.picking {
            return None;
        } else if self.collage().is_some() {
            tr!("create.back_to_collage")
        } else {
            tr!("create.back_to_movie")
        };
        Some(
            Button::new("back-to-screen")
                .large()
                .primary()
                .label(label)
                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                    view.back_to_screen(window, cx);
                })),
        )
    }

    /// Picasa's blue album button: the selection goes to the album picked.
    fn album_button(&self, none: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let albums = self.library.album_list();
        Button::new("add-to-album")
            .large()
            .icon(Icon::new(Glyph::Album).text_color(color(ACCENT)))
            .tooltip(tr!("menu.add_to_album"))
            .disabled(none)
            .dropdown_menu(move |menu: PopupMenu, _, _| {
                let new = view.clone();
                let mut menu = menu
                    .item(PopupMenuItem::new(tr!("menu.new_album")).on_click(
                        move |_, window, cx| {
                            new.update(cx, |view, cx| view.new_album_dialog(window, cx));
                        },
                    ))
                    .separator();
                for album in &albums {
                    let view = view.clone();
                    let token = album.token.clone();
                    let name = album.name.clone().unwrap_or_default();
                    menu = menu.item(PopupMenuItem::new(SharedString::from(name)).on_click(
                        move |_, _, cx| {
                            view.update(cx, |view, cx| {
                                let targets = view.targets();
                                view.add_to_album(&token, &targets, cx);
                            });
                        },
                    ));
                }
                menu
            })
    }

    fn tags_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("tags")
            .large()
            .icon(Glyph::Tags)
            .tooltip(tr!("menu.tags"))
            .when(self.settings.tags_panel, ButtonVariants::primary)
            .selected(self.settings.tags_panel)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.toggle_tags_panel(window, cx);
            }))
    }

    fn people_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("people")
            .large()
            .icon(Glyph::Users)
            .tooltip(tr!("menu.people"))
            .when(self.settings.people_panel, ButtonVariants::primary)
            .selected(self.settings.people_panel)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.toggle_people_panel(window, cx);
            }))
    }

    fn properties_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("properties")
            .large()
            .icon(Glyph::Info)
            .tooltip(tr!("menu.properties"))
            .when(self.settings.properties_panel, ButtonVariants::primary)
            .selected(self.settings.properties_panel)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.toggle_properties_panel(window, cx);
            }))
    }

    /// Whether the faces of the open photo are framed on it.
    fn face_boxes_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("face-boxes")
            .large()
            .icon(Glyph::ScanFace)
            .tooltip(tr!("menu.show_faces"))
            .when(self.settings.face_boxes, ButtonVariants::primary)
            .selected(self.settings.face_boxes)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.toggle_face_boxes(cx);
            }))
    }

    fn slideshow_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("slideshow")
            .large()
            .icon(Glyph::Play)
            .tooltip(tr!("tray.slideshow"))
            .disabled(self.library.photo_count() == 0)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.enter_show(true, window, cx);
            }))
    }

    /// Picasa's Export button, for what is in the tray.
    fn export_button(&self, none: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("export")
            .large()
            .icon(Glyph::FolderOutput)
            .tooltip(tr!("tray.export"))
            .disabled(none || self.busy)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.export_dialog(window, cx);
            }))
    }

    fn print_button(&self, none: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        Button::new("print")
            .large()
            .icon(Glyph::Printer)
            .tooltip(tr!("tray.print"))
            .disabled(none || self.busy)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.print_dialog(window, cx);
            }))
    }

    /// The bottom right, as in Picasa: how large the thumbnails are, or
    /// the open photo.
    fn size_controls(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        if self.viewer.is_none() {
            let small = Icon::new(IconName::GalleryVerticalEnd).xsmall();
            let large = Icon::new(IconName::GalleryVerticalEnd);
            let slider = div().w(px(150.)).child(Slider::new(&self.slider));
            return vec![
                small.text_color(color(MUTED)).into_any_element(),
                slider.into_any_element(),
                large.text_color(color(MUTED)).into_any_element(),
                div().w_2().into_any_element(),
            ];
        }
        // A tool places things on the whole picture.
        let fixed = self
            .viewer
            .as_ref()
            .is_none_or(|v| v.tool.is_some() || v.video.is_some());
        let zoom = self.zoom(window);
        let whole = self.viewer.as_ref().is_some_and(|v| v.zoom.is_none());
        let actual = zoom.is_some_and(|zoom| (zoom - 1.).abs() < 0.001);
        // The slider follows what the wheel and the keys do.
        let position = self.zoom_position(window);
        if (self.zoom_slider.read(cx).value().end() - position).abs() > 0.001 {
            self.zoom_slider
                .update(cx, |slider, cx| slider.set_value(position, window, cx));
        }
        let percent = zoom.map_or_default(|zoom| format!("{:.0}%", zoom * 100.));
        vec![
            Button::new("zoom-fit")
                .icon(Glyph::Maximize)
                .tooltip(tr!("viewer.zoom_fit"))
                .when(whole, ButtonVariants::primary)
                .selected(whole)
                .disabled(fixed)
                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                    view.set_zoom(None, None, window, cx);
                }))
                .into_any_element(),
            Button::new("zoom-actual")
                .label("1:1")
                .tooltip(tr!("viewer.zoom_actual"))
                .when(actual, ButtonVariants::primary)
                .selected(actual)
                .disabled(fixed)
                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                    view.set_zoom(Some(1.), None, window, cx);
                }))
                .into_any_element(),
            div()
                .w(px(130.))
                .child(Slider::new(&self.zoom_slider).disabled(fixed))
                .into_any_element(),
            div()
                .w(px(44.))
                .text_size(px(12.))
                .text_color(color(MUTED))
                .child(SharedString::from(percent))
                .into_any_element(),
        ]
    }

    pub(super) fn render_tray(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let targets = self.targets();
        let none = targets.is_empty();
        // Picasa turned photos, not videos.
        let only_videos = !none && targets.iter().all(|&id| self.is_video(id));
        let all_starred = !none && targets.iter().all(|&id| self.library.info(id).starred);
        let tray: Vec<_> = targets
            .iter()
            .take(TRAY_SHOWN)
            .map(|&id| self.thumb_element(id, TRAY_THUMB, TRAY_THUMB, window, cx))
            .collect();
        let more = targets.len().saturating_sub(TRAY_SHOWN);

        h_flex()
            .h(px(TRAY_HEIGHT))
            .px_2()
            .gap_2()
            .flex_shrink_0()
            .bg(color(CHROME_DARK))
            .border_t_1()
            .border_color(color(BORDER))
            .child(
                // The Photo Tray: what the buttons beside it will act on.
                h_flex()
                    .w(px(SIDEBAR_WIDTH - 16.))
                    .h(px(52.))
                    .px_1p5()
                    .gap_1()
                    .flex_shrink_0()
                    .overflow_hidden()
                    .rounded(px(3.))
                    .bg(color(PANEL))
                    .border_1()
                    .border_color(color(BORDER))
                    .children(tray)
                    .when(none, |this| {
                        this.child(
                            div()
                                .px_1()
                                .text_color(color(MUTED))
                                .child(tr!("tray.title")),
                        )
                    })
                    .when(more > 0, |this| {
                        this.child(
                            div()
                                .px_1()
                                .text_color(color(MUTED))
                                .child(format!("+{more}")),
                        )
                    }),
            )
            .child(
                Button::new("star")
                    .large()
                    .icon(
                        Icon::new(if all_starred {
                            IconName::StarOff
                        } else {
                            IconName::StarFill
                        })
                        .text_color(color(STAR)),
                    )
                    .tooltip(if all_starred {
                        tr!("tray.remove_star")
                    } else {
                        tr!("tray.add_star")
                    })
                    .disabled(none)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.toggle_star(cx))),
            )
            .child(
                Button::new("rotate-ccw")
                    .large()
                    .icon(gpui_kit::assets::IconName::RotateCcw)
                    .tooltip(tr!("tray.rotate_ccw"))
                    .disabled(none || only_videos)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.rotate(3, window, cx);
                    })),
            )
            .child(
                Button::new("rotate-cw")
                    .large()
                    .icon(gpui_kit::assets::IconName::RotateCw)
                    .tooltip(tr!("tray.rotate_cw"))
                    .disabled(none || only_videos)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.rotate(1, window, cx);
                    })),
            )
            .child(self.album_button(none, cx))
            .child(self.slideshow_button(cx))
            .child(self.export_button(none, cx))
            .child(self.print_button(none, cx))
            .children(self.back_button(cx))
            .child(div().flex_1())
            .when(self.viewer.is_some(), |this| {
                this.child(self.face_boxes_button(cx))
            })
            .child(self.people_button(cx))
            .child(self.tags_button(cx))
            .child(self.properties_button(cx))
            .children(self.size_controls(window, cx))
    }
}
