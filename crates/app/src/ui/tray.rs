//! Picasa's Photo Tray, at the bottom left: what is selected, what was
//! held there from other folders and albums, and the three buttons
//! beside them.

use std::collections::HashMap;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
    px,
};

use super::dialogs::Form;
use super::organise::DraggedPhotos;
use super::*;
use crate::tray;

/// The green of Picasa's Hold pin and of its mark on a held photo.
const HELD: u32 = 0x2e9e3a;
/// The red of Picasa's Clear circle.
const CLEAR: u32 = 0xd0342c;
const BOX_HEIGHT: f32 = 60.;
const BOX_PADDING: f32 = 3.;
const BUTTON_WIDTH: f32 = 28.;
const BUTTON_HEIGHT: f32 = 17.;
const GAP: f32 = 2.;

impl MosaicApp {
    /// The photos selected where one is looking: the open one, or those
    /// picked among the thumbnails.
    pub(super) fn selection(&self) -> Vec<PhotoId> {
        match &self.viewer {
            Some(viewer) => vec![viewer.id],
            None => self.selected.clone(),
        }
    }

    /// The selection in the order it is shown.
    pub(super) fn ordered_selection(&self) -> Vec<PhotoId> {
        let mut selection = self.selection();
        let shown = self
            .selection_key()
            .and_then(|key| self.library.position(&key))
            .map(|collection| &self.library.collections[collection].photos);
        if let Some(shown) = shown {
            let place: HashMap<PhotoId, usize> =
                shown.iter().enumerate().map(|(i, id)| (*id, i)).collect();
            selection.sort_by_key(|id| place.get(id).copied().unwrap_or(usize::MAX));
        }
        selection
    }

    /// Everything in the tray: what is held, then the selection. It is
    /// what the commands that gather photos work on (albums, Export,
    /// Print, the Create menu), with a photo open too.
    pub(super) fn tray_photos(&self) -> Vec<PhotoId> {
        self.tray.contents(&self.selection())
    }

    /// The tray with the selection in the order it is shown, which is
    /// the order a collage, a movie or the sheets of a print take them in.
    pub(super) fn ordered_tray(&self) -> Vec<PhotoId> {
        self.tray.contents(&self.ordered_selection())
    }

    pub(super) fn tray_paths(&self) -> Vec<PathBuf> {
        let tray = self.ordered_tray();
        tray.iter()
            .map(|&id| self.library.photo(id).path.clone())
            .collect()
    }

    /// What a command about the photos themselves works on (a star, a
    /// turn, an edit, a tag, a new name): the open photo, since that is
    /// the one being looked at, and otherwise the whole tray.
    pub(super) fn targets(&self) -> Vec<PhotoId> {
        match &self.viewer {
            Some(viewer) => vec![viewer.id],
            None => self.tray_photos(),
        }
    }

    /// The targets in the order they are shown, which is the order a
    /// batch rename numbers them in.
    pub(super) fn ordered_targets(&self) -> Vec<PhotoId> {
        match &self.viewer {
            Some(viewer) => vec![viewer.id],
            None => self.ordered_tray(),
        }
    }

    /// Picasa's Hold: what is selected stays in the tray while photos
    /// are selected elsewhere.
    pub(super) fn hold(&mut self, cx: &mut Context<Self>) {
        let selection = self.ordered_selection();
        self.tray.hold(&selection);
        self.notice = None;
        cx.notify();
    }

    /// Photos let go of over the tray are held, as in Picasa.
    fn hold_dragged(&mut self, dragged: &DraggedPhotos, cx: &mut Context<Self>) {
        let photos = if self.selected.contains(&dragged.origin) {
            self.ordered_selection()
        } else {
            vec![dragged.origin]
        };
        self.tray.hold(&photos);
        cx.notify();
    }

    /// The photos a drag that began on `origin` carries: the whole tray
    /// if it is in it, as Picasa moved what was gathered from several
    /// folders, and else that photo alone.
    pub(super) fn dragged_photos(&self, origin: PhotoId) -> Vec<PhotoId> {
        if self.selected.contains(&origin) || self.tray.is_held(origin) {
            self.ordered_tray()
        } else {
            vec![origin]
        }
    }

    fn pick_in_tray(&mut self, id: PhotoId, event: &ClickEvent, cx: &mut Context<Self>) {
        let add = event.modifiers().secondary(cx) || event.modifiers().shift;
        self.tray.pick(id, add);
        cx.notify();
    }

    /// Whether Clear has anything to take out of the tray. The open
    /// photo is in it for as long as it is open.
    fn can_clear(&self) -> bool {
        !self.tray.held().is_empty() || (self.viewer.is_none() && !self.selected.is_empty())
    }

