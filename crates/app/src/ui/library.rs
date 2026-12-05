//! The top bars, the left-hand list and the thumbnail view.

use std::ops::Range;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{
    Icon, IconName, Selectable as _, Sizable as _, h_flex, v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, ImageSource, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, ScrollStrategy, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, TestSupportExt as _, Window, div, img, px, uniform_list,
};

use super::*;
use crate::images::Thumb;
use crate::model::{Kind, format_date};

const SIDEBAR_ROW: f32 = 24.;

impl MosaicApp {
    pub(super) fn render_menu_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        // Runs a method of the view from a menu item.
        let item =
            move |label: &'static str,
                  run: fn(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>)| {
                let view = view.clone();
                PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    view.update(cx, |view, cx| run(view, window, cx));
                })
            };
        let has_targets = !self.targets().is_empty();
        let in_viewer = self.viewer.is_some();
        let menu =
            |id: &'static str, label: &'static str| Button::new(id).ghost().small().label(label);

        h_flex()
            .h(px(MENU_HEIGHT))
            .px_1()
            .flex_shrink_0()
            .child(menu("menu-file", "File").dropdown_menu({
                let item = item.clone();
                move |menu: PopupMenu, _, _| {
                    menu.item(item("Add Folder to Mosaic…", |_, window, cx| {
                        MosaicApp::add_folder(window, cx);
                    }))
                    .separator()
                    .item(item("Exit", |_, _, cx| cx.quit()))
                }
            }))
            .child(menu("menu-view", "View").dropdown_menu({
                let item = item.clone();
                move |menu: PopupMenu, _, _| {
                    menu.item(item("Small Thumbnails", |view, window, cx| {
                        view.set_thumb_size(THUMB_MIN + 24., window, cx);
                    }))
                    .item(item("Normal Thumbnails", |view, window, cx| {
                        view.set_thumb_size(THUMB_DEFAULT, window, cx);
                    }))
                    .item(item("Large Thumbnails", |view, window, cx| {
                        view.set_thumb_size(THUMB_MAX, window, cx);
                    }))
                    .separator()
                    .item(
                        item("Library View", |view, window, cx| {
                            view.close_viewer(window, cx);
                        })
                        .disabled(!in_viewer),
                    )
                }
            }))
            .child(menu("menu-folder", "Folder").dropdown_menu({
                let item = item.clone();
                move |menu: PopupMenu, _, _| {
                    menu.item(item("Refresh", |view, _, cx| view.reload(cx)))
                }
            }))
            .child(menu("menu-picture", "Picture").dropdown_menu({
                move |menu: PopupMenu, _, _| {
                    menu.item(
                        item("Add/Remove Star", |view, _, cx| view.toggle_star(cx))
                            .disabled(!has_targets),
                    )
                    .separator()
                    .item(
                        item("Rotate Clockwise", |view, window, cx| {
                            view.rotate(1, window, cx);
                        })
                        .disabled(!has_targets),
                    )
                    .item(
                        item("Rotate Counter-clockwise", |view, window, cx| {
                            view.rotate(3, window, cx);
                        })
                        .disabled(!has_targets),
                    )
                }
            }))
    }

    fn set_thumb_size(&mut self, size: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.thumb_size = size;
        self.slider
            .update(cx, |slider, cx| slider.set_value(size, window, cx));
        cx.notify();
    }

    pub(super) fn render_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.library.filter().clone();
        h_flex()
            .h(px(TOOLBAR_HEIGHT))
            .px_2()
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(color(BORDER))
            .child(
                Button::new("add-folder")
                    .small()
                    .icon(IconName::FolderOpen)
                    .label("Add Folder…")
                    .on_click(cx.listener(|_, _: &ClickEvent, window, cx| {
                        MosaicApp::add_folder(window, cx);
                    })),
            )
            .child(div().w(px(1.)).h(px(22.)).mx_1().bg(color(BORDER)))
            .child(div().text_color(color(MUTED)).child("Filters"))
            .child(
                Button::new("filter-starred")
                    .small()
                    .when(filter.starred, ButtonVariants::primary)
                    .icon(Icon::new(IconName::StarFill).text_color(color(STAR)))
                    .tooltip("Show starred photos only")
                    .selected(filter.starred)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                        view.change_filter(cx, |filter| filter.starred = !filter.starred);
                    })),
            )
            .child(
                Button::new("filter-faces")
                    .small()
                    .when(filter.faces, ButtonVariants::primary)
                    .icon(IconName::User)
                    .tooltip("Show only photos with faces")
                    .selected(filter.faces)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                        view.change_filter(cx, |filter| filter.faces = !filter.faces);
                    })),
            )
            .child(div().flex_1())
            .child(
                div().w(px(240.)).child(
                    Input::new(&self.search)
                        .small()
                        .cleanable(true)
                        .prefix(Icon::new(IconName::Search).small().text_color(color(MUTED))),
                ),
            )
    }

    pub(super) fn render_library(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - SCROLLBAR_WIDTH;
        self.ensure_layout(width.max(self.cell()));

        // The list on the left follows the thumbnail view, unless an entry
        // was just picked and the view has not been scrolled since.
        let y = -f32::from(self.scroll.base_handle().offset().y);
        if let Some((key, at)) = &self.picked
            && ((y - at).abs() > 1. || self.library.position(key).is_none())
        {
            self.picked = None;
        }
        let current = match &self.picked {
            Some((key, _)) => Some(key.clone()),
            None => self
                .top_row()
                .and_then(|row| self.library.collections.get(self.rows[row].collection()))
                .map(|c| c.key.clone()),
        };
        self.sidebar_rows = self.library.sidebar_rows(self.collapsed);
        if current != self.current {
            self.current = current;
            let position = self
                .current
                .as_ref()
                .and_then(|key| self.library.position(key));
            if let Some(row) = self
                .sidebar_rows
                .iter()
                .position(|row| Some(*row) == position.map(SidebarRow::Item))
            {
                self.sidebar_scroll
                    .scroll_to_item(row, ScrollStrategy::Center);
            }
        }

        h_flex()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(
                div()
                    .w(px(SIDEBAR_WIDTH))
                    .flex_shrink_0()
                    .bg(color(PANEL))
                    .border_r_1()
                    .border_color(color(BORDER))
                    .child(
                        uniform_list(
                            "sidebar",
                            self.sidebar_rows.len(),
                            cx.processor(|view, range: Range<usize>, _, cx| {
                                range.map(|row| view.render_sidebar_row(row, cx)).collect()
                            }),
                        )
                        .track_scroll(&self.sidebar_scroll)
                        .size_full(),
                    ),
            )
            .child(self.render_lightbox(cx))
    }

    fn render_sidebar_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = div()
            .id(("sidebar-row", index))
            .h(px(SIDEBAR_ROW))
            .w_full()
            .flex()
            .items_center();
        match self.sidebar_rows[index] {
            SidebarRow::Group(kind, count) => {
                let group = Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0);
                let chevron = if self.collapsed[group] {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                };
                row.px_1()
                    .gap_1()
                    .bg(color(CHROME))
                    .border_b_1()
                    .border_color(color(CHROME_DARK))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .child(Icon::new(chevron).small())
                    .child(format!("{} ({count})", kind.label()))
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.collapsed[group] = !view.collapsed[group];
                        cx.notify();
                    }))
                    .into_any_element()
            }
            SidebarRow::Year(year) => row
                .pl_3()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(color(MUTED))
                .child(year.to_string())
                .into_any_element(),
            SidebarRow::Item(collection) => {
                let c = &self.library.collections[collection];
                let selected = self.current.as_ref() == Some(&c.key);
                let icon = match c.kind {
                    Kind::Album if c.key == Key::Starred => IconName::Star,
                    Kind::Album => IconName::GalleryVerticalEnd,
                    Kind::Person => IconName::User,
                    Kind::Folder => IconName::Folder,
                };
                let muted = if selected { PANEL } else { MUTED };
                row.pl_5()
                    .pr_2()
                    .gap_1p5()
                    .cursor_pointer()
                    .when(selected, |row| {
                        row.bg(color(ACCENT)).text_color(color(PANEL))
                    })
                    .when(!selected, |row| row.hover(|row| row.bg(color(LIGHTBOX))))
                    .child(Icon::new(icon).small().text_color(color(muted)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(c.title.clone())),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(color(muted))
                            .child(format!("({})", c.photos.len())),
                    )
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.show_collection(collection, window, cx);
                    }))
                    .test_support()
                    .into_any_element()
            }
        }
    }

    fn render_lightbox(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let lightbox = div().flex_1().min_w_0().relative().bg(color(LIGHTBOX));
        if self.rows.is_empty() {
            let message = if self.loading {
                "Looking for photos…"
            } else if self.roots.is_empty() {
                "Add a folder of photos to get started."
            } else if *self.library.filter() != Filter::default() {
                "No photos match the filters or the search."
            } else {
                "No photos were found in the folders you added."
            };
            return lightbox
                .child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .text_color(color(MUTED))
                        .text_size(px(15.))
                        .child(message)
                        .when(self.roots.is_empty() && !self.loading, |this| {
                            this.child(
                                Button::new("add-first-folder")
                                    .primary()
                                    .icon(IconName::FolderOpen)
                                    .label("Add Folder…")
                                    .on_click(cx.listener(|_, _: &ClickEvent, window, cx| {
                                        MosaicApp::add_folder(window, cx);
                                    })),
                            )
                        }),
                )
                .into_any_element();
        }

        lightbox
            .child(
                v_virtual_list(
                    cx.entity(),
                    "lightbox",
                    self.row_sizes.clone(),
                    |view, range: Range<usize>, window, cx| {
                        range
                            .map(|row| view.render_row(row, window, cx))
                            .collect::<Vec<_>>()
                    },
                )
                .track_scroll(&self.scroll),
            )
            .child(Scrollbar::vertical(&self.scroll))
            .into_any_element()
    }

    fn render_row(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.rows[index] {
            Row::Header(collection) => self.render_header(collection),
            Row::Thumbs {
                collection,
                start,
                end,
            } => self.render_thumbs(index, collection, start..end, window, cx),
        }
    }

    /// The title, date and picture count above a collection's thumbnails.
    fn render_header(&self, collection: usize) -> AnyElement {
        let c = &self.library.collections[collection];
        let icon = match c.kind {
            Kind::Album if c.key == Key::Starred => IconName::StarFill,
            Kind::Album => IconName::GalleryVerticalEnd,
            Kind::Person => IconName::User,
            Kind::Folder => IconName::Folder,
        };
        let count = match c.photos.len() {
            1 => "1 picture".to_owned(),
            n => format!("{n} pictures"),
        };
        let details = match c.date {
            Some(date) => format!("{}   ·   {count}", format_date(date)),
            None => count,
        };
        h_flex()
            .h(px(HEADER_HEIGHT))
            .w_full()
            .px(px(LIGHTBOX_PADDING))
            .pt_3()
            .gap_3()
            .child(
                div()
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .bg(color(CHROME))
                    .border_1()
                    .border_color(color(BORDER))
                    .child(Icon::new(icon).text_color(color(ACCENT))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(SharedString::from(c.title.clone())),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .text_size(px(12.))
                            .text_color(color(MUTED))
                            .child(details)
                            .when(!c.description.is_empty(), |this| {
                                this.child(
                                    div()
                                        .truncate()
                                        .child(SharedString::from(c.description.clone())),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    /// One row of a collection's thumbnails.
    fn render_thumbs(
        &mut self,
        index: usize,
        collection: usize,
        photos: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let start = photos.start;
        let cell = self.cell();
        let ids: Vec<PhotoId> = self.library.collections[collection].photos[photos].to_vec();
        h_flex()
            .h(px(cell))
            .w_full()
            .px(px(LIGHTBOX_PADDING))
            .children(ids.into_iter().enumerate().map(|(column, id)| {
                let selected = self.selected.contains(&id);
                let starred = self.library.info(id).starred;
                let picture = self.thumb_element(id, self.thumb_size, self.thumb_size, window, cx);
                let photo = start + column;
                div()
                    .id(("thumb", index * 1000 + column))
                    .size(px(cell))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        view.click_photo(collection, photo, event, window, cx);
                    }))
                    .test_support()
                    .child(
                        // The frame hugs the picture, so the selection
                        // outline follows its shape.
                        div()
                            .relative()
                            .p(px(3.))
                            .rounded(px(3.))
                            .when(selected, |frame| frame.bg(color(ACCENT)))
                            .child(picture)
                            .when(starred, |frame| {
                                frame.child(
                                    div().absolute().bottom(px(5.)).right(px(5.)).child(
                                        Icon::new(IconName::StarFill)
                                            .small()
                                            .text_color(color(STAR)),
                                    ),
                                )
                            }),
                    )
            }))
            .into_any_element()
    }

    /// The photo's thumbnail scaled to fit a box, or a grey stand-in of a
    /// typical shape while it loads.
    pub(super) fn thumb_element(
        &mut self,
        id: PhotoId,
        max_width: f32,
        max_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let photo = self.library.photo(id).clone();
        let edits = self.library.info(id).edits.clone();
        let stand_in = || {
            let (w, h) = fit(4., 3., max_width, max_height);
            div().w(px(w)).h(px(h)).bg(color(CHROME))
        };
        match self.thumbs.get(&photo, &edits, window, cx) {
            Thumb::Ready(image) => {
                let pixels = image.size(0);
                let (w, h) = fit(
                    pixels.width.0 as f32,
                    pixels.height.0 as f32,
                    max_width,
                    max_height,
                );
                img(ImageSource::Render(image))
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Fill)
                    .into_any_element()
            }
            Thumb::Loading => stand_in().into_any_element(),
            Thumb::Failed => stand_in()
                .flex()
                .items_center()
                .justify_center()
                .text_color(color(MUTED))
                .child(Icon::new(IconName::CircleX))
                .into_any_element(),
        }
    }
}

/// The largest size with the shape of `width` x `height` that fits the box.
pub(super) fn fit(width: f32, height: f32, max_width: f32, max_height: f32) -> (f32, f32) {
    let (width, height) = (width.max(1.), height.max(1.));
    let scale = (max_width / width).min(max_height / height);
    (
        (width * scale).round().max(1.),
        (height * scale).round().max(1.),
    )
}
