//! Picasa's People: the faces of the open photo, framed on it and listed
//! in a panel where each gets its name, and the people as a whole, who
//! can be renamed, merged and removed.
//!
//! A face is whatever [`model::FaceInfo`] says there is: those of the
//! ini, and those found by looking at the photo (see [`super::scan`]),
//! which are only written to the ini when they get a name, the way
//! [`MosaicApp::name_face`] writes one drawn by hand.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, Focusable as _, FontWeight,
    ImageSource, InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, RenderImage,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription,
    TestSupportExt as _, Window, div, img, px,
};
use mosaic_library::Working;
use mosaic_library::faces::{self, Placement};
use mosaic_library::likeness::FaceId;
use picasa_format::folder::{UNKNOWN_CONTACT, contact_name};
use picasa_format::{Face, Rect64, contacts};

use super::dialogs::{Form, field};
use super::edit::Tool;
use super::*;
use crate::model::{FaceInfo, Ignored};

/// Wide enough for the name of its one button in the languages there are.
const PANEL_WIDTH: f32 = 232.;
const FACE_THUMB: f32 = 40.;
/// Twice what is shown, for screens that have the pixels.
const FACE_PIXELS: u32 = 80;
/// How much of the picture around a face its small picture takes in,
/// as a part of the face's own size.
const FACE_MARGIN: f32 = 0.15;
const SUGGESTIONS: usize = 6;
/// A box dragged smaller than this part of the picture was a slip.
pub(super) const SMALLEST_FACE: f32 = 0.01;

/// A face of the open photo, in the People panel.
pub(super) struct FaceRow {
    pub face: Face,
    pub name: Option<String>,
    /// Whether the ini has the face, or it was only found by looking.
    pub in_ini: bool,
    pub input: Entity<InputState>,
    thumb: Option<Arc<RenderImage>>,
    /// What `thumb` was cut from, and how that was turned.
    thumb_of: (usize, u8),
    _typed: Subscription,
}

/// A part of the open photo that was ignored, which the People panel
/// lists so that it can be had back.
pub(super) struct IgnoredRow {
    pub ignored: Ignored,
    thumb: Option<Arc<RenderImage>>,
    thumb_of: (usize, u8),
}

impl Viewer {
    /// Empties the People panel's lists, handing back the small pictures
    /// for the window to let go of.
    pub(super) fn take_faces(&mut self) -> Vec<Arc<RenderImage>> {
        let rows = std::mem::take(&mut self.faces);
        let ignored = std::mem::take(&mut self.ignored);
        let thumbs = rows.into_iter().filter_map(|row| row.thumb);
        thumbs
            .chain(ignored.into_iter().filter_map(|row| row.thumb))
            .collect()
    }
}

/// The face alone, upright as the photo is shown.
fn face_thumb(working: &Working, rect: Rect64, quarter_turns: u8) -> Arc<RenderImage> {
    let [left, top, right, bottom] = faces::upright(working.orientation, rect);
    let (margin_x, margin_y) = ((right - left) * FACE_MARGIN, (bottom - top) * FACE_MARGIN);
    let (width, height) = (working.image.width(), working.image.height());
    let edge = |at: f32, length: u32| (at.clamp(0., 1.) * length as f32).round() as u32;
    let (x0, x1) = (edge(left - margin_x, width), edge(right + margin_x, width));
    let (y0, y1) = (
        edge(top - margin_y, height),
        edge(bottom + margin_y, height),
    );
    let face = working
        .image
        .crop_imm(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
        .thumbnail(FACE_PIXELS, FACE_PIXELS);
    images::to_render_image(match quarter_turns % 4 {
        1 => face.rotate90(),
        2 => face.rotate180(),
        3 => face.rotate270(),
        _ => face,
    })
}

fn face_row(info: FaceInfo, window: &mut Window, cx: &mut Context<MosaicApp>) -> FaceRow {
    let name = info.name.clone().unwrap_or_default();
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(tr!("people.add_name"))
            .default_value(name)
    });
    let typed = cx.subscribe_in(
        &input,
        window,
        |view, input, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => view.face_entered(input, window, cx),
            // What is offered follows what is typed.
            InputEvent::Change => cx.notify(),
            _ => {}
        },
    );
    FaceRow {
        face: info.face,
        name: info.name,
        in_ini: info.in_ini,
        input,
        thumb: None,
        thumb_of: (0, 0),
        _typed: typed,
    }
}