    /// Picasa's Clear: the photos picked in the tray leave it, or all of
    /// them if none is picked. Emptying a tray that holds photos asks
    /// first, as Picasa did: they may have taken a while to gather.
    pub(super) fn clear_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.tray.picked(&self.selection());
        if !picked.is_empty() {
            self.tray.release(&picked);
            if self.viewer.is_none() {
                self.selected.retain(|id| !picked.contains(id));
            }
            cx.notify();
            return;
        }
        let held = self.tray.held().len() as u64;
        if held == 0 {
            self.empty_tray(window, cx);
        } else if !window.has_active_dialog(cx) {
            Self::ask(
                Form::new(tr!("tray.clear_title"), tr!("tray.clear_ok")),
                i18n::plural("tray.clear_question", held),
                window,
                cx,
                Self::empty_tray,
            );
        }
    }

    fn empty_tray(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.tray.clear();
        if self.viewer.is_none() {
            self.selected.clear();
            self.range_start = None;
        }
        cx.notify();
    }

    /// A photo that is hidden, while hidden photos are not shown, is not
    /// kept where it could be exported or printed unseen: like the
    /// selection, the tray lets go of it.
    pub(super) fn release_hidden(&mut self) {
        if self.settings.view.show_hidden {
            return;
        }
        let library = &self.library;
        self.tray.retain(|id| !library.info(id).hidden);
    }

    /// Picasa's Add To: the tray goes to the album picked.
    fn album_button(&self, none: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        let albums = self.library.album_list();
        Button::new("add-to-album")
            .xsmall()
            .w(px(BUTTON_WIDTH))
            .h(px(BUTTON_HEIGHT))
            .icon(Icon::new(Glyph::Album).text_color(color(ACCENT)))
            .tooltip(tr!("tray.add_to"))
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
                                let tray = view.tray_photos();
                                view.add_to_album(&token, &tray, cx);
                            });
                        },
                    ));
                }
                menu
            })
    }

    /// The column at the tray's right, as in Picasa: Hold, Clear, Add To.
    fn tray_buttons(&self, none: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let can_hold = self.tray.can_hold(&self.selection());
        v_flex()
            .flex_shrink_0()
            .gap(px(GAP))
            .child(
                Button::new("tray-hold")
                    .xsmall()
                    .w(px(BUTTON_WIDTH))
                    .h(px(BUTTON_HEIGHT))
                    .icon(Icon::new(Glyph::Pin).text_color(color(HELD)))
                    .tooltip(tr!("tray.hold"))
                    .disabled(!can_hold)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.hold(cx))),
            )
            .child(
                Button::new("tray-clear")
                    .xsmall()
                    .w(px(BUTTON_WIDTH))
                    .h(px(BUTTON_HEIGHT))
                    .icon(Icon::new(Glyph::Circle).text_color(color(CLEAR)))
                    .tooltip(tr!("tray.clear"))
                    .disabled(!self.can_clear())
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.clear_tray(window, cx);
                    })),
            )
            .child(self.album_button(none, cx))
    }

    /// One photo of the tray: picked by a click, and marked if it is held.
    fn tray_thumb(
        &mut self,
        index: usize,
        id: PhotoId,
        cell: f32,
        picked: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let frame = if cell < 20. { 1. } else { 2. };
        let side = cell - 2. * frame;
        let picture = self.thumb_element(id, side, side, window, cx);
        let held = self.tray.is_held(id);
        let mark = (cell / 4.).clamp(5., 9.);
        div()
            .id(("tray-thumb", index))
            .size(px(cell))
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                view.pick_in_tray(id, event, cx);
            }))
            .test_support()
            .child(
                div()
                    .relative()
                    .p(px(frame))
                    .rounded(px(2.))
                    .when(picked, |this| this.bg(color(ACCENT)))
                    .child(picture)
                    // Picasa's mark of a held photo, in its lower left corner.
                    .when(held, |this| {
                        this.child(
                            div()
                                .absolute()
                                .bottom(px(frame))
                                .left(px(frame))
                                .size(px(mark))
                                .rounded_full()
                                .bg(color(HELD))
                                .border_1()
                                .border_color(color(PANEL)),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The Photo Tray: what the buttons beside it will act on.
    pub(super) fn render_tray_box(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let photos = self.tray_photos();
        let picked = self.tray.picked(&self.selection());
        let width = SIDEBAR_WIDTH - 16.;
        let room = width - 2. - 2. * BOX_PADDING - 2. * GAP - BUTTON_WIDTH;
        let height = BOX_HEIGHT - 2. - 2. * BOX_PADDING;
        let grid = tray::grid(photos.len(), room, height, GAP);
        let shown = photos.len().min(grid.capacity());
        let more = photos.len() - shown;
        let thumbs: Vec<AnyElement> = photos[..shown]
            .iter()
            .enumerate()
            .map(|(index, &id)| {
                self.tray_thumb(index, id, grid.cell, picked.contains(&id), window, cx)
            })
            .collect();
        // Picasa wrote it in the room the photos leave.
        let caption = if photos.is_empty() {
            Some(tr!("tray.title"))
        } else if grid.rows == 1 && shown < grid.columns {
            Some(tr!("tray.selection"))
        } else {
            None
        };

        h_flex()
            .id("photo-tray")
            .w(px(width))
            .h(px(BOX_HEIGHT))
            .p(px(BOX_PADDING))
            .gap(px(2. * GAP))
            .flex_shrink_0()
            .rounded(px(3.))
            .bg(color(PANEL))
            .border_1()
            .border_color(color(BORDER))
            .drag_over::<DraggedPhotos>(|style, _, _, _| style.border_color(color(HELD)))
            .on_drop(cx.listener(|view, dragged: &DraggedPhotos, _, cx| {
                view.hold_dragged(dragged, cx);
            }))
            .test_support()
            .child(
                h_flex()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(px(GAP))
                    .flex_wrap()
                    .when(grid.rows > 1, gpui_kit::Styled::content_start)
                    .overflow_hidden()
                    .children(thumbs)
                    .children(caption.map(|caption| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_center()
                            .text_color(color(MUTED))
                            .child(caption)
                    }))
                    .when(more > 0, |this| {
                        this.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .right_0()
                                .px_1()
                                .rounded(px(2.))
                                .bg(color(PANEL))
                                .text_size(px(11.))
                                .text_color(color(MUTED))
                                .child(format!("+{more}")),
                        )
                    }),
            )
            .child(self.tray_buttons(photos.is_empty(), cx))
    }
}
