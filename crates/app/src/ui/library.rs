use std::ops::Range;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{
    Icon, IconName, Selectable as _, Sizable as _, h_flex, v_flex, v_virtual_list,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, FontWeight, ImageSource,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement as _, ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, TestSupportExt as _, Window, div, img, px, uniform_list,
};

use super::organise::{DragPreview, DraggedPhotos};
use super::*;
use crate::images::Thumb;
use crate::model::{FolderSort, FolderView, Kind, PhotoSort, format_date};

const SIDEBAR_TOOLS: f32 = 30.;

/// What a menu entry does.
type Run = Box<dyn Fn(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>)>;

const SIDEBAR_ROW: f32 = 24.;

pub(super) fn menu_button(id: &'static str, label: SharedString) -> Button {
    Button::new(id).ghost().small().label(label)
}

/// A menu entry that runs `run` on the window's view.
pub(super) fn menu_item(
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
        h_flex()
            .h(px(MENU_HEIGHT))
            .px_1()
            .flex_shrink_0()
            .child(self.file_menu(&view))
            .child(self.edit_menu(&view))
            .child(self.view_menu(&view))
            .child(self.folder_menu(&view))
            .child(self.picture_menu(&view, has_targets))
            .child(self.create_menu(&view))
            .child(menu_button("menu-tools", tr!("menu.tools")).dropdown_menu({
                let view = view.clone();
                let detecting = self.settings.face_detection;
                let (paused, left) = (self.face_scan.paused, self.face_scan.left());
                let updates = self
                    .updates
                    .is_some()
                    .then_some(self.settings.check_updates);
                move |menu: PopupMenu, _, _| {
                    let menu = menu
                        .item(menu_item(
                            &view,
                            tr!("menu.folder_manager"),
                            MosaicApp::folder_manager_dialog,
                        ))
                        .separator()
                        .item(
                            menu_item(
                                &view,
                                tr!("menu.face_detection"),
                                MosaicApp::toggle_face_detection,
                            )
                            .checked(detecting),
                        )
                        .item(
                            menu_item(
                                &view,
                                if paused {
                                    tr!("menu.resume_face_scan")
                                } else {
                                    tr!("menu.pause_face_scan")
                                },
                                MosaicApp::toggle_face_scan,
                            )
                            .disabled(!detecting || left == 0),
                        )
                        .item(menu_item(
                            &view,
                            tr!("menu.name_tags"),
                            MosaicApp::name_tags_dialog,
                        ));
                    let Some(at_start) = updates else {
                        return menu;
                    };
                    menu.separator()
                        .item(menu_item(
                            &view,
                            tr!("menu.check_for_updates"),
                            MosaicApp::check_for_updates,
                        ))
                        .item(
                            menu_item(
                                &view,
                                tr!("menu.check_updates_at_start"),
                                MosaicApp::toggle_update_check,
                            )
                            .checked(at_start),
                        )
                }
            }))
    }

    fn view_menu(&self, view: &Entity<Self>) -> impl IntoElement + use<> {
        let in_viewer = self.viewer.is_some();
        // A tool places things on the whole picture.
        let zoomable = self.viewer.as_ref().is_some_and(|v| v.tool.is_none());
        let shown = self.settings.view;
        let tags = self.settings.tags_panel;
        let (people, faces) = (self.settings.people_panel, self.settings.face_boxes);
        let properties = self.settings.properties_panel;
        let view = view.clone();
        menu_button("menu-view", tr!("menu.view")).dropdown_menu(
            move |menu: PopupMenu, window, cx| {
                let folders = view.clone();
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
                .submenu(tr!("menu.folder_view"), window, cx, move |menu, _, _| {
                    Self::folder_view_items(menu, &folders, shown)
                })
                .item(
                    menu_item(&view, tr!("menu.hidden_pictures"), |view, _, cx| {
                        view.change_view(cx, |v| v.show_hidden = !v.show_hidden);
                    })
                    .checked(shown.show_hidden),
                )
                .item(
                    menu_item(&view, tr!("menu.people"), MosaicApp::toggle_people_panel)
                        .checked(people),
                )
                .item(
                    menu_item(&view, tr!("menu.tags"), MosaicApp::toggle_tags_panel).checked(tags),
                )
                .item(
                    menu_item(
                        &view,
                        tr!("menu.properties"),
                        MosaicApp::toggle_properties_panel,
                    )
                    .checked(properties),
                )
                .item(
                    menu_item(&view, tr!("menu.show_faces"), |view, _, cx| {
                        view.toggle_face_boxes(cx);
                    })
                    .checked(faces),
                )
                .separator()
                .item(
                    menu_item(&view, tr!("menu.zoom_fit"), |view, window, cx| {
                        view.set_zoom(None, None, window, cx);
                    })
                    .disabled(!zoomable),
                )
                .item(
                    menu_item(&view, tr!("menu.zoom_actual"), |view, window, cx| {
                        view.set_zoom(Some(1.), None, window, cx);
                    })
                    .disabled(!zoomable),
                )
                .item(menu_item(
                    &view,
                    tr!("menu.full_screen"),
                    MosaicApp::toggle_full_screen,
                ))
                .item(menu_item(
                    &view,
                    tr!("menu.slideshow"),
                    |view, window, cx| view.enter_show(true, window, cx),
                ))
                .separator()
                .item(
                    menu_item(&view, tr!("menu.library_view"), MosaicApp::close_viewer)
                        .disabled(!in_viewer),
                )
            },
        )
    }

    /// Picasa's View > Folder View: how the folders are listed and in
    /// what order. Also behind the button above the list.
    fn folder_view_items(mut menu: PopupMenu, view: &Entity<Self>, shown: View) -> PopupMenu {
        for (choice, label) in [
            (FolderView::Flat, tr!("menu.flat_view")),
            (FolderView::Tree, tr!("menu.tree_view")),
        ] {
            let view = view.clone();
            menu = menu.item(
                PopupMenuItem::new(label)
                    .checked(shown.folders == choice)
                    .on_click(move |_, _, cx| {
                        view.update(cx, |view, cx| view.change_view(cx, |v| v.folders = choice));
                    }),
            );
        }
        menu = menu.separator();
        // The tree is always by name: it follows the disk.
        let flat = shown.folders == FolderView::Flat;
        for (choice, label) in [
            (FolderSort::Created, tr!("menu.sort_created")),
            (FolderSort::Changed, tr!("menu.sort_changed")),
            (FolderSort::Size, tr!("menu.sort_size")),
            (FolderSort::Name, tr!("menu.sort_name")),
        ] {
            let view = view.clone();
            menu = menu.item(
                PopupMenuItem::new(label)
                    .checked(flat && shown.folder_sort == choice)
                    .disabled(!flat)
                    .on_click(move |_, _, cx| {
                        view.update(cx, |view, cx| {
                            view.change_view(cx, |v| v.folder_sort = choice);
                        });
                    }),
            );
        }
        let view = view.clone();
        menu.separator().item(
            PopupMenuItem::new(tr!("menu.reverse_sort"))
                .checked(flat && shown.reverse)
                .disabled(!flat)
                .on_click(move |_, _, cx| {
                    view.update(cx, |view, cx| {
                        view.change_view(cx, |v| v.reverse = !v.reverse);
                    });
                }),
        )
    }

    /// Like Picasa's, which is about the album when an album is the
    /// collection being looked at.
    fn folder_menu(&self, view: &Entity<Self>) -> impl IntoElement + use<> {
        let current = self.selection_key().or_else(|| self.current.clone());
        let sort = self.settings.view.photo_sort;
        let busy = self.busy;
        let view = view.clone();
        menu_button("menu-folder", tr!("menu.folder")).dropdown_menu(
            move |menu: PopupMenu, window, cx| {
                let sorting = view.clone();
                let menu = menu
                    .submenu(tr!("menu.sort_by"), window, cx, move |mut menu, _, _| {
                        for (choice, label) in [
                            (PhotoSort::Name, tr!("menu.by_name")),
                            (PhotoSort::Date, tr!("menu.by_date")),
                            (PhotoSort::Size, tr!("menu.by_size")),
                        ] {
                            let view = sorting.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label).checked(sort == choice).on_click(
                                    move |_, _, cx| {
                                        view.update(cx, |view, cx| {
                                            view.change_view(cx, |v| v.photo_sort = choice);
                                        });
                                    },
                                ),
                            );
                        }
                        menu
                    })
                    .item(menu_item(&view, tr!("menu.refresh"), |view, window, cx| {
                        view.rescan(true, window, cx);
                    }))
                    .item(
                        menu_item(
                            &view,
                            tr!("menu.contact_sheet"),
                            MosaicApp::contact_sheet_dialog,
                        )
                        .disabled(current.is_none() || busy),
                    )
                    .item(
                        menu_item(&view, tr!("menu.export_html"), MosaicApp::web_dialog)
                            .disabled(current.is_none() || busy),
                    )
                    .separator();
                Self::collection_items(menu, &view, current.as_ref())
            },
        )
    }

    /// What can be done to an album, a person or a folder as a whole; also
    /// what a right click on it in the list offers.
    fn collection_items(menu: PopupMenu, view: &Entity<Self>, key: Option<&Key>) -> PopupMenu {
        if let Some(Key::Person(name)) = key {
            return Self::person_items(menu, view, name);
        }
        let album = match key {
            Some(Key::Album(token)) => Some(token.clone()),
            _ => None,
        };
        let folder = match key {
            Some(Key::Folder(path)) => Some(path.clone()),
            _ => None,
        };
        let item = |label: SharedString, run: Run| {
            let view = view.clone();
            PopupMenuItem::new(label).on_click(move |_, window, cx| {
                view.update(cx, |view, cx| run(view, window, cx));
            })
        };
        let (edited, deleted) = (album.clone(), album.clone());
        menu.item(
            item(
                tr!("menu.album_properties"),
                Box::new(move |view, window, cx| {
                    view.album_dialog(edited.as_deref(), window, cx);
                }),
            )
            .disabled(album.is_none()),
        )
        .item(
            item(
                tr!("menu.delete_album"),
                Box::new(move |view, window, cx| {
                    if let Some(token) = &deleted {
                        view.delete_album_dialog(token, window, cx);
                    }
                }),
            )
            .disabled(album.is_none()),
        )
        .separator()
        .item(
            item(
                tr!("menu.remove_folder"),
                Box::new(move |view, window, cx| {
                    if let Some(path) = &folder {
                        view.remove_folder_dialog(path, window, cx);
                    }
                }),
            )
            .disabled(!matches!(key, Some(Key::Folder(_)))),
        )
    }

    fn file_menu(&self, view: &Entity<Self>) -> impl IntoElement + use<> {
        let targets = self.targets();
        let unsaved = self.has_unsaved(&targets) && !self.busy;
        let revertable = self.has_edits_or_original(&targets) && !self.busy;
        let saved = self.has_original(&targets) && !self.busy;
        let movable = !targets.is_empty() && !self.busy;
        let gathered = !self.tray_photos().is_empty() && !self.busy;
        let deletable = !self.selection().is_empty() && !self.busy;
        let view = view.clone();
        menu_button("menu-file", tr!("menu.file")).dropdown_menu(move |menu: PopupMenu, _, _| {
            menu.item(menu_item(
                &view,
                tr!("menu.new_album"),
                MosaicApp::new_album_dialog,
            ))
            .item(menu_item(&view, tr!("menu.add_folder"), |_, window, cx| {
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
            .item(
                menu_item(&view, tr!("menu.export"), MosaicApp::export_dialog).disabled(!gathered),
            )
            .item(menu_item(&view, tr!("menu.print"), MosaicApp::print_dialog).disabled(!gathered))
            .separator()
            .item(
                menu_item(
                    &view,
                    tr!("menu.move_to_new_folder"),
                    MosaicApp::move_to_new_folder_dialog,
                )
                .disabled(!movable),
            )
            .item(menu_item(&view, tr!("menu.rename"), MosaicApp::rename_dialog).disabled(!movable))
            .item(
                menu_item(&view, tr!("menu.delete"), MosaicApp::delete_dialog).disabled(!deletable),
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
            .separator()
            .item(menu_item(&view, tr!("menu.select_all"), |view, _, cx| {
                view.select_all(cx);
            }))
        })
    }

    fn picture_menu(&self, view: &Entity<Self>, has_targets: bool) -> impl IntoElement + use<> {
        let view = view.clone();
        let albums = self.library.album_list();
        let in_album = match self.selection_key() {
            Some(Key::Album(token)) => Some(token),
            _ => None,
        };
        menu_button("menu-picture", tr!("menu.picture")).dropdown_menu(
            move |menu: PopupMenu, window, cx| {
                let batch = view.clone();
                let menu =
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
                        menu.separator().item(
                            menu_item(&batch, tr!("menu.rename"), MosaicApp::rename_dialog)
                                .disabled(!has_targets),
                        )
                    });
                Self::photo_items(
                    menu,
                    &view,
                    &albums,
                    in_album.as_deref(),
                    has_targets,
                    window,
                    cx,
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

    /// What the Picture menu and a right click on a photo share: albums,
    /// the star and hiding.
    fn photo_items(
        menu: PopupMenu,
        view: &Entity<Self>,
        albums: &[picasa_format::Album],
        in_album: Option<&str>,
        has_targets: bool,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let adding = view.clone();
        let albums = albums.to_vec();
        let leaving = in_album.map(str::to_owned);
        // Leaving an album and hiding are about what is selected here,
        // not about what the tray holds from elsewhere.
        let has_selection = !view.read(cx).selection().is_empty();
        let menu = menu
            .separator()
            .submenu(
                tr!("menu.add_to_album"),
                window,
                cx,
                move |mut menu, _, _| {
                    menu = menu
                        .item(menu_item(
                            &adding,
                            tr!("menu.new_album"),
                            MosaicApp::new_album_dialog,
                        ))
                        .separator();
                    for album in &albums {
                        let view = adding.clone();
                        let token = album.token.clone();
                        let name = album.name.clone().unwrap_or_default();
                        menu = menu.item(
                            PopupMenuItem::new(SharedString::from(name))
                                .disabled(!has_targets)
                                .on_click(move |_, _, cx| {
                                    view.update(cx, |view, cx| {
                                        let tray = view.tray_photos();
                                        view.add_to_album(&token, &tray, cx);
                                    });
                                }),
                        );
                    }
                    menu
                },
            )
            .item({
                let view = view.clone();
                PopupMenuItem::new(tr!("menu.remove_from_album"))
                    .disabled(leaving.is_none() || !has_selection)
                    .on_click(move |_, window, cx| {
                        view.update(cx, |view, cx| {
                            if let Some(token) = &leaving {
                                let targets = view.selection();
                                view.remove_from_album(token, &targets, window, cx);
                            }
                        });
                    })
            });
        menu.separator()
            .item(
                menu_item(view, tr!("menu.toggle_star"), |view, _, cx| {
                    view.toggle_star(cx);
                })
                .disabled(!has_targets),
            )
            .item(
                menu_item(view, tr!("menu.hide"), |view, window, cx| {
                    view.set_hidden(true, window, cx);
                })
                .disabled(!has_selection),
            )
            .item(
                menu_item(view, tr!("menu.unhide"), |view, window, cx| {
                    view.set_hidden(false, window, cx);
                })
                .disabled(!has_selection),
            )
    }

    /// Picasa's View and Edit: the first of the selection, here. For a
    /// video this is the way to its pictures, since a double click
    /// plays it.
    pub(super) fn view_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((key, &id)) = self.selection_key().zip(self.selected.first()) {
            self.open_viewer(key, id, window, cx);
        }
    }

    /// The menu of a right click on a photo.
    fn photo_menu(
        menu: PopupMenu,
        view: &Entity<Self>,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        let (albums, in_album) = {
            let app = view.read(cx);
            let in_album = match app.selection_key() {
                Some(Key::Album(token)) => Some(token),
                _ => None,
            };
            (app.library.album_list(), in_album)
        };
        let menu = menu.item(menu_item(view, tr!("menu.open"), Self::view_selected));
        Self::photo_items(menu, view, &albums, in_album.as_deref(), true, window, cx)
            .separator()
            .item(menu_item(
                view,
                tr!("menu.move_to_new_folder"),
                MosaicApp::move_to_new_folder_dialog,
            ))
            .item(menu_item(
                view,
                tr!("menu.rename"),
                MosaicApp::rename_dialog,
            ))
            .item(menu_item(
                view,
                tr!("menu.delete"),
                MosaicApp::delete_dialog,
            ))
            .separator()
            .item(menu_item(
                view,
                tr!("menu.properties"),
                MosaicApp::show_properties_panel,
            ))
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
            .child(
                Button::new("filter-movies")
                    .small()
                    .when(filter.movies, ButtonVariants::primary)
                    .icon(Glyph::Film)
                    .tooltip(tr!("toolbar.movies_only"))
                    .selected(filter.movies)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                        view.change_filter(cx, |filter| filter.movies = !filter.movies);
                    })),
            )
            .child(div().w(px(1.)).h(px(22.)).mx_1().bg(color(BORDER)))
            .child(
                div()
                    .id("date-filter")
                    .w(px(130.))
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tr!("toolbar.date_range"))
                            .build(window, cx)
                    })
                    .child(Slider::new(&self.date_slider)),
            )
            .when_some(filter.since, |this, since| {
                this.child(div().text_size(px(12.)).text_color(color(MUTED)).child(
                    SharedString::from(t!("toolbar.since", date = format_date(since))),
                ))
            })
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

    /// How wide the thumbnails' part of the window is.
    fn lightbox_width(&self, window: &Window) -> f32 {
        let panel = self.side_panel_width();
        f32::from(window.viewport_size().width) - SIDEBAR_WIDTH - SCROLLBAR_WIDTH - panel
    }

    pub(super) fn render_library(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let width = self.lightbox_width(window);
        self.ensure_layout(width.max(self.cell()));
        self.sync_properties(window, cx);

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
        self.sidebar_rows = self.library.sidebar_rows(self.collapsed, &self.closed_dirs);
        if current != self.current {
            self.current = current;
            let position = self
                .current
                .as_ref()
                .and_then(|key| self.library.position(key));
            if let Some(row) = self
                .sidebar_rows
                .iter()
                .position(|row| position.is_some() && row.collection() == position)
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
                v_flex()
                    .w(px(SIDEBAR_WIDTH))
                    .flex_shrink_0()
                    .bg(color(PANEL))
                    .border_r_1()
                    .border_color(color(BORDER))
                    .child(self.render_sidebar_tools(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .relative()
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
                            )
                            // One that hides is not found by who needs it.
                            .child(
                                Scrollbar::vertical(&self.sidebar_scroll)
                                    .mode(ScrollbarMode::Always),
                            ),
                    ),
            )
            .child(self.render_lightbox(cx))
            .when(self.settings.tags_panel, |this| {
                this.child(self.render_tags_panel(cx))
            })
            .when(self.settings.people_panel, |this| {
                this.child(self.render_people_panel(cx))
            })
            .when(self.settings.properties_panel, |this| {
                this.child(self.render_properties_panel(cx))
            })
    }

    /// The buttons Picasa has above the list: flat or tree, and the order.
    fn render_sidebar_tools(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.settings.view;
        let view = cx.entity();
        let pick = |id: &'static str, glyph: Glyph, choice: FolderView, tip: SharedString| {
            Button::new(id)
                .xsmall()
                .icon(glyph)
                .tooltip(tip)
                .when(shown.folders == choice, ButtonVariants::primary)
                .selected(shown.folders == choice)
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.change_view(cx, |v| v.folders = choice);
                }))
        };
        h_flex()
            .h(px(SIDEBAR_TOOLS))
            .px_1()
            .gap_1()
            .flex_shrink_0()
            .bg(color(CHROME))
            .border_b_1()
            .border_color(color(CHROME_DARK))
            .child(pick(
                "folders-flat",
                Glyph::List,
                FolderView::Flat,
                tr!("menu.flat_view"),
            ))
            .child(pick(
                "folders-tree",
                Glyph::ListTree,
                FolderView::Tree,
                tr!("menu.tree_view"),
            ))
            .child(div().flex_1())
            .child(
                Button::new("folders-sort")
                    .ghost()
                    .xsmall()
                    .icon(Glyph::ArrowUpDown)
                    .tooltip(tr!("menu.folder_view"))
                    .dropdown_menu(move |menu: PopupMenu, _, _| {
                        Self::folder_view_items(menu, &view, shown)
                    }),
            )
    }

    fn render_sidebar_row(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let row = div()
            .id(("sidebar-row", index))
            .h(px(SIDEBAR_ROW))
            .w_full()
            .flex()
            .items_center();
        let chevron = |open: bool| {
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .small()
        };
        match self.sidebar_rows[index].clone() {
            SidebarRow::Group(kind, count) => {
                let group = Kind::ALL.iter().position(|k| *k == kind).unwrap_or(0);
                row.px_1()
                    .gap_1()
                    .bg(color(CHROME))
                    .border_b_1()
                    .border_color(color(CHROME_DARK))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .child(chevron(!self.collapsed[group]))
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
            SidebarRow::Dir { path, depth, open } => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                row.pl(px(6. + 14. * depth as f32))
                    .pr(px(SCROLLBAR_WIDTH))
                    .gap_1()
                    .cursor_pointer()
                    .text_color(color(MUTED))
                    .hover(|row| row.bg(color(LIGHTBOX)))
                    .child(chevron(open))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(name)),
                    )
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.toggle_dir(&path, cx);
                    }))
                    .test_support()
                    .into_any_element()
            }
            SidebarRow::Item {
                collection,
                depth,
                open,
            } => self.render_sidebar_item(row, index, collection, depth, open, cx),
        }
    }

    fn toggle_dir(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if !self.closed_dirs.remove(path) {
            self.closed_dirs.insert(path.to_owned());
        }
        cx.notify();
    }

    fn render_sidebar_item(
        &mut self,
        row: gpui_kit::Stateful<gpui_kit::Div>,
        index: usize,
        collection: usize,
        depth: usize,
        open: Option<bool>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &self.library.collections[collection];
        // Under "Unnamed" there are faces, not photos.
        let count = if c.key == Key::Unnamed {
            let groups = self.library.face_groups.iter();
            groups.map(|group| group.faces.len()).sum()
        } else {
            c.photos.len()
        };
        let selected = self.current.as_ref() == Some(&c.key);
        let icon = match c.kind {
            Kind::Album if c.key == Key::Starred => IconName::Star,
            Kind::Album => IconName::GalleryVerticalEnd,
            Kind::Person => IconName::User,
            Kind::Folder => IconName::Folder,
        };
        let muted = if selected { PANEL } else { MUTED };
        let tree = self.settings.view.folders == FolderView::Tree && c.kind == Kind::Folder;
        // In the tree every row leaves room for the arrow, so names line up.
        let indent = if tree { 6. + 14. * depth as f32 } else { 20. };
        let folder = match &c.key {
            Key::Folder(path) => Some(path.clone()),
            _ => None,
        };
        let key = c.key.clone();
        let view = cx.entity();
        let accepts = !matches!(c.key, Key::Person(_) | Key::Unnamed);
        row.pl(px(indent))
            .pr(px(SCROLLBAR_WIDTH))
            .gap_1p5()
            .cursor_pointer()
            .when(selected, |row| {
                row.bg(color(ACCENT)).text_color(color(PANEL))
            })
            .when(!selected, |row| row.hover(|row| row.bg(color(LIGHTBOX))))
            .when(tree, |row| {
                let toggle = div().id(("tree-toggle", index)).w(px(14.));
                row.child(match (open, folder) {
                    (Some(open), Some(path)) => toggle
                        .child(
                            Icon::new(if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .small()
                            .text_color(color(muted)),
                        )
                        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            view.toggle_dir(&path, cx);
                        })),
                    _ => toggle,
                })
            })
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
                    .child(format!("({count})")),
            )
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                view.show_collection(collection, window, cx);
            }))
            // Photos dragged here join the album, or move to the folder.
            .when(accepts, |row| {
                row.drag_over::<DraggedPhotos>(|style, _, _, _| style.bg(color(STAR)))
                    .on_drop(
                        cx.listener(move |view, dragged: &DraggedPhotos, window, cx| {
                            view.drop_photos(dragged, collection, window, cx);
                        }),
                    )
            })
            .test_support()
            .context_menu(move |menu, _, _| Self::collection_items(menu, &view, Some(&key)))
            .into_any_element()
    }

    fn render_lightbox(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let lightbox = div().flex_1().min_w_0().relative().bg(color(LIGHTBOX));
        if self.rows.is_empty() {
            let message = if self.loading {
                tr!("library.loading")
            } else if self.shown_roots().is_empty() {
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
                        .when(self.shown_roots().is_empty() && !self.loading, |this| {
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
            Row::Group { group, .. } => self.render_group(index, group, window, cx),
            Row::Faces {
                group, start, end, ..
            } => self.render_faces(index, group, start..end, window, cx),
            Row::Loners { start, end, .. } => self.render_loners(index, start..end, window, cx),
            Row::Asked(collection) => self.render_asked(collection, cx),
            Row::Suggestions {
                collection,
                start,
                end,
            } => self.render_asked_faces(index, collection, start..end, window, cx),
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
        let count = if c.key == Key::Unnamed {
            // What is shown under it is the faces, not their photos.
            let faces = self.library.face_groups.iter().map(|g| g.faces.len());
            i18n::plural("count.faces", faces.sum::<usize>() as u64)
        } else {
            i18n::plural("count.pictures", c.photos.len() as u64)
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
        let dragged_along = self.tray_photos().len();
        let view = cx.entity();
        h_flex()
            .h(px(cell))
            .w_full()
            .px(px(LIGHTBOX_PADDING))
            .children(ids.into_iter().enumerate().map(|(column, id)| {
                let selected = self.selected.contains(&id);
                let info = self.library.info(id);
                let (starred, hidden, video) = (info.starred, info.hidden, info.video);
                let picture = self.thumb_element(id, self.thumb_size, self.thumb_size, window, cx);
                let photo = start + column;
                let view = view.clone();
                let in_tray = selected || self.tray.is_held(id);
                let count = if in_tray { dragged_along } else { 1 };
                div()
                    .id(("thumb", index * 1000 + column))
                    .size(px(cell))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        view.click_photo(collection, photo, event, window, cx);
                    }))
                    // A right click is about the photo under it, as
                    // everywhere: it becomes the selection unless it
                    // already is part of it.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                            view.select_for_menu(collection, photo, cx);
                        }),
                    )
                    .on_drag(DraggedPhotos { origin: id }, move |_, _, _, cx| {
                        cx.new(|_| DragPreview { count })
                    })
                    .test_support()
                    .child(
                        // The frame hugs the picture, so the selection
                        // outline follows its shape.
                        div()
                            .relative()
                            .p(px(3.))
                            .rounded(px(3.))
                            .when(selected, |frame| frame.bg(color(ACCENT)))
                            .child(div().when(hidden, |this| this.opacity(0.35)).child(picture))
                            .when(hidden, |frame| {
                                frame.child(div().absolute().top(px(5.)).left(px(5.)).child(
                                    Icon::new(Glyph::EyeOff).small().text_color(color(TEXT)),
                                ))
                            })
                            // Picasa's mark of a movie among the photos.
                            .when(video, |frame| {
                                frame.child(
                                    div()
                                        .absolute()
                                        .bottom(px(5.))
                                        .left(px(5.))
                                        .p(px(2.))
                                        .rounded(px(3.))
                                        .bg(gpui_kit::rgba(0x000000a0))
                                        .child(
                                            Icon::new(Glyph::Film).small().text_color(color(PANEL)),
                                        ),
                                )
                            })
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
                    .context_menu(move |menu, window, cx| Self::photo_menu(menu, &view, window, cx))
            }))
            .into_any_element()
    }

    fn select_for_menu(&mut self, collection: usize, photo: usize, cx: &mut Context<Self>) {
        let Some(c) = self.library.collections.get(collection) else {
            return;
        };
        let Some(&id) = c.photos.get(photo) else {
            return;
        };
        self.alike.picked.clear();
        if !self.selected.contains(&id) {
            self.selected = vec![id];
        }
        self.range_start = Some((c.key.clone(), photo));
        cx.notify();
    }

    pub(super) fn thumb_element(
        &mut self,
        id: PhotoId,
        max_width: f32,
        max_height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let photo = self.library.photo(id);
        let info = self.library.info(id);
        let (edits, video) = (&info.edits, info.video);
        let stand_in = || {
            let (w, h) = fit(4., 3., max_width, max_height);
            div().w(px(w)).h(px(h)).bg(color(CHROME))
        };
        // A video whose pictures cannot be read here is no failure of
        // the file's: it has a plain dark frame, and its mark.
        if video && self.video.is_none() {
            return stand_in().bg(color(TEXT)).into_any_element();
        }
        match self.thumbs.get(photo, edits, window, cx) {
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