impl MosaicApp {
    /// The field a face drawn by hand is named in.
    pub(super) fn new_face_field(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("people.add_name")));
        let typed =
            cx.subscribe_in(
                &input,
                window,
                |view, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => view.add_drawn_face(None, window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            );
        (input, typed)
    }

    /// The width of the panel on the right, if one is shown.
    pub(super) fn side_panel_width(&self) -> f32 {
        if self.settings.people_panel {
            PANEL_WIDTH
        } else if self.settings.tags_panel {
            TAGS_WIDTH
        } else if self.settings.properties_panel {
            properties::PANEL_WIDTH
        } else {
            0.
        }
    }

    /// As in Picasa, the panels on the right take each other's place.
    pub(super) fn toggle_people_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.people_panel = !self.settings.people_panel;
        if self.settings.people_panel {
            self.settings.tags_panel = false;
            self.settings.properties_panel = false;
        } else {
            self.cancel_face_tool(window, cx);
        }
        self.save_settings();
        // The thumbnails have more or less room now.
        self.library_will_change();
        cx.notify();
    }

    pub(super) fn toggle_face_boxes(&mut self, cx: &mut Context<Self>) {
        self.settings.face_boxes = !self.settings.face_boxes;
        self.save_settings();
        cx.notify();
    }

    /// The tool is the panel's, and goes when the panel does.
    pub(super) fn cancel_face_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.viewer.as_ref().and_then(|v| v.tool.as_ref()),
            Some(Tool::Face { .. })
        ) {
            self.cancel_tool(window, cx);
        }
    }

    /// How the ini's face rectangles relate to the picture as it is shown
    /// now.
    fn placement(&self) -> Option<Placement> {
        let working = self.viewer.as_ref()?.working.as_ref()?;
        let edits = self.preview_edits()?;
        Some(Placement::new(
            working.orientation,
            &edits,
            working.full_size,
        ))
    }

    /// Brings the panel's list in line with the faces the open photo has.
    /// A face that is still there keeps its field, and what is typed in it.
    pub(super) fn sync_faces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let info = self.library.info(viewer.id);
        let same = viewer.faces.len() == info.faces.len()
            && viewer.faces.iter().zip(&info.faces).all(|(row, face)| {
                row.face == face.face && row.name == face.name && row.in_ini == face.in_ini
            });
        if !same {
            let mut old = std::mem::take(&mut viewer.faces);
            for wanted in info.faces.clone() {
                let kept = old.iter().position(|row| row.face.rect == wanted.face.rect);
                let row = match kept {
                    Some(at) => {
                        let mut row = old.remove(at);
                        // Only when the face itself got another name:
                        // the list also changes when faces are found or
                        // ignored around one whose name is being typed.
                        if row.name != wanted.name {
                            let name = wanted.name.clone().unwrap_or_default();
                            row.input
                                .update(cx, |input, cx| input.set_value(name, window, cx));
                        }
                        row.face = wanted.face;
                        row.name = wanted.name;
                        row.in_ini = wanted.in_ini;
                        row
                    }
                    None => face_row(wanted, window, cx),
                };
                viewer.faces.push(row);
            }
            for thumb in old.into_iter().filter_map(|row| row.thumb) {
                cx.drop_image(thumb, Some(window));
            }
        }
        if !viewer
            .ignored
            .iter()
            .map(|row| &row.ignored)
            .eq(&info.ignored)
        {
            let mut old = std::mem::take(&mut viewer.ignored);
            for &ignored in &info.ignored {
                let kept = old.iter().position(|row| row.ignored == ignored);
                viewer.ignored.push(match kept {
                    Some(at) => old.remove(at),
                    None => IgnoredRow {
                        ignored,
                        thumb: None,
                        thumb_of: (0, 0),
                    },
                });
            }
            for thumb in old.into_iter().filter_map(|row| row.thumb) {
                cx.drop_image(thumb, Some(window));
            }
        }
        let Some(working) = &viewer.working else {
            return;
        };
        let of = (Arc::as_ptr(working) as usize, info.edits.rotation);
        let faces = viewer.faces.iter_mut();
        let faces = faces.map(|row| (row.face.rect, &mut row.thumb, &mut row.thumb_of));
        let ignored = viewer.ignored.iter_mut();
        let ignored = ignored.map(|row| (row.ignored.rect, &mut row.thumb, &mut row.thumb_of));
        for (rect, thumb, thumb_of) in faces.chain(ignored) {
            if thumb.is_none() || *thumb_of != of {
                if let Some(stale) = thumb.replace(face_thumb(working, rect, of.1)) {
                    cx.drop_image(stale, Some(window));
                }
                *thumb_of = of;
            }
        }
    }

    /// The known people a typed name could be the start of: those the
    /// face looks like (`likely`) first, then those whose name begins
    /// with it, then those that have it further in.
    pub(super) fn suggestions(
        &self,
        typed: &str,
        current: Option<&str>,
        likely: &[String],
    ) -> Vec<String> {
        let typed = contact_name(typed).to_lowercase();
        if typed.is_empty() || current.is_some_and(|name| name.to_lowercase() == typed) {
            return Vec::new();
        }
        let people = self.library.people();
        let typed = typed.as_str();
        let matching = |starts: bool| {
            people.iter().filter(move |name| {
                let lower = name.to_lowercase();
                lower.contains(typed)
                    && lower.starts_with(typed) == starts
                    && !likely.contains(name)
            })
        };
        let likely = likely.iter();
        likely
            .filter(|name| name.to_lowercase().contains(typed))
            .chain(matching(true))
            .chain(matching(false))
            .filter(|name| Some(name.as_str()) != current)
            .take(SUGGESTIONS)
            .cloned()
            .collect()
    }

    /// Enter in the field of one of the photo's faces.
    fn face_entered(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = input.read(cx).value().to_string();
        self.name_row(input, &typed, window, cx);
    }

    /// Gives the face whose field `input` is a name, typed or picked.
    fn name_row(
        &mut self,
        input: &Entity<InputState>,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = &self.viewer else {
            return;
        };
        let Some(row) = viewer.faces.iter().find(|row| row.input == *input) else {
            return;
        };
        let (id, face, current) = (viewer.id, row.face.clone(), row.name.clone());
        let name = contact_name(name);
        let name = match self.library.person(&name) {
            Some(known) => known.to_owned(),
            None => name,
        };
        if name.is_empty() || Some(&name) == current.as_ref() {
            // Nothing to change: the field shows whose face it is again.
            let shown = current.unwrap_or_default();
            input.update(cx, |input, cx| input.set_value(shown, window, cx));
        } else if !self.name_face(id, face.rect, Some(face), &name, cx) {
            return;
        }
        self.focus.focus(window, cx);
    }

    /// Writes whose face a part of a photo is. `existing` is the entry the
    /// ini has for it, if it has one. The name is that of a known person,
    /// capitals aside, or makes a new one.
    pub(super) fn name_face(
        &mut self,
        id: PhotoId,
        rect: Rect64,
        existing: Option<Face>,
        name: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let name = contact_name(name);
        // A save in progress writes the same ini when it ends.
        if self.busy || name.is_empty() {
            return false;
        }
        let name = match self.library.person(&name) {
            Some(known) => known.to_owned(),
            None => name,
        };
        let contact = self
            .library
            .contact_for(&name, Some(id.folder))
            .unwrap_or_else(|| contacts::new_id(|id| self.library.knows_contact(id)));
        self.library_will_change();
        self.error = None;
        // Whoever said it was not theirs has now said that it is.
        let path = self.library.photo(id).path.clone();
        self.remember_refused(|refused| refused.allow(&path, rect, &name));
        // The app's own list is told first, so the person is known even
        // if the photo's folder cannot be written to.
        self.remember_people(|people| people.set(std::slice::from_ref(&contact), &name));
        let face = Face {
            rect,
            contact_id: contact.clone(),
        };
        let written = self.library.update_meta(id, |meta, file| {
            let replaced = existing
                .as_ref()
                .is_some_and(|old| meta.replace_face(file, old, &face));
            if !replaced {
                meta.add_face(file, &face);
            }
            meta.set_contact(&contact, &name);
            if let Some(old) = existing.filter(|old| old.contact_id != contact) {
                meta.forget_contact(&old.contact_id);
            }
        });
        let done = written.is_ok();
        if let Err(e) = written {
            let folder = self.library.folders[id.folder].path.clone();
            self.report_folder_error(&(folder, e));
        }
        self.library_changed(cx);
        done
    }

    /// Picasa's X beside a face. It takes the name off, and the face stays
    /// as one nobody has named. On a face that has no name it is Picasa's
    /// "ignore": the face is not shown again, however often the photo is
    /// looked at. Nothing is asked, since nothing is lost: the list of
    /// what was ignored keeps the rectangle, the one Picasa found too,
    /// and the panel gives it back.
    fn remove_face(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else {
            return;
        };
        let Some(row) = viewer.faces.get(index) else {
            return;
        };
        // A save in progress writes the same ini when it ends.
        if self.busy {
            return;
        }
        let (id, face) = (viewer.id, row.face.clone());
        if row.name.is_some() {
            self.change_photos(&[id], cx, move |meta, file, _| {
                meta.unname_face(file, &face);
                meta.forget_contact(&face.contact_id);
            });
            return;
        }
        let face = self.face_id(model::ShownFace {
            photo: id,
            rect: face.rect,
        });
        self.ignore_faces(&[face], cx);
    }

    /// Picasa's "ignore" for faces nobody named, wherever they are shown.
    pub(super) fn ignore_faces(&mut self, faces: &[FaceId], cx: &mut Context<Self>) {
        // A save in progress writes the same ini when it ends.
        if self.busy {
            return;
        }
        let mut listed = Vec::new();
        let mut photos = Vec::new();
        let mut in_ini: HashMap<String, Vec<Face>> = HashMap::new();
        for face in faces {
            let Some(id) = self.library.id_of(&face.photo) else {
                continue;
            };
            let mut known = self.library.info(id).faces.iter();
            let Some(known) = known.find(|f| f.name.is_none() && f.face.rect == face.rect) else {
                continue;
            };
            let ignored = Ignored {
                rect: face.rect,
                from_ini: known.in_ini,
            };
            listed.push((face.photo.clone(), ignored));
            if known.in_ini {
                let file = self.library.photo(id).file_name.clone();
                in_ini.entry(file).or_default().push(known.face.clone());
                photos.push(id);
            }
        }
        if listed.is_empty() {
            return;
        }
        // Listed first: once the ini has let go of a face, the list is
        // all that keeps it from being found again.
        self.remember_ignored(cx, |list| list.add(&listed));
        if photos.is_empty() {
            return;
        }
        self.library_will_change();
        let written = self.library.update_photos(&photos, |meta, file, info| {
            for face in in_ini.get(file).into_iter().flatten() {
                // A copy of the photo in another folder has the same name
                // and the same faces, which may not be ignored there.
                if info.ignored.iter().any(|i| i.rect == face.rect) {
                    meta.remove_face(file, face);
                    meta.forget_contact(&face.contact_id);
                }
            }
        });
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.library_changed(cx);
    }

    /// Has a face that was ignored back. One the ini had is written there
    /// again as it was: it may be one Picasa found and nothing here does.
    fn restore_face(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else {
            return;
        };
        let Some(row) = viewer.ignored.get(index) else {
            return;
        };
        if self.busy {
            return;
        }
        let (id, ignored) = (viewer.id, row.ignored);
        let path = self.library.photo(id).path.clone();
        self.remember_ignored(cx, |list| list.remove(&path, ignored.rect));
        let info = self.library.info(id);
        let mut there = info.faces.iter();
        let there = there.any(|f| f.in_ini && f.face.rect == ignored.rect);
        if ignored.from_ini && !there {
            let face = Face {
                rect: ignored.rect,
                contact_id: UNKNOWN_CONTACT.to_owned(),
            };
            self.change_photos(&[id], cx, move |meta, file, _| {
                meta.add_face(file, &face);
            });
        }
    }

    fn remember_ignored(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut state::IgnoredFaces) -> std::io::Result<()>,
    ) {
        self.error = None;
        if let Err(e) = change(&mut self.ignored) {
            self.error = Some(t!("error.remember_ignored", error = e).into_owned());
        }
        self.library_will_change();
        self.library.set_ignored(self.ignored.all());
        self.library_changed(cx);
    }

    pub(super) fn remember_people(
        &mut self,
        change: impl FnOnce(&mut state::PeopleStore) -> std::io::Result<()>,
    ) {
        if let Err(e) = change(&mut self.people) {
            self.error = Some(t!("error.remember_person", error = e).into_owned());
        }
        self.library.set_people(self.people.names());
    }

    /// Picasa's "Add a person manually": a box is drawn on the picture,
    /// which is shown whole for it, and then named in the panel.
    pub(super) fn start_face_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_session(window, cx);
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        viewer.use_tool(Tool::Face {
            rect: None,
            anchor: None,
        });
        self.new_face
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.refresh_picture(window, cx);
        cx.notify();
    }

    /// Once the box is drawn, the name is what is missing.
    pub(super) fn face_drawn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_face.focus_handle(cx).focus(window, cx);
    }

    /// Names the box drawn on the picture, with `name` or else what the
    /// field has, and writes it as a face of the photo.
    fn add_drawn_face(&mut self, name: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.new_face.read(cx).value().to_string();
        let name = name.unwrap_or(&typed);
        let Some(viewer) = &self.viewer else {
            return;
        };
        let Some(Tool::Face {
            rect: Some(drawn), ..
        }) = viewer.tool
        else {
            return;
        };
        let Some(placement) = self.placement() else {
            return;
        };
        let id = viewer.id;
        if !self.name_face(id, placement.from_shown(drawn), None, name, cx) {
            return;
        }
        if let Some(viewer) = &mut self.viewer {
            viewer.tool = None;
        }
        self.new_face
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// The frames and names drawn over the picture, `width` by `height`
    /// on screen. Not with the photo alone on the screen, where Picasa
    /// showed none either, nor under a tool that works on the picture.
    pub(super) fn face_overlays(&self, width: f32, height: f32) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let Some(viewer) = self.viewer.as_ref().filter(|_| self.show.is_none()) else {
            return out;
        };
        let drawn = match &viewer.tool {
            Some(Tool::Face { rect, .. }) => *rect,
            Some(_) => return out,
            None => None,
        };
        let frame = |[left, top, right, bottom]: [f32; 4]| {
            div()
                .absolute()
                .left(px(left * width))
                .top(px(top * height))
                .w(px((right - left) * width))
                .h(px((bottom - top) * height))
        };
        let light = gpui_kit::rgba(0xffffffe0);
        let dark = gpui_kit::rgba(0x000000a0);
        let placement = self.placement().filter(|_| self.settings.face_boxes);
        for (index, row) in viewer.faces.iter().enumerate() {
            let Some(rect) = placement.as_ref().and_then(|p| p.to_shown(row.face.rect)) else {
                continue;
            };
            // Light inside dark, to show on any picture.
            out.push(
                frame(rect)
                    .id(("face-box", index))
                    .test_support()
                    .border_1()
                    .border_color(dark)
                    .child(div().size_full().border_1().border_color(light))
                    .into_any_element(),
            );
            if let Some(name) = &row.name {
                out.push(
                    div()
                        .absolute()
                        .left(px(rect[0] * width))
                        .top(px(rect[3] * height + 2.))
                        .px_1()
                        .rounded(px(2.))
                        .bg(dark)
                        .text_color(light)
                        .text_size(px(11.))
                        .whitespace_nowrap()
                        .child(SharedString::from(name.clone()))
                        .into_any_element(),
                );
            }
        }
        if let Some(rect) = drawn {
            out.push(
                frame(rect)
                    .id("face-drawn")
                    .test_support()
                    .border_2()
                    .border_color(color(ACCENT))
                    .into_any_element(),
            );
        }
        out
    }

    /// The names of the people in the targets, with how many have each.
    pub(super) fn target_people(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for id in self.targets() {
            for name in &self.library.info(id).people {
                *counts.entry(name.clone()).or_default() += 1;
            }
        }
        counts.into_iter().collect()
    }

    /// The names offered under a field, each a click away: for the face
    /// whose field `input` is, or without one for the face being drawn.
    fn render_suggestions(
        row: usize,
        names: Vec<String>,
        input: Option<&Entity<InputState>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        v_flex()
            .ml(px(FACE_THUMB + 4.))
            .children(names.into_iter().enumerate().map(|(n, name)| {
                let input = input.cloned();
                let label = SharedString::from(name.clone());
                div()
                    .id(("face-suggestion", row * 10 + n))
                    .px_1()
                    .rounded(px(2.))
                    .cursor_pointer()
                    .truncate()
                    .hover(|this| this.bg(color(LIGHTBOX)))
                    .child(label)
                    .on_click(
                        cx.listener(move |view, _: &ClickEvent, window, cx| match &input {
                            Some(input) => view.name_row(input, &name, window, cx),
                            None => view.add_drawn_face(Some(&name), window, cx),
                        }),
                    )
                    .test_support()
            }))
    }

    fn render_face_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(viewer) = &self.viewer else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (index, row) in viewer.faces.iter().enumerate() {
            let picture = div()
                .size(px(FACE_THUMB))
                .flex_shrink_0()
                .rounded(px(2.))
                .overflow_hidden()
                .bg(color(CHROME))
                .children(row.thumb.clone().map(|thumb| {
                    img(ImageSource::Render(thumb))
                        .size(px(FACE_THUMB))
                        .object_fit(ObjectFit::Cover)
                }));
            out.push(
                h_flex()
                    .gap_1()
                    .child(picture)
                    .child(
                        div()
                            .id(("face-name", index))
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&row.input).small())
                            .test_support(),
                    )
                    .child(
                        Button::new(("face-remove", index))
                            .ghost()
                            .xsmall()
                            .icon(Glyph::X)
                            .tooltip(if row.name.is_some() {
                                tr!("people.remove_name")
                            } else {
                                tr!("people.ignore_face")
                            })
                            .disabled(self.busy)
                            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                view.remove_face(index, cx);
                            })),
                    )
                    .into_any_element(),
            );
            let typed = row.input.read(cx).value().to_string();
            let likely = if row.name.is_none() {
                self.library.candidates(viewer.id, row.face.rect)
            } else {
                Vec::new()
            };
            // Picasa's question under a face it thinks it knows, until
            // something else is typed for it.
            if let Some(name) = likely.first().filter(|_| typed.trim().is_empty()) {
                out.push(self.render_question(index, viewer.id, row.face.rect, name, cx));
            }
            let names = self.suggestions(&typed, row.name.as_deref(), &likely);
            if !names.is_empty() {
                out.push(
                    Self::render_suggestions(index, names, Some(&row.input), cx).into_any_element(),
                );
            }
        }
        out
    }

    /// "Is this Maria?" under a face, with a button for yes and one for no.
    fn render_question(
        &self,
        index: usize,
        id: PhotoId,
        rect: Rect64,
        name: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let face = model::ShownFace { photo: id, rect };
        let (yes, no) = (name.to_owned(), name.to_owned());
        h_flex()
            .id(("face-question", index))
            .ml(px(FACE_THUMB + 4.))
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(color(ACCENT))
                    .child(SharedString::from(t!("people.is_this", name = name))),
            )
            .child(
                Button::new(("face-yes", index))
                    .xsmall()
                    .icon(Glyph::Check)
                    .tooltip(tr!("people.confirm"))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.name_faces(&[face], &yes, true, cx);
                    })),
            )
            .child(
                Button::new(("face-no", index))
                    .xsmall()
                    .icon(Glyph::X)
                    .tooltip(tr!("people.reject"))
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.reject_face(face, &no, cx);
                    })),
            )
            .test_support()
            .into_any_element()
    }

    /// What was ignored in the open photo, each part with the button that
    /// has it back: Picasa's "Ignored" list, for one photo.
    fn render_ignored_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(viewer) = self.viewer.as_ref().filter(|v| !v.ignored.is_empty()) else {
            return Vec::new();
        };
        let heading = div()
            .mt_2()
            .text_size(px(12.))
            .text_color(color(MUTED))
            .child(tr!("people.ignored"));
        let mut out = vec![heading.into_any_element()];
        for (index, row) in viewer.ignored.iter().enumerate() {
            let picture = div()
                .size(px(FACE_THUMB))
                .flex_shrink_0()
                .rounded(px(2.))
                .overflow_hidden()
                .bg(color(CHROME))
                .opacity(0.6)
                .children(row.thumb.clone().map(|thumb| {
                    img(ImageSource::Render(thumb))
                        .size(px(FACE_THUMB))
                        .object_fit(ObjectFit::Cover)
                }));
            out.push(
                h_flex()
                    .id(("face-ignored", index))
                    .gap_1()
                    .child(picture)
                    .child(
                        Button::new(("face-restore", index))
                            .small()
                            .label(tr!("people.restore_face"))
                            .disabled(self.busy)
                            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                view.restore_face(index, cx);
                            })),
                    )
                    .test_support()
                    .into_any_element(),
            );
        }
        out
    }

    /// The field for the name of the box drawn on the picture, with the
    /// people it could be.
    fn render_new_face(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let field = div()
            .id("new-face-name")
            .child(Input::new(&self.new_face).small())
            .test_support();
        let mut out = vec![field.into_any_element()];
        let typed = self.new_face.read(cx).value().to_string();
        let names = self.suggestions(&typed, None, &[]);
        if !names.is_empty() {
            // After the rows of the faces there are, whose ids these share.
            let row = self.viewer.as_ref().map_or(0, |v| v.faces.len());
            out.push(Self::render_suggestions(row, names, None, cx).into_any_element());
        }
        out
    }

    /// Picasa's People panel. With a photo open it lists its faces, each
    /// with a field for the name; over the thumbnails it only says who is
    /// in the selected photos, since a face needs its photo to be seen.
    pub(super) fn render_people_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let panel = v_flex()
            .id("people-panel")
            .w(px(PANEL_WIDTH))
            .flex_shrink_0()
            .p_2()
            .gap_2()
            .bg(color(PANEL))
            .border_l_1()
            .border_color(color(BORDER))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(color(MUTED))
                    .child(tr!("people.title")),
            );
        let note = |text: SharedString| {
            div()
                .text_size(px(12.))
                .text_color(color(MUTED))
                .child(text)
        };
        let Some(viewer) = &self.viewer else {
            let targets = self.targets().len();
            let rows = self.target_people().into_iter().map(|(name, count)| {
                let label = if count < targets {
                    format!("{name} ({count})")
                } else {
                    name
                };
                div().truncate().child(SharedString::from(label))
            });
            return panel
                .child(v_flex().gap_0p5().children(rows))
                .child(note(tr!("people.open_hint")))
                .into_any_element();
        };
        let drawing = match &viewer.tool {
            Some(Tool::Face { rect, .. }) => Some(rect.is_some()),
            _ => None,
        };
        let ready = viewer.working.is_some() && viewer.tool.is_none() && !self.busy;
        let nobody = viewer.faces.is_empty() && drawing.is_none();
        panel
            .child(
                v_flex()
                    .id("face-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_1()
                    .children(self.render_face_rows(cx))
                    .when(nobody, |this| this.child(note(tr!("people.none"))))
                    .children(self.render_ignored_rows(cx)),
            )
            .when(drawing == Some(true), |this| {
                this.children(self.render_new_face(cx))
            })
            .child(
                Button::new("face-add")
                    .small()
                    .label(tr!("people.add_manually"))
                    .disabled(!ready || self.viewing_video())
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.start_face_tool(window, cx);
                    })),
            )
            .into_any_element()
    }

    /// What can be done to a person as a whole.
    pub(super) fn person_items(menu: PopupMenu, view: &Entity<Self>, name: &str) -> PopupMenu {
        let (renamed, removed) = (name.to_owned(), name.to_owned());
        let (renaming, removing) = (view.clone(), view.clone());
        menu.item(
            PopupMenuItem::new(tr!("menu.rename_person")).on_click(move |_, window, cx| {
                renaming.update(cx, |_, cx| Self::rename_person_dialog(&renamed, window, cx));
            }),
        )
        .item(
            PopupMenuItem::new(tr!("menu.remove_person")).on_click(move |_, window, cx| {
                removing.update(cx, |view, cx| {
                    view.remove_person_dialog(&removed, window, cx);
                });
            }),
        )
    }

    pub(super) fn rename_person_dialog(name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = Self::dialog_input(name, window, cx);
        let form = Form::new(tr!("people.rename"), tr!("rename.ok")).input(&input);
        let shown = input.clone();
        let name = name.to_owned();
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| field(tr!("people.name"), Input::new(&shown)),
            move |view, window, cx| {
                let typed = input.read(cx).value().to_string();
                view.rename_person(&name, &typed, window, cx);
            },
        );
    }

    /// Gives a person another name. If that is somebody else's, Picasa
    /// asked whether the two are the same person, and so does this.
    pub(super) fn rename_person(
        &mut self,
        name: &str,
        to: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let to = contact_name(to);
        if self.busy || to.is_empty() || to == name {
            return;
        }
        let other = self.library.person(&to);
        // Their own name with other capitals is only a new spelling.
        if let Some(other) = other.filter(|other| other.to_lowercase() != name.to_lowercase()) {
            let (from, into) = (name.to_owned(), other.to_owned());
            let question = t!("people.merge_question", from = from, into = into);
            Self::ask(
                Form::new(tr!("people.merge"), tr!("people.merge_ok")),
                question.into_owned(),
                window,
                cx,
                move |view, _, cx| view.merge_person(&from, &into, cx),
            );
            return;
        }
        let ids = self.library.contacts_of(name);
        self.person_becomes(name, &to);
        self.library_will_change();
        self.error = None;
        self.remember_refused(|refused| refused.renamed(name, &to));
        self.remember_people(|people| people.set(&ids, &to));
        let folders = self.library.folders_mentioning(&ids);
        let written = self.library.update_folders(&folders, |meta| {
            meta.rename_contacts(&ids, &to);
        });
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.library_changed(cx);
    }

    /// Makes every face of one person a face of another.
    pub(super) fn merge_person(&mut self, from: &str, into: &str, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let ids = self.library.contacts_of(from);
        let theirs = self.library.contacts_of(into);
        let Some(usual) = self.library.contact_for(into, None) else {
            return;
        };
        self.person_becomes(from, into);
        self.library_will_change();
        self.error = None;
        let folders = self.library.folders_mentioning(&ids);
        let written = self.library.update_folders(&folders, |meta| {
            // The id a folder already has for them, where it has one.
            let known = theirs.iter().find(|id| meta.mentions_contact(id));
            meta.merge_contacts(&ids, known.unwrap_or(&usual), into);
        });
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.remember_people(|people| {
            people.remove(&ids)?;
            people.set(std::slice::from_ref(&usual), into)
        });
        // What was said not to be the one is not the other, who is them.
        self.remember_refused(|refused| refused.renamed(from, into));
        self.library_changed(cx);
    }

    pub(super) fn remove_person_dialog(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pictures = self
            .library
            .position(&Key::Person(name.to_owned()))
            .map_or(0, |c| self.library.collections[c].photos.len());
        let question =
            i18n::plural("people.remove_question", pictures as u64).replace("%{name}", name);
        let name = name.to_owned();
        Self::ask(
            Form::new(tr!("people.remove"), tr!("people.remove")).danger(),
            question,
            window,
            cx,
            move |view, window, cx| view.remove_person(&name, window, cx),
        );
    }

    /// Takes a person out of the library: their faces lose their name,
    /// and stay marked on the photos.
    pub(super) fn remove_person(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let key = Key::Person(name.to_owned());
        if self.viewer.as_ref().is_some_and(|v| v.key == key) {
            self.close_viewer(window, cx);
        }
        let ids = self.library.contacts_of(name);
        self.library_will_change();
        self.error = None;
        let folders = self.library.folders_mentioning(&ids);
        let written = self.library.update_folders(&folders, |meta| {
            meta.remove_contacts(&ids);
        });
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.remember_people(|people| people.remove(&ids));
        self.remember_refused(|refused| refused.forget(name));
        self.library_changed(cx);
    }

    /// What was open or picked under a person's name follows them to the
    /// name they are about to have.
    fn person_becomes(&mut self, from: &str, to: &str) {
        let (from, to) = (Key::Person(from.to_owned()), Key::Person(to.to_owned()));
        if let Some(viewer) = self.viewer.as_mut().filter(|v| v.key == from) {
            viewer.key = to.clone();
        }
        if let Some((key, _)) = self.range_start.as_mut().filter(|(key, _)| *key == from) {
            *key = to.clone();
        }
        if self.current.as_ref() == Some(&from) {
            self.anchor = Some(Anchor {
                key: to,
                spot: Spot::Header,
                offset: 0.,
            });
        }
    }
}
