//! Picasa's "Unnamed" and its suggestions: the faces nobody named, alike
//! ones together to be named at once, and under each person the faces
//! that could be theirs, to say yes or no to.
//!
//! Which faces are alike is worked out behind the window by
//! [`Likeness`], from the faces [`model::Library`] has and what each
//! looks like. The window never waits for it: it shows what was last
//! worked out, less whatever got a name since. Nothing here names a
//! face by itself. A name goes to the ini when the user gives or
//! confirms it, the way [`MosaicApp::name_face`] writes one; what a face
//! is not is kept with the settings.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, ImageSource,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Priority, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Subscription, Task,
    TestSupportExt as _, Window, div, img, px,
};
use mosaic_library::likeness::{self, FaceId, Known, Likeness, Thresholds};
use picasa_format::folder::contact_name;
use picasa_format::{Face, Rect64, contacts};

use super::dialogs::{Form, field, note};
use super::*;
use crate::images::Thumb;
use crate::model::{GroupKey, Refusal, ShownFace};

/// The row above the faces of a group, where it is named.
pub(super) const GROUP_HEIGHT: f32 = 40.;
/// The row above the faces asked about for a person.
pub(super) const ASKED_HEIGHT: f32 = 44.;
/// What a face has under it: a field for its name, or the buttons to
/// say yes or no.
pub(super) const UNDER_FACE: f32 = 30.;
/// And the line under the field of a face on its own, which says who it
/// could be.
pub(super) const GUESS_HEIGHT: f32 = 18.;
const FIELD_WIDTH: f32 = 200.;
/// The names offered beside the field of a group.
const OFFERED: usize = 3;
/// Fields kept for groups that are not on the screen, before the ones
/// longest out of sight are let go of.
const FIELDS_KEPT: usize = 200;

enum Change {
    Folder(PathBuf, Vec<Known>),
    /// These are all the folders there are.
    Only(HashSet<PathBuf>),
    Thresholds(Thresholds),
}

/// The faces last said yes to at once, each as it was before: `None` for
/// one the ini did not have, else the ini's entry for it.
struct Confirmed {
    person: String,
    faces: Vec<(PathBuf, Rect64, Option<Face>)>,
}

struct NameField {
    input: Entity<InputState>,
    last_drawn: u64,
    _typed: Subscription,
}

pub(super) struct Alike {
    /// Where the groups are kept from one run to the next.
    file: PathBuf,
    /// Held so that a newer one takes its place: the groups are written
    /// once nothing has changed them for a while.
    keeping: Option<Task<()>>,
    /// `None` while it is at work behind the window.
    engine: Option<Likeness>,
    /// How alike the faces of a group had to be for the groups last
    /// worked out, which the setting may have moved on from since.
    grouped_at: f32,
    /// What it has not been told yet.
    waiting: Vec<Change>,
    /// The fields the groups on the screen are named in.
    fields: HashMap<GroupKey, NameField>,
    frame: u64,
    /// What "Undo" on a person's page takes back, until the app is
    /// closed or the next Confirm All.
    confirmed: Option<Confirmed>,
    /// The faces picked under "Unnamed", to be ignored at once.
    pub picked: HashSet<FaceId>,
    /// Where a range picked with Shift starts.
    picked_from: Option<FaceId>,
}

impl Alike {
    pub fn new(thresholds: Thresholds, file: PathBuf) -> Self {
        Alike {
            file,
            keeping: None,
            engine: Some(Likeness::new(thresholds)),
            grouped_at: thresholds.group,
            waiting: Vec::new(),
            fields: HashMap::new(),
            frame: 0,
            confirmed: None,
            picked: HashSet::new(),
            picked_from: None,
        }
    }

    /// Where the groups of the last run are, and how alike their faces
    /// had to be: to read them, which takes a while, off this thread.
    pub fn kept(&self) -> (PathBuf, f32) {
        (self.file.clone(), self.grouped_at)
    }

    /// Takes the groups of the last run, before any face is compared.
    pub fn remember(&mut self, groups: Vec<Vec<FaceId>>) {
        if let Some(engine) = &mut self.engine {
            engine.remember(groups);
        }
    }

    /// Whether everything known of the faces has been compared.
    #[cfg(test)]
    pub fn settled(&self) -> bool {
        self.engine.is_some() && self.waiting.is_empty()
    }

