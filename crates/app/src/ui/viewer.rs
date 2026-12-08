use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, ImageSource, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _,
    TestSupportExt as _, Window, canvas, div, img, px,
};

use super::library::fit;
use super::*;
use crate::model::{format_date, format_size};

const STRIP_THUMB: f32 = 48.;
const STRIP_CELL: f32 = 60.;
const STRIP_HEIGHT: f32 = STRIP_CELL + 8.;
const CAPTION_HEIGHT: f32 = 34.;
const PICTURE_MARGIN: f32 = 12.;

/// The part of the window the picture is shown in.
pub(super) struct Room {
    pub width: f32,
    pub height: f32,
    /// Kept free around a picture that is shown whole.
    margin: f32,
}

impl Room {
    /// The size at which a picture is shown whole: as large as there is
    /// room for, but not larger than it is.
    pub(super) fn fit(&self, (width, height): (u32, u32)) -> (f32, f32) {
        let (width, height) = (width as f32, height as f32);
        let (room_width, room_height) = self.inside();
        fit(
            width,
            height,
            room_width.min(width),
            room_height.min(height),
        )
    }

    fn inside(&self) -> (f32, f32) {
        (
            self.width - 2. * self.margin,
            self.height - 2. * self.margin,
        )
    }
}

impl MosaicApp {
    pub(super) fn picture_room(&self, window: &Window) -> Room {
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        if self.show.is_some() {
            return Room {
                width,
                height,
                margin: 0.,
            };
        }
        let tags = self.side_panel_width();
        let bars = MENU_HEIGHT
            + TOOLBAR_HEIGHT
            + STRIP_HEIGHT
            + CAPTION_HEIGHT
            + STATUS_HEIGHT
            + TRAY_HEIGHT
            + if self.viewing_video() {
                video::BAR_HEIGHT
            } else {
                0.
            };
        let least = 50. + 2. * PICTURE_MARGIN;
        Room {
            width: (width - SIDEBAR_WIDTH - tags).max(least),
            height: (height - bars).max(least),
            margin: PICTURE_MARGIN,
        }
    }

    pub(super) fn render_viewer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(viewer) = &self.viewer else {
            return div().into_any_element();
        };
        let id = viewer.id;
        self.sync_faces(window, cx);
        let room_width = self.picture_room(window).inside().0;
        let room = self.render_room(window, cx);
        let panel = if self.viewing_video() {
            self.render_video_panel(id, cx).into_any_element()
        } else {
            self.render_edit_panel(id, cx).into_any_element()
        };
        let video_bar = self.render_video_bar(window, cx);

        h_flex()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(panel)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .bg(color(VIEWER))
                    // On the whole area, so a drag may leave the picture.
                    .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, window, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            view.drag_move(event.position, window, cx);
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|view, _: &MouseUpEvent, window, cx| {
                            view.drag_up(window, cx);
                        }),
                    )
                    .child(self.render_filmstrip(window, cx))
                    .child(room)
                    .children(video_bar)
                    // Picasa's caption line: click and type, Enter to keep.
                    .child(
                        div()
                            .h(px(CAPTION_HEIGHT))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .w(px(room_width.min(520.)))
                                    .child(Input::new(&self.photo_caption).small()),
                            ),
                    ),
            )
            .when(self.settings.tags_panel, |this| {
                this.child(self.render_tags_panel(cx))
            })
            .when(self.settings.people_panel, |this| {
                this.child(self.render_people_panel(cx))
            })
            .into_any_element()
    }

    /// The picture at the size that fits, or the one it is zoomed to, with
    /// what the tool in use draws over it.
    pub(super) fn render_picture(
        &mut self,
        room: &Room,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(viewer) = &self.viewer else {
            return div().into_any_element();
        };
        let (id, failed, pixels) = (viewer.id, viewer.failed, viewer.pixels);
        if viewer.video.as_ref().is_some_and(|video| video.unavailable) {
            return Self::render_no_picture(cx);
        }
        let image = viewer.image.clone();
        let shown = viewer.shown_size(room, window.scale_factor());
        let (room_width, room_height) = room.inside();
        match (image, pixels.and(shown)) {
            (Some(image), Some((w, h))) => {
                let bounds = viewer.bounds.clone();
                div()
                    .id("picture")
                    .relative()
                    .left(px(viewer.pan.0))
                    .top(px(viewer.pan.1))
                    .flex_none()
                    .w(px(w))
                    .h(px(h))
                    .child(
                        img(ImageSource::Render(image))
                            .w(px(w))
                            .h(px(h))
                            .object_fit(ObjectFit::Fill),
                    )
                    // Remembers where the picture is, to place clicks on it.
                    .child(
                        canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                    )
                    .children(self.picture_overlays(w, h))
                    .children(self.face_overlays(w, h))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|view, event: &MouseDownEvent, window, cx| {
                            view.picture_down(event.position, window, cx);
                        }),
                    )
                    .test_support()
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
        }
    }

    pub(super) fn render_details(&mut self, id: PhotoId) -> impl IntoElement {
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
        let video = self.viewer.as_ref().and_then(|v| v.video.as_ref());
        // Of a video the file says its size where nothing else does.
        let pixels = pixels.or_else(|| video.and_then(|video| video.facts.size));
        if let Some((w, h)) = pixels {
            facts.insert(0, t!("viewer.pixels", width = w, height = h).into_owned());
        }
        if let Some(seconds) = video.map(video::Still::seconds).filter(|s| *s > 0.) {
            let length = video::clock(seconds);
            facts.insert(0, t!("viewer.duration", length = length).into_owned());
        }
        if info.video {
            return v_flex()
                .gap_1()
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
                );
        }
        let people = info.people.clone();
        let tags = info.tags.clone();
        let saved = photo.original.is_some();

        v_flex()
            .gap_1()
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
            .when(!tags.is_empty(), |this| {
                this.child(heading(tr!("viewer.tags")))
                    .child(SharedString::from(tags.join(", ")))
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

        // Of the strip's own part of the window: what did not fit would
        // lie, unseen, under the panel beside it, and take the clicks
        // meant for the panel.
        let width = f32::from(window.viewport_size().width)
            - SIDEBAR_WIDTH
            - self.side_panel_width()
            - 110.;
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
                    .min_w_0()
                    .overflow_hidden()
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
                            .test_support()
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
