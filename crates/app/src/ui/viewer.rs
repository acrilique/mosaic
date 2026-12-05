use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, ImageSource, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, px,
};

use super::library::fit;
use super::*;
use crate::model::{format_date, format_size};

const STRIP_THUMB: f32 = 48.;
const STRIP_CELL: f32 = 60.;
const STRIP_HEIGHT: f32 = STRIP_CELL + 8.;
const CAPTION_HEIGHT: f32 = 34.;
const PICTURE_MARGIN: f32 = 12.;

impl MosaicApp {
    pub(super) fn render_viewer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(viewer) = &self.viewer else {
            return div().into_any_element();
        };
        let id = viewer.id;
        let image = viewer.image.clone();
        let failed = viewer.failed;
        let pixels = viewer.pixels;
        // A JPEG's caption is inside the file; other formats keep it in the ini.
        let caption = self
            .library
            .info(id)
            .caption
            .clone()
            .or_else(|| viewer.meta.caption.clone());

        let viewport = window.viewport_size();
        let room_width = (f32::from(viewport.width) - SIDEBAR_WIDTH - 2. * PICTURE_MARGIN).max(50.);
        let bars = MENU_HEIGHT
            + TOOLBAR_HEIGHT
            + STRIP_HEIGHT
            + CAPTION_HEIGHT
            + STATUS_HEIGHT
            + TRAY_HEIGHT;
        let room_height = (f32::from(viewport.height) - bars - 2. * PICTURE_MARGIN).max(50.);

        let picture = match (image, pixels) {
            (Some(image), Some((w, h))) => {
                let (w, h) = (w as f32, h as f32);
                let (w, h) = fit(w, h, room_width.min(w), room_height.min(h));
                img(ImageSource::Render(image))
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Fill)
                    .into_any_element()
            }
            _ if failed => v_flex()
                .items_center()
                .gap_2()
                .child(Icon::new(IconName::CircleX))
                .child(tr!("viewer.failed"))
                .into_any_element(),
            // The thumbnail, enlarged, until the real thing is decoded.
            _ => self.thumb_element(id, room_width, room_height, window, cx),
        };

        h_flex()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(self.render_details(id, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .bg(color(VIEWER))
                    .child(self.render_filmstrip(window, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .child(picture),
                    )
                    .child(
                        div()
                            .h(px(CAPTION_HEIGHT))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .text_size(px(14.))
                            .when_some(caption, |this, caption| {
                                this.child(SharedString::from(caption))
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_details(&mut self, id: PhotoId, cx: &mut Context<Self>) -> impl IntoElement {
        let photo = self.library.photo(id);
        let info = self.library.info(id);
        let pixels = self.viewer.as_ref().and_then(|v| v.pixels);
        let heading = |text: SharedString| {
            div()
                .mt_3()
                .font_weight(FontWeight::BOLD)
                .text_color(color(MUTED))
                .child(text)
        };

        let meta = self.viewer.as_ref().map_or_default(|v| v.meta.clone());
        let mut facts = vec![format_size(photo.size)];
        if let Some(taken) = meta.taken {
            facts.push(
                t!(
                    "viewer.taken",
                    date = format_date(taken.date()),
                    time = taken.format("%H:%M")
                )
                .into_owned(),
            );
        }
        if let Some((w, h)) = pixels {
            facts.insert(0, t!("viewer.pixels", width = w, height = h).into_owned());
        }
        let people = info.people.clone();
        let saved = photo.original.is_some();

        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .p_2()
            .gap_1()
            .bg(color(PANEL))
            .border_r_1()
            .border_color(color(BORDER))
            .child(
                Button::new("back")
                    .icon(IconName::ArrowLeft)
                    .label(tr!("viewer.back"))
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.close_viewer(window, cx);
                    })),
            )
            .child(
                div()
                    .mt_3()
                    .font_weight(FontWeight::BOLD)
                    .truncate()
                    .child(SharedString::from(photo.file_name.clone())),
            )
            .children(
                facts
                    .into_iter()
                    .map(|fact| div().text_color(color(MUTED)).child(fact)),
            )
            .when(saved, |this| {
                this.child(
                    div()
                        .text_color(color(MUTED))
                        .child(tr!("viewer.saved_in_picasa")),
                )
            })
            .child(heading(tr!("viewer.edits")))
            .when(info.edit_names.is_empty(), |this| {
                this.child(div().text_color(color(MUTED)).child(tr!("viewer.no_edits")))
            })
            .children(info.edit_names.iter().map(|(name, shown)| {
                // Translations can be too long for one line of the panel.
                h_flex()
                    .flex_wrap()
                    .gap_x_1()
                    .child(SharedString::from(name.clone()))
                    .when(!shown, |this| {
                        this.child(
                            div()
                                .text_color(color(MUTED))
                                .child(tr!("viewer.not_shown")),
                        )
                    })
            }))
            .when(!meta.tags.is_empty(), |this| {
                this.child(heading(tr!("viewer.tags")))
                    .child(SharedString::from(meta.tags.join(", ")))
            })
            .when(!people.is_empty(), |this| {
                this.child(heading(tr!("viewer.people"))).children(
                    people
                        .into_iter()
                        .map(|name| div().child(SharedString::from(name))),
                )
            })
    }

    fn render_filmstrip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let strip = h_flex()
            .h(px(STRIP_HEIGHT))
            .flex_shrink_0()
            .px_2()
            .gap_1()
            .items_center()
            .bg(color(CHROME_DARK))
            .border_b_1()
            .border_color(color(BORDER));
        let Some((collection, index)) = self.viewer_position() else {
            return strip.into_any_element();
        };
        let ids = self.library.collections[collection].photos.clone();

        let width = f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - 110.;
        let shown = ((width / STRIP_CELL).floor() as usize).clamp(1, ids.len());
        let first = index.saturating_sub(shown / 2).min(ids.len() - shown);

        strip
            .child(
                Button::new("previous")
                    .ghost()
                    .icon(IconName::ChevronLeft)
                    .tooltip(tr!("viewer.previous"))
                    .disabled(index == 0)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.step_viewer(false, window, cx);
                    })),
            )
            .child(
                h_flex()
                    .flex_1()
                    .justify_center()
                    .children((first..first + shown).map(|at| {
                        let id = ids[at];
                        let picture = self.thumb_element(id, STRIP_THUMB, STRIP_THUMB, window, cx);
                        div()
                            .id(("strip", at))
                            .size(px(STRIP_CELL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                                view.show_in_viewer(id, window, cx);
                            }))
                            .child(
                                div()
                                    .p(px(2.))
                                    .rounded(px(2.))
                                    .when(at == index, |frame| frame.bg(color(ACCENT)))
                                    .child(picture),
                            )
                    })),
            )
            .child(
                Button::new("next")
                    .ghost()
                    .icon(IconName::ChevronRight)
                    .tooltip(tr!("viewer.next"))
                    .disabled(index + 1 >= ids.len())
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.step_viewer(true, window, cx);
                    })),
            )
            .into_any_element()
    }
}