    /// What is typed in the field of a group that has the keyboard, if
    /// one has.
    #[cfg(test)]
    pub fn focused_field(&self, window: &Window, cx: &gpui_kit::App) -> Option<String> {
        use gpui_kit::Focusable as _;
        let mut fields = self.fields.values();
        let focused = fields.find(|field| field.input.focus_handle(cx).is_focused(window))?;
        Some(focused.input.read(cx).value().to_string())
    }

    /// Call once for each frame drawn.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        if self.fields.len() > FIELDS_KEPT {
            let frame = self.frame;
            self.fields.retain(|_, field| field.last_drawn + 2 >= frame);
        }
    }
}

impl MosaicApp {
    /// Has the faces compared again where they are not as they were.
    /// Called after anything that may have changed them.
    pub(super) fn compare_faces(&mut self, cx: &mut Context<Self>) {
        let (folders, all) = self.library.take_faces();
        if all {
            let paths = folders.iter().map(|(path, _)| path.clone()).collect();
            self.alike.waiting.push(Change::Only(paths));
        }
        let changes = folders.into_iter();
        let changes = changes.map(|(path, faces)| Change::Folder(path, faces));
        self.alike.waiting.extend(changes);
        self.run_likeness(cx);
    }

    fn run_likeness(&mut self, cx: &mut Context<Self>) {
        if self.alike.waiting.is_empty() {
            return;
        }
        let Some(mut engine) = self.alike.engine.take() else {
            return;
        };
        let changes = std::mem::take(&mut self.alike.waiting);
        // Like the scan: after whatever else is waiting for a processor.
        let work = cx
            .background_executor()
            .spawn_with_priority(Priority::Low, async move {
                let mut whole = false;
                for change in changes {
                    match change {
                        Change::Folder(path, faces) => engine.set_folder(&path, faces),
                        Change::Only(folders) => {
                            engine.retain_folders(|path| folders.contains(path));
                            whole = true;
                        }
                        Change::Thresholds(thresholds) => engine.set_thresholds(thresholds),
                    }
                }
                // Told of every folder there is, what the last run had
                // of other faces is of faces that are gone.
                if whole {
                    engine.forget_remembered();
                }
                let snapshot = engine.snapshot();
                (engine, snapshot)
            });
        cx.spawn(async move |view, cx| {
            let (engine, snapshot) = work.await;
            view.update(cx, |view, cx| {
                view.alike.grouped_at = engine.thresholds().group;
                view.alike.engine = Some(engine);
                view.library_will_change();
                view.library.set_likeness(snapshot);
                view.library_changed(cx);
                view.keep_groups(cx);
                // What came while it was away.
                view.run_likeness(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Writes the groups to their file once they have stayed as they
    /// are for a while: during a scan they change several times a
    /// second.
    fn keep_groups(&mut self, cx: &mut Context<Self>) {
        self.alike.keeping = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(INDEX_DELAY).await;
            let Ok((file, threshold, groups)) = view.read_with(cx, |view, _| {
                let (file, threshold) = view.alike.kept();
                (file, threshold, view.library.alike_groups())
            }) else {
                return;
            };
            // Without it the next start only compares the faces again.
            cx.background_spawn(async move {
                let _ = likeness::save_groups(&file, threshold, &groups);
            })
            .await;
        }));
    }

    /// Sets Picasa's two sliders.
    pub(super) fn set_alike(&mut self, thresholds: Thresholds, cx: &mut Context<Self>) {
        if thresholds == self.settings.alike {
            return;
        }
        self.settings.alike = thresholds;
        self.save_settings();
        self.alike.waiting.push(Change::Thresholds(thresholds));
        self.run_likeness(cx);
        cx.notify();
    }

    /// Picasa's Tools > Options > Name Tags, as far as it is about which
    /// faces are put together.
    pub(super) fn name_tags_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.settings.alike;
        let slider = |level: f32, cx: &mut Context<Self>| {
            cx.new(|_| {
                SliderState::new()
                    .min(likeness::LEAST)
                    .max(likeness::MOST)
                    .step(0.01)
                    .default_value(level)
            })
        };
        let (suggest, group) = (slider(now.suggest, cx), slider(now.group, cx));
        // The numbers beside the sliders follow them.
        let follow = |slider: &Entity<SliderState>, window: &mut Window, cx: &mut Context<Self>| {
            window.subscribe(slider, cx, |_, _: &SliderEvent, window, _| window.refresh())
        };
        let following = [follow(&suggest, window, cx), follow(&group, window, cx)];
        let (shown_suggest, shown_group) = (suggest.clone(), group.clone());
        let mut form = Form::new(tr!("name_tags.title"), tr!("dialog.ok"));
        form.width = 460.;
        Self::open_form(
            form,
            window,
            cx,
            move |_, cx| {
                let _ = &following;
                let line = |id: &'static str, label: SharedString, state: &Entity<SliderState>| {
                    let level = (state.read(cx).value().end() * 100.).round() as u32;
                    field(
                        label,
                        h_flex()
                            .id(id)
                            .gap_3()
                            .child(div().w(px(300.)).child(Slider::new(state)))
                            .child(SharedString::from(format!("{level}")))
                            .test_support(),
                    )
                };
                v_flex()
                    .gap_3()
                    .child(line(
                        "suggestion-threshold",
                        tr!("name_tags.suggest"),
                        &shown_suggest,
                    ))
                    .child(note(tr!("name_tags.suggest_note")))
                    .child(line(
                        "cluster-threshold",
                        tr!("name_tags.group"),
                        &shown_group,
                    ))
                    .child(note(tr!("name_tags.group_note")))
                    .into_any_element()
            },
            move |view, _, cx| {
                let level = |state: &Entity<SliderState>, cx: &Context<Self>| {
                    let level = (state.read(cx).value().end() * 100.).round() / 100.;
                    level.clamp(likeness::LEAST, likeness::MOST)
                };
                let thresholds = Thresholds {
                    group: level(&group, cx),
                    suggest: level(&suggest, cx),
                };
                view.set_alike(thresholds, cx);
            },
        );
    }

    /// The field a group of unnamed faces is named in, made when the
    /// group first comes on the screen.
    fn group_field(
        &mut self,
        key: &GroupKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let frame = self.alike.frame;
        if let Some(field) = self.alike.fields.get_mut(key) {
            field.last_drawn = frame;
            return field.input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("people.add_name")));
        let named = key.clone();
        let typed = cx.subscribe_in(
            &input,
            window,
            move |view, input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let typed = input.read(cx).value().to_string();
                    view.name_group(&named, &typed, window, cx);
                }
                // The names offered follow what is typed.
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        );
        let field = NameField {
            input: input.clone(),
            last_drawn: frame,
            _typed: typed,
        };
        self.alike.fields.insert(key.clone(), field);
        input
    }

    /// Gives every face of a group a name. A face somebody said is not
    /// that person's stays as it is, unless it is the only one: then the
    /// name was typed for that very face.
    pub(super) fn name_group(
        &mut self,
        key: &GroupKey,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = &self.library;
        // A face on its own is known by itself: see `render_loners`.
        let named = |group: &&model::FaceGroup| match (key, group.faces.as_slice()) {
            (GroupKey::Alone(face), [only]) => {
                only.rect == face.rect && library.photo(only.photo).path == face.photo
            }
            _ => group.key == *key,
        };
        let Some(group) = library.face_groups.iter().find(named) else {
            return;
        };
        let faces = group.faces.clone();
        if self.name_faces(&faces, name, faces.len() == 1, cx) {
            self.alike.fields.remove(key);
            self.focus.focus(window, cx);
        }
    }

    /// Writes that some faces nobody named are a person's, each to the
    /// ini of its own folder, once for each folder. With `even_refused`,
    /// also the faces somebody said are not that person's. Says whether
    /// there was anything to do, and it was not refused.
    pub(super) fn name_faces(
        &mut self,
        faces: &[ShownFace],
        name: &str,
        even_refused: bool,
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
        let faces: Vec<ShownFace> = faces
            .iter()
            .filter(|face| even_refused || !self.library.is_refused(face.photo, face.rect, &name))
            .copied()
            .collect();
        if faces.is_empty() {
            return false;
        }
        let theirs = self.library.contacts_of(&name);
        let usual = self
            .library
            .contact_for(&name, None)
            .unwrap_or_else(|| contacts::new_id(|id| self.library.knows_contact(id)));
        self.library_will_change();
        self.error = None;
        // The app's own list is told first, so the person is known even
        // if a folder cannot be written to.
        self.remember_people(|people| people.set(std::slice::from_ref(&usual), &name));
        for face in &faces {
            let path = self.library.photo(face.photo).path.clone();
            let allowed = self.refused.allow(&path, face.rect, &name);
            if let Err(e) = allowed {
                self.error = Some(t!("error.remember_refused", error = e).into_owned());
            }
        }
        self.library.set_refused(self.refused.all());
        // By the name of the file and the place of the face, which is
        // what the ini of a folder knows a face by.
        let mut wanted: HashMap<String, Vec<Rect64>> = HashMap::new();
        for face in &faces {
            let file = self.library.photo(face.photo).file_name.clone();
            wanted.entry(file).or_default().push(face.rect);
        }
        let photos: Vec<PhotoId> = faces.iter().map(|face| face.photo).collect();
        let written = self.library.update_photos(&photos, |meta, file, info| {
            // The id the folder already has for them, where it has one.
            let known = theirs.iter().find(|id| meta.mentions_contact(id));
            let contact = known.unwrap_or(&usual);
            let rects = wanted.get(file).map_or(&[][..], Vec::as_slice);
            for old in info.faces.iter().filter(|old| old.name.is_none()) {
                if !rects.contains(&old.face.rect) {
                    continue;
                }
                let face = Face {
                    rect: old.face.rect,
                    contact_id: contact.clone(),
                };
                if !(old.in_ini && meta.replace_face(file, &old.face, &face)) {
                    meta.add_face(file, &face);
                }
                if old.in_ini && old.face.contact_id != *contact {
                    meta.forget_contact(&old.face.contact_id);
                }
            }
            meta.set_contact(contact, &name);
        });
        let done = written.is_ok();
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.library_changed(cx);
        done
    }

    /// Remembers something the user said a face is not.
    fn refuse(&mut self, face: ShownFace, person: Option<&str>, cx: &mut Context<Self>) {
        let path = self.library.photo(face.photo).path.clone();
        let refusal = Refusal {
            rect: face.rect,
            person: person.map(str::to_owned),
        };
        self.error = None;
        if let Err(e) = self.refused.add(&path, refusal) {
            self.error = Some(t!("error.remember_refused", error = e).into_owned());
        }
        self.library_will_change();
        self.library.set_refused(self.refused.all());
        self.library_changed(cx);
    }

    /// Picasa's X on a suggestion: the face is not that person's, and
    /// is not asked about for them again.
    pub(super) fn reject_face(&mut self, face: ShownFace, person: &str, cx: &mut Context<Self>) {
        self.refuse(face, Some(person), cx);
    }

    /// Takes a face out of the group it is shown in: it is somebody
    /// else's, and stays on its own.
    fn take_out(&mut self, face: ShownFace, cx: &mut Context<Self>) {
        self.refuse(face, None, cx);
    }

    pub(super) fn face_id(&self, face: ShownFace) -> FaceId {
        FaceId {
            photo: self.library.photo(face.photo).path.clone(),
            rect: face.rect,
        }
    }

    /// Every face under "Unnamed", in the order they are shown.
    fn unnamed_faces(&self) -> Vec<FaceId> {
        let faces = self.library.face_groups.iter().flat_map(|g| &g.faces);
        faces.map(|&face| self.face_id(face)).collect()
    }

    /// A click on a face under "Unnamed" picks it the way one on a
    /// thumbnail selects a photo.
    fn pick_face(
        &mut self,
        face: ShownFace,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Out of any field, so that Delete is about the faces.
        self.focus.focus(window, cx);
        let face = self.face_id(face);
        let modifiers = event.modifiers();
        if modifiers.shift
            && let Some(from) = &self.alike.picked_from
        {
            let faces = self.unnamed_faces();
            let place = |wanted: &FaceId| faces.iter().position(|face| face == wanted);
            if let (Some(from), Some(to)) = (place(from), place(&face)) {
                let range = faces[from.min(to)..=from.max(to)].iter().cloned();
                self.alike.picked = range.collect();
                cx.notify();
                return;
            }
        }
        if !modifiers.secondary(cx) {
            self.alike.picked.clear();
        }
        if !self.alike.picked.remove(&face) {
            self.alike.picked.insert(face.clone());
        }
        self.alike.picked_from = Some(face);
        self.unselect_photos(cx);
    }

    pub(super) fn pick_all_faces(&mut self, cx: &mut Context<Self>) {
        self.alike.picked = self.unnamed_faces().into_iter().collect();
        self.unselect_photos(cx);
    }

    /// Faces and photos are not selected together: Delete would be about
    /// both.
    fn unselect_photos(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        self.selected.clear();
        self.range_start = None;
        cx.notify();
    }

    /// A face that got a name, or is filtered out, is not kept picked
    /// where it could be ignored unseen.
    pub(super) fn release_faces(&mut self) {
        if !self.alike.picked.is_empty() {
            let shown: HashSet<FaceId> = self.unnamed_faces().into_iter().collect();
            self.alike.picked.retain(|face| shown.contains(face));
        }
    }

    pub(super) fn ignore_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let faces = self.alike.picked.iter().cloned().collect();
        Self::ignore_dialog(faces, window, cx);
    }

    /// Unlike the X of one face this asks first: they are had back only
    /// one by one, each from its own photo.
    fn ignore_dialog(faces: Vec<FaceId>, window: &mut Window, cx: &mut Context<Self>) {
        Self::ask(
            Form::new(tr!("people.ignore_title"), tr!("people.ignore_ok")),
            i18n::plural("people.ignore_question", faces.len() as u64),
            window,
            cx,
            move |view, _, cx| view.ignore_faces(&faces, cx),
        );
    }

    /// In the status bar, which is in sight however far the faces are
    /// scrolled.
    pub(super) fn render_ignore_picked(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let picked = self.alike.picked.len() as u64;
        (picked > 0 && self.screen().is_none()).then(|| {
            Button::new("ignore-picked")
                .xsmall()
                .icon(Glyph::X)
                .label(i18n::plural("people.ignore_these", picked))
                .disabled(self.busy)
                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                    view.ignore_picked(window, cx);
                }))
        })
    }

    /// Whether the people in the photos were renamed, merged or removed:
    /// what was said of their faces follows them.
    pub(super) fn remember_refused(
        &mut self,
        change: impl FnOnce(&mut state::RefusedFaces) -> std::io::Result<()>,
    ) {
        if let Err(e) = change(&mut self.refused) {
            self.error = Some(t!("error.remember_refused", error = e).into_owned());
        }
        self.library.set_refused(self.refused.all());
    }

    /// A face among those shown together: its small picture, with
    /// `corners` over it, and what a double click on it opens. Only one
    /// that is `pickable` can be picked with a click.
    fn face_tile(
        &mut self,
        id: (&'static str, usize),
        face: ShownFace,
        corners: Vec<gpui_kit::Div>,
        pickable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let size = self.thumb_size;
        let photo = self.library.photo(face.photo);
        let turns = self.library.info(face.photo).edits.rotation;
        let picture = match self.thumbs.get_face(photo, face.rect, turns, window, cx) {
            Thumb::Ready(image) => img(ImageSource::Render(image))
                .size(px(size))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            Thumb::Loading | Thumb::Failed => div().size(px(size)).into_any_element(),
        };
        let picked = pickable && self.alike.picked.contains(&self.face_id(face));
        div()
            .id(id)
            .relative()
            .size(px(size))
            .rounded(px(3.))
            .overflow_hidden()
            .bg(color(CHROME))
            .cursor_pointer()
            .child(picture)
            .children(picked.then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(3.))
                    .border_3()
                    .border_color(color(ACCENT))
                    .bg(gpui_kit::rgba(ACCENT << 8 | 0x40))
            }))
            .children(corners)
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    view.open_viewer(Key::Unnamed, face.photo, window, cx);
                } else if pickable {
                    view.pick_face(face, event, window, cx);
                }
            }))
            .test_support()
            .into_any_element()
    }

    /// A small button in a corner of a face.
    fn corner_button(
        id: (&'static str, usize),
        glyph: Glyph,
        tip: SharedString,
        run: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        div()
            .absolute()
            .top(px(2.))
            .rounded(px(3.))
            .bg(gpui_kit::rgba(0xffffffc0))
            .child(
                Button::new(id)
                    .ghost()
                    .xsmall()
                    .icon(glyph)
                    .tooltip(tip)
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        run(view, cx);
                    })),
            )
    }

    /// The people offered for a group: those what is typed could be the
    /// start of, or with nothing typed those the faces look like.
    fn offered(&self, typed: &str, faces: &[ShownFace]) -> Vec<String> {
        if !typed.trim().is_empty() {
            return self.suggestions(typed, None, &[]);
        }
        let mut names: Vec<String> = Vec::new();
        for face in faces {
            for name in self.library.candidates(face.photo, face.rect) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            if names.len() >= OFFERED {
                break;
            }
        }
        names
    }

    /// Above the faces of a group: the field that names them all, and
    /// the people they could be, each a click away.
    pub(super) fn render_group(
        &mut self,
        row: usize,
        group: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(shown) = self.library.face_groups.get(group) else {
            return div().h(px(GROUP_HEIGHT)).into_any_element();
        };
        let (key, faces) = (shown.key.clone(), shown.faces.clone());
        let input = self.group_field(&key, window, cx);
        let typed = input.read(cx).value().to_string();
        let offered = self.offered(&typed, &faces);
        let asking = typed.trim().is_empty();
        h_flex()
            .h(px(GROUP_HEIGHT))
            .w_full()
            .px(px(LIGHTBOX_PADDING))
            .pt_2()
            .gap_2()
            .child(
                div()
                    .id(("group-name", row))
                    .w(px(FIELD_WIDTH))
                    .flex_shrink_0()
                    .child(Input::new(&input).small())
                    .test_support(),
            )
            .children(
                offered
                    .into_iter()
                    .take(OFFERED)
                    .enumerate()
                    .map(|(n, name)| {
                        let key = key.clone();
                        let label = if asking {
                            SharedString::from(t!("people.is_this", name = name))
                        } else {
                            SharedString::from(name.clone())
                        };
                        Button::new(("group-offer", row * 10 + n))
                            .small()
                            .label(label)
                            .disabled(self.busy)
                            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                                view.name_group(&key, &name, window, cx);
                            }))
                    }),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(color(MUTED))
                    .child(i18n::plural("count.faces", faces.len() as u64)),
            )
            .child(
                Button::new(("group-ignore", row))
                    .ghost()
                    .small()
                    .label(i18n::plural("people.ignore_these", faces.len() as u64))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        let faces = faces.iter().map(|&face| view.face_id(face)).collect();
                        Self::ignore_dialog(faces, window, cx);
                    })),
            )
            .into_any_element()
    }

    /// Some faces of a group, each with the buttons that take it out of
    /// the group and ignore it.
    pub(super) fn render_faces(
        &mut self,
        row: usize,
        group: usize,
        faces: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cell = self.cell();
        let shown: Vec<ShownFace> = self
            .library
            .face_groups
            .get(group)
            .and_then(|group| group.faces.get(faces))
            .map_or_default(<[ShownFace]>::to_vec);
        let mut tiles = Vec::new();
        for (column, face) in shown.into_iter().enumerate() {
            let at = row * 1000 + column;
            let out = Self::corner_button(
                ("face-out", at),
                Glyph::Ungroup,
                tr!("people.take_out"),
                move |view, cx| view.take_out(face, cx),
                cx,
            );
            let ignore = Self::corner_button(
                ("face-ignore", at),
                Glyph::X,
                tr!("people.ignore_face"),
                move |view, cx| view.ignore_faces(&[view.face_id(face)], cx),
                cx,
            );
            let corners = vec![out.left(px(2.)), ignore.right(px(2.))];
            let tile = self.face_tile(("face", at), face, corners, true, window, cx);
            tiles.push(
                div()
                    .size(px(cell))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(tile),
            );
        }
        h_flex()
            .h(px(cell))
            .w_full()
            .px(px(LIGHTBOX_PADDING))
            .children(tiles)
            .into_any_element()
    }

    /// Faces that are like no other, each with a field for its name and,
    /// under it, the person it could be.
    pub(super) fn render_loners(
        &mut self,
        row: usize,
        groups: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cell = self.cell();
        let shown: Vec<(GroupKey, ShownFace)> = self
            .library
            .face_groups
            .get(groups)
            .unwrap_or_default()
            .iter()
            .filter_map(|group| {
                // Its field is the face's, not the group's: a face just
                // found is on its own before it has been compared and
                // after, under another number, and comparing everything
                // again gives every group another. What is being typed
                // for it must outlast both.
                let face = *group.faces.first()?;
                Some((GroupKey::Alone(self.face_id(face)), face))
            })
            .collect();
        let mut tiles = Vec::new();
        for (column, (key, face)) in shown.into_iter().enumerate() {
            let at = row * 1000 + column;
            let ignore = Self::corner_button(
                ("face-ignore", at),
                Glyph::X,
                tr!("people.ignore_face"),
                move |view, cx| view.ignore_faces(&[view.face_id(face)], cx),
                cx,
            );
            let corners = vec![ignore.right(px(2.))];
            let tile = self.face_tile(("face", at), face, corners, true, window, cx);
            let input = self.group_field(&key, window, cx);
            let typed = input.read(cx).value().to_string();
            let asking = typed.trim().is_empty();
            let guess = self.offered(&typed, &[face]).into_iter().next();
            let guess = guess.map(|name| {
                let label = if asking {
                    SharedString::from(t!("people.is_this", name = name))
                } else {
                    SharedString::from(name.clone())
                };
                div()
                    .id(("loner-offer", at))
                    .w(px(self.thumb_size))
                    .h(px(GUESS_HEIGHT))
                    .text_size(px(11.))
                    .text_color(color(ACCENT))
                    .truncate()
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.name_group(&key, &name, window, cx);
                    }))
                    .test_support()
            });
            tiles.push(
                v_flex()
                    .w(px(cell))
                    .h(px(cell + UNDER_FACE + GUESS_HEIGHT))
                    .items_center()
                    .gap_1()
                    .pt(px(CELL_MARGIN / 2.))
                    .child(tile)
                    .child(
                        div()
                            .id(("loner-name", at))
                            .w(px(self.thumb_size))
                            .child(Input::new(&input).xsmall())
                            .test_support(),
                    )
                    .children(guess),
            );
        }
        h_flex()
            .h(px(cell + UNDER_FACE + GUESS_HEIGHT))
            .w_full()
            .px(px(LIGHTBOX_PADDING))
            .items_start()
            .children(tiles)
            .into_any_element()
    }

    /// The faces asked about on a person's page as it is laid out, and
    /// how many there are in all.
    fn asked(&self, name: &str) -> (Vec<ShownFace>, usize) {
        let shown = self.library.asked_shown(name, self.layout.0);
        (shown.to_vec(), self.library.suggested(name).len())
    }

    /// What the button that says yes to all the faces laid out says:
    /// how many they are.
    pub(super) fn confirm_label(&self, name: &str) -> String {
        i18n::plural("people.confirm_all", self.asked(name).0.len() as u64)
    }

    /// Picasa's "Confirm All", for the faces laid out on the person's
    /// page and no other. Once more were asked for than a window shows
    /// at once, it asks first, with the number.
    pub(super) fn confirm_shown(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (faces, _) = self.asked(name);
        if faces.len() <= self.library.asked_page(self.layout.0) {
            self.confirm_faces(name, &faces, cx);
            return;
        }
        let question = i18n::plural("people.confirm_question", faces.len() as u64);
        let name = name.to_owned();
        Self::ask(
            Form::new(tr!("people.confirm_title"), tr!("people.confirm_ok")),
            question.replace("%{name}", &name),
            window,
            cx,
            move |view, _, cx| view.confirm_faces(&name, &faces, cx),
        );
    }

    /// Names these faces at once, remembering how each was, to be put
    /// back by [`MosaicApp::undo_confirm`].
    fn confirm_faces(&mut self, name: &str, faces: &[ShownFace], cx: &mut Context<Self>) {
        let before = faces.iter().filter_map(|face| {
            let known = self.library.info(face.photo).faces.iter();
            let known = known
                .into_iter()
                .find(|known| known.name.is_none() && known.face.rect == face.rect)?;
            let path = self.library.photo(face.photo).path.clone();
            Some((path, face.rect, known.in_ini.then(|| known.face.clone())))
        });
        let before: Vec<_> = before.collect();
        if !self.name_faces(faces, name, false, cx) {
            return;
        }
        // Under the name they have now, capitals and all.
        let person = self.library.person(name).unwrap_or(name).to_owned();
        self.library.set_undoable(Some(person.clone()));
        self.alike.confirmed = Some(Confirmed {
            person,
            faces: before,
        });
        self.library_will_change();
        self.library_changed(cx);
    }

    /// Takes back the last "Confirm All": each of its faces that still
    /// has that name is in the ini as it was before, or out of it, and
    /// is asked about again.
    pub(super) fn undo_confirm(&mut self, cx: &mut Context<Self>) {
        // A save in progress writes the same ini when it ends.
        if self.busy {
            return;
        }
        let Some(Confirmed { person, faces }) = self.alike.confirmed.take() else {
            return;
        };
        self.library.set_undoable(None);
        let mut was: HashMap<String, Vec<(Rect64, Option<Face>)>> = HashMap::new();
        let mut photos = Vec::new();
        for (path, rect, before) in faces {
            if let Some(id) = self.library.id_of(&path) {
                let file = self.library.photo(id).file_name.clone();
                was.entry(file).or_default().push((rect, before));
                photos.push(id);
            }
        }
        self.library_will_change();
        self.error = None;
        let written = self.library.update_photos(&photos, |meta, file, info| {
            for (rect, before) in was.get(file).into_iter().flatten() {
                let theirs = |known: &&model::FaceInfo| {
                    known.face.rect == *rect && known.name.as_deref() == Some(&*person)
                };
                let Some(now) = info.faces.iter().find(theirs) else {
                    continue;
                };
                match before {
                    Some(before) => meta.replace_face(file, &now.face, before),
                    None => meta.remove_face(file, &now.face),
                };
                meta.forget_contact(&now.face.contact_id);
            }
        });
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.library_changed(cx);
    }

    /// Above the faces that could be a person's: Picasa's question, how
    /// many of the faces are laid out, and the buttons that say yes to
    /// those, lay out more, and take the last such yes back.
    pub(super) fn render_asked(&mut self, collection: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(Key::Person(name)) = self.library.collections.get(collection).map(|c| &c.key)
        else {
            return div().h(px(ASKED_HEIGHT)).into_any_element();
        };
        let name = name.clone();
        let (shown, all) = self.asked(&name);
        let shown = shown.len();
        let count = if shown < all {
            SharedString::from(t!("people.asked_of", shown = shown, total = all))
        } else {
            SharedString::from(i18n::plural("count.faces", all as u64))
        };
        let undoable = self.library.undoable() == Some(&*name);
        let (confirmed, more) = (name.clone(), name.clone());
        h_flex()
            .id(("asked", collection))
            .h(px(ASKED_HEIGHT))
            .w_full()
            .px(px(LIGHTBOX_PADDING))
            .pt_3()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .truncate()
                    .child(SharedString::from(t!(
                        "people.suggestions_for",
                        name = name
                    ))),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(color(MUTED))
                    .child(count),
            )
            .children((shown > 0).then(|| {
                Button::new(("confirm-all", collection))
                    .small()
                    .icon(Glyph::CheckCheck)
                    .label(SharedString::from(self.confirm_label(&name)))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.confirm_shown(&confirmed, window, cx);
                    }))
            }))
            .children((shown < all).then(|| {
                Button::new(("asked-more", collection))
                    .small()
                    .label(tr!("people.show_more"))
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.library_will_change();
                        view.library.show_more_asked(&more);
                        view.library_changed(cx);
                    }))
            }))
            .children(undoable.then(|| {
                Button::new(("confirm-undo", collection))
                    .small()
                    .icon(Glyph::Undo)
                    .label(tr!("people.undo_confirm"))
                    .disabled(self.busy)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.undo_confirm(cx)))
            }))
            .test_support()
            .into_any_element()
    }

    /// Some of the faces that could be a person's, each with a button to
    /// say that it is and one to say that it is not.
    pub(super) fn render_asked_faces(
        &mut self,
        row: usize,
        collection: usize,
        faces: std::ops::Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cell = self.cell();
        let Some(Key::Person(name)) = self.library.collections.get(collection).map(|c| &c.key)
        else {
            return div().h(px(cell + UNDER_FACE)).into_any_element();
        };
        let name = name.clone();
        let shown: Vec<ShownFace> = self
            .asked(&name)
            .0
            .get(faces)
            .map_or_default(<[ShownFace]>::to_vec);
        let mut tiles = Vec::new();
        for (column, face) in shown.into_iter().enumerate() {
            let at = row * 1000 + column;
            let tile = self.face_tile(("suggestion", at), face, Vec::new(), false, window, cx);
            let (yes, no) = (name.clone(), name.clone());
            tiles.push(
                v_flex()
                    .w(px(cell))
                    .h(px(cell + UNDER_FACE))
                    .items_center()
                    .gap_1()
                    .pt(px(CELL_MARGIN / 2.))
                    .child(tile)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new(("suggestion-yes", at))
                                    .xsmall()
                                    .icon(Glyph::Check)
                                    .tooltip(tr!("people.confirm"))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                        view.name_faces(&[face], &yes, true, cx);
                                    })),
                            )
                            .child(
                                Button::new(("suggestion-no", at))
                                    .xsmall()
                                    .icon(Glyph::X)
                                    .tooltip(tr!("people.reject"))
                                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                        view.reject_face(face, &no, cx);
                                    })),
                            ),
                    ),
            );
        }
        h_flex()
            .h(px(cell + UNDER_FACE))
            .w_full()
            .px(px(LIGHTBOX_PADDING))
            .items_start()
            .children(tiles)
            .into_any_element()
    }
}
