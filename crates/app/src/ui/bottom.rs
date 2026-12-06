use chrono::{DateTime, Local};
use gpui_kit::component::button::Button;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _, h_flex};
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
    pub(super) fn render_status(&mut self, _: &mut Context<Self>) -> impl IntoElement {
        let text = if let Some(error) = &self.error {
            error.clone()
        } else if self.busy {
            t!("status.saving").into_owned()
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
            .when(self.error.is_some(), |this| this.text_color(color(ERROR)))
            .child(div().truncate().child(SharedString::from(text)))
    }

    pub(super) fn render_tray(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let targets = self.targets();
        let none = targets.is_empty();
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
                    .disabled(none)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.rotate(3, window, cx);
                    })),
            )
            .child(
                Button::new("rotate-cw")
                    .large()
                    .icon(gpui_kit::assets::IconName::RotateCw)
                    .tooltip(tr!("tray.rotate_cw"))
                    .disabled(none)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.rotate(1, window, cx);
                    })),
            )
            .child(div().flex_1())
            .when(self.viewer.is_none(), |this| {
                this.child(
                    Icon::new(IconName::GalleryVerticalEnd)
                        .xsmall()
                        .text_color(color(MUTED)),
                )
                .child(div().w(px(150.)).child(Slider::new(&self.slider)))
                .child(Icon::new(IconName::GalleryVerticalEnd).text_color(color(MUTED)))
                .child(div().w_2())
            })
    }
}
