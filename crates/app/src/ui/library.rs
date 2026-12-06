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

fn menu_button(id: &'static str, label: SharedString) -> Button {
    Button::new(id).ghost().small().label(label)
}

/// A menu entry that runs `run` on the window's view.
fn menu_item(
    view: &Entity<MosaicApp>,
    label: SharedString,
    run: fn(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>),
) -> PopupMenuItem {
    let view = view.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        view.update(cx, |view, cx| run(view, window, cx));
    })
}

impl MosaicApp {
    pub(super) fn render_menu_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let has_targets = !self.targets().is_empty();
        let in_viewer = self.viewer.is_some();
        h_flex()
            .h(px(MENU_HEIGHT))
            .px_1()
            .flex_shrink_0()
            .child(self.file_menu(&view))
            .child(self.edit_menu(&view))
            .child(menu_button("menu-view", tr!("menu.view")).dropdown_menu({
                let view = view.clone();
                move |menu: PopupMenu, _, _| {
                    menu.item(menu_item(
                        &view,
                        tr!("menu.small_thumbnails"),
                        |view, window, cx| view.set_thumb_size(THUMB_MIN + 24., window, cx),
                    ))
                    .item(menu_item(
                        &view,
                        tr!("menu.normal_thumbnails"),
                        |view, window, cx| view.set_thumb_size(THUMB_DEFAULT, window, cx),
                    ))
                    .item(menu_item(
                        &view,
                        tr!("menu.large_thumbnails"),
                        |view, window, cx| view.set_thumb_size(THUMB_MAX, window, cx),
                    ))
                    .separator()
                    .item(
                        menu_item(&view, tr!("menu.library_view"), MosaicApp::close_viewer)
                            .disabled(!in_viewer),
                    )
                }
            }))
            .child(
                menu_button("menu-folder", tr!("menu.folder")).dropdown_menu({
                    let view = view.clone();
                    move |menu: PopupMenu, _, _| {
                        menu.item(menu_item(&view, tr!("menu.refresh"), |view, _, cx| {
                            view.reload(cx);
                        }))
                    }
                }),
            )
            .child(Self::picture_menu(&view, has_targets))
    }

    fn file_menu(&self, view: &Entity<Self>) -> impl IntoElement + use<> {
        let targets = self.targets();
        let unsaved = self.has_unsaved(&targets) && !self.busy;
        let revertable = self.has_edits_or_original(&targets) && !self.busy;
        let saved = self.has_original(&targets) && !self.busy;
        let view = view.clone();
        menu_button("menu-file", tr!("menu.file")).dropdown_menu(move |menu: PopupMenu, _, _| {
            menu.item(menu_item(&view, tr!("menu.add_folder"), |_, window, cx| {
                MosaicApp::add_folder(window, cx);
            }))
            .separator()
            .item(menu_item(&view, tr!("menu.save"), MosaicApp::save_targets).disabled(!unsaved))
            .item(
                menu_item(&view, tr!("menu.revert"), |view, window, cx| {
                    view.revert_targets(false, window, cx);
                })
                .disabled(!revertable),
            )
            .item(
                menu_item(&view, tr!("menu.undo_save"), |view, window, cx| {
                    view.revert_targets(true, window, cx);
                })
                .disabled(!saved),
            )
            .separator()
            .item(menu_item(&view, tr!("menu.exit"), |_, _, cx| cx.quit()))
        })
    }

    fn edit_menu(&self, view: &Entity<Self>) -> impl IntoElement + use<> {
        let has_targets = !self.targets().is_empty();
        let can_paste = has_targets && !self.copied.is_empty();
        let (undo, redo) = (self.undo_name(), self.redo_name());
        let view = view.clone();
        menu_button("menu-edit", tr!("menu.edit")).dropdown_menu(move |menu: PopupMenu, _, _| {
            let named = |key: &str, plain: &str, name: &Option<String>| match name {
                Some(name) => SharedString::from(t!(key, edit = name)),
                None => SharedString::from(t!(plain)),
            };
            menu.item(
                menu_item(
                    &view,
                    named("panel.undo_edit", "panel.undo", &undo),
                    MosaicApp::undo,
                )
                .disabled(undo.is_none()),
            )
            .item(
                menu_item(
                    &view,
                    named("panel.redo_edit", "panel.redo", &redo),
                    MosaicApp::redo,
                )
                .disabled(redo.is_none()),
            )
            .separator()
            .item(
                menu_item(&view, tr!("menu.copy_effects"), |view, _, cx| {
                    view.copy_effects(cx);
                })
                .disabled(!has_targets),
            )
            .item(
                menu_item(&view, tr!("menu.paste_effects"), MosaicApp::paste_effects)
                    .disabled(!can_paste),
            )
        })
    }

    fn picture_menu(view: &Entity<Self>, has_targets: bool) -> impl IntoElement + use<> {
        let view = view.clone();
        menu_button("menu-picture", tr!("menu.picture")).dropdown_menu(
            move |menu: PopupMenu, window, cx| {
                let batch = view.clone();
                menu.submenu(tr!("menu.batch_edit"), window, cx, move |mut menu, _, _| {
                    // The edits that need no settings, as in Picasa.
                    for name in ["enhance", "unsharp2", "bw", "sepia", "warm", "grain2"] {
                        let view = batch.clone();
                        let label = SharedString::from(super::edit::edit_name(name));
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .on_click(move |_, window, cx| {
                                    view.update(cx, |view, cx| {
                                        view.batch_edit(name, window, cx);
                                    });
                                })
                                .disabled(!has_targets),
                        );
                    }
                    menu
                })
                .separator()
                .item(
                    menu_item(&view, tr!("menu.toggle_star"), |view, _, cx| {
                        view.toggle_star(cx);
                    })
                    .disabled(!has_targets),
                )
                .separator()
                .item(
                    menu_item(&view, tr!("menu.rotate_cw"), |view, window, cx| {
                        view.rotate(1, window, cx);
                    })
                    .disabled(!has_targets),
                )
                .item(
                    menu_item(&view, tr!("menu.rotate_ccw"), |view, window, cx| {
                        view.rotate(3, window, cx);
                    })
                    .disabled(!has_targets),
                )
            },
        )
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
                    .label(tr!("toolbar.add_folder"))
                    .on_click(cx.listener(|_, _: &ClickEvent, window, cx| {
                        MosaicApp::add_folder(window, cx);
                    })),
            )
            .child(div().w(px(1.)).h(px(22.)).mx_1().bg(color(BORDER)))
            .child(div().text_color(color(MUTED)).child(tr!("toolbar.filters")))
            .child(
                Button::new("filter-starred")
                    .small()
                    .when(filter.starred, ButtonVariants::primary)
                    .icon(Icon::new(IconName::StarFill).text_color(color(STAR)))
                    .tooltip(tr!("toolbar.starred_only"))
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
                    .tooltip(tr!("toolbar.faces_only"))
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
                tr!("library.loading")
            } else if self.roots.is_empty() {
                tr!("library.no_folders")
            } else if *self.library.filter() != Filter::default() {
                tr!("library.no_match")
            } else {
                tr!("library.empty")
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
                                    .label(tr!("toolbar.add_folder"))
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

    fn render_header(&self, collection: usize) -> AnyElement {
        let c = &self.library.collections[collection];
        let icon = match c.kind {
            Kind::Album if c.key == Key::Starred => IconName::StarFill,
            Kind::Album => IconName::GalleryVerticalEnd,
            Kind::Person => IconName::User,
            Kind::Folder => IconName::Folder,
        };
        let count = i18n::plural("count.pictures", c.photos.len() as u64);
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

pub(super) fn fit(width: f32, height: f32, max_width: f32, max_height: f32) -> (f32, f32) {
    let (width, height) = (width.max(1.), height.max(1.));
    let scale = (max_width / width).min(max_height / height);
    (
        (width * scale).round().max(1.),
        (height * scale).round().max(1.),
    )
}
