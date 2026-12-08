//! Organising, as opposed to editing: albums, hiding, captions and tags,
//! and moving, renaming and deleting the files themselves.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use chrono::{Local, NaiveDate, SecondsFormat, TimeZone as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::v_flex;
use gpui_kit::{
    AppContext as _, Context, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Window, div, px,
};
use mosaic_library::{Metadata, files, metadata};
use picasa_format::Album;

use super::dialogs::{Form, field, note};
use super::*;

/// What a drag from the thumbnails carries: the photo it began on. If that
/// one is selected, the whole selection comes along.
#[derive(Clone)]
pub(super) struct DraggedPhotos {
    pub origin: PhotoId,
}

/// What follows the pointer during such a drag.
pub(super) struct DragPreview {
    pub count: usize,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .bg(color(ACCENT))
            .text_color(color(PANEL))
            .text_size(px(12.))
            .child(i18n::plural("count.pictures", self.count as u64))
    }
}

/// A change to what a photo says about itself.
#[derive(Clone)]
enum Embed {
    Caption(Option<String>),
    AddTags(Vec<String>),
    RemoveTag(String),
}

impl Embed {
    fn apply(&self, meta: &mut Metadata) {
        match self {
            Embed::Caption(caption) => meta.caption.clone_from(caption),
            Embed::AddTags(tags) => {
                for tag in tags {
                    if !meta.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
                        meta.tags.push(tag.clone());
                    }
                }
            }
            Embed::RemoveTag(tag) => meta.tags.retain(|t| t != tag),
        }
    }
}

/// What became of a batch of file operations.
#[derive(Default)]
struct Outcome {
    errors: Vec<String>,
    /// Where photos went, by where they were.
    moved: Vec<(PathBuf, PathBuf)>,
}

pub(super) fn file_error(path: &Path, error: &std::io::Error) -> String {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    t!("error.file", file = file, error = error).into_owned()
}

fn split_name(path: &Path) -> (PathBuf, String) {
    let dir = path.parent().unwrap_or(Path::new("")).to_owned();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    (dir, name.into_owned())
}

impl MosaicApp {
    /// The collection the selection was made in.
    pub(super) fn selection_key(&self) -> Option<Key> {
        match &self.viewer {
            Some(viewer) => Some(viewer.key.clone()),
            None => self.range_start.as_ref().map(|(key, _)| key.clone()),
        }
    }

    /// The targets in the order they are shown, which is the order a
    /// batch rename numbers them in.
    pub(super) fn ordered_targets(&self) -> Vec<PhotoId> {
        let mut targets = self.targets();
        let shown = self
            .selection_key()
            .and_then(|key| self.library.position(&key))
            .map(|collection| &self.library.collections[collection].photos);
        if let Some(shown) = shown {
            let place: HashMap<PhotoId, usize> =
                shown.iter().enumerate().map(|(i, id)| (*id, i)).collect();
            targets.sort_by_key(|id| place.get(id).copied().unwrap_or(usize::MAX));
        }
        targets
    }

    pub(super) fn target_paths(&self) -> Vec<PathBuf> {
        let targets = self.ordered_targets();
        targets
            .iter()
            .map(|&id| self.library.photo(id).path.clone())
            .collect()
    }

    fn ids_of(&self, paths: &[PathBuf]) -> Vec<PhotoId> {
        paths
            .iter()
            .filter_map(|path| self.library.id_of(path))
            .collect()
    }

    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        let key = self.selection_key().or_else(|| self.current.clone());
        if self.viewer.is_none()
            && let Some(collection) = key.and_then(|key| self.library.position(&key))
        {
            let c = &self.library.collections[collection];
            self.selected.clone_from(&c.photos);
            self.range_start = Some((c.key.clone(), 0));
            cx.notify();
        }
    }

    /// The photo the viewer should go to if the one it shows leaves.
    pub(super) fn neighbour(&self) -> Option<PathBuf> {
        let (collection, index) = self.viewer_position()?;
        let photos = &self.library.collections[collection].photos;
        let next = photos
            .get(index + 1)
            .or_else(|| photos.get(index.checked_sub(1)?))?;
        Some(self.library.photo(*next).path.clone())
    }

    /// Moves the viewer on if its photo is no longer in the collection
    /// being looked through.
    fn settle_viewer(
        &mut self,
        neighbour: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.viewer.is_none() || self.viewer_position().is_some() {
            return;
        }
        match neighbour.and_then(|path| self.library.id_of(&path)) {
            Some(id) => self.show_in_viewer(id, window, cx),
            None => self.close_viewer(window, cx),
        }
    }

    pub(super) fn new_album_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.album_dialog(None, window, cx);
    }

    /// Picasa's Album Properties, for a new album (which takes the
    /// selected photos) or an existing one.
    pub(super) fn album_dialog(
        &mut self,
        token: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing = token.and_then(|token| self.library.album(token));
        let recorded = existing.as_ref().and_then(|a| a.date.clone());
        let day = recorded.as_deref().and_then(|d| d.get(..10)).map_or_else(
            || Local::now().format("%Y-%m-%d").to_string(),
            str::to_owned,
        );
        let text = |value: Option<&String>| value.map_or("", String::as_str).to_owned();
        let name = Self::dialog_input(
            &text(existing.as_ref().and_then(|a| a.name.as_ref())),
            window,
            cx,
        );
        let date = Self::dialog_input(&day, window, cx);
        let description = Self::dialog_input(
            &text(existing.as_ref().and_then(|a| a.description.as_ref())),
            window,
            cx,
        );
        let add = if existing.is_none() {
            self.target_paths()
        } else {
            Vec::new()
        };
        let adding = (!add.is_empty()).then(|| i18n::plural("album.adding", add.len() as u64));
        let token = token.map(str::to_owned);
        let form = Form::new(tr!("album.properties"), tr!("dialog.ok")).input(&name);
        let fields = (name.clone(), date.clone(), description.clone());
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| {
                v_flex()
                    .gap_3()
                    .child(field(tr!("album.name"), Input::new(&fields.0)))
                    .child(field(tr!("album.date"), Input::new(&fields.1)))
                    .child(field(tr!("album.description"), Input::new(&fields.2)))
                    .children(adding.clone().map(note))
                    .into_any_element()
            },
            move |view, _, cx| {
                let value = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
                let name = value(&name);
                if name.is_empty() {
                    return;
                }
                let typed = value(&date);
                // A date left as it was keeps the time Picasa recorded.
                let date = if typed == day {
                    recorded.clone()
                } else {
                    typed.parse::<NaiveDate>().ok().and_then(picasa_date)
                };
                let album = Album {
                    token: token.clone().unwrap_or_else(state::new_token),
                    name: Some(name),
                    date: date
                        .or_else(|| recorded.clone())
                        .or_else(|| picasa_date(Local::now().date_naive())),
                    description: Some(value(&description)).filter(|d| !d.is_empty()),
                };
                let add = view.ids_of(&add);
                view.save_album(&album, &add, token.is_none(), cx);
            },
        );
    }

    /// The app's own list is told first, so the album is known even if
    /// none of its photos' folders can be written to.
    fn remember_album(&mut self, album: &Album) {
        if let Err(e) = self.albums.set(album) {
            self.error = Some(t!("error.remember_album", error = e).into_owned());
        }
        self.library.set_albums(self.albums.albums());
    }

    pub(super) fn save_album(
        &mut self,
        album: &Album,
        add: &[PhotoId],
        show: bool,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.library_will_change();
        self.error = None;
        self.remember_album(album);
        let folders = self.library.folders_of_album(&album.token);
        let mut written = self
            .library
            .update_folders(&folders, |meta| meta.set_album(album));
        if written.is_ok() {
            written = self.library.update_photos(add, |meta, name, _| {
                meta.set_album(album);
                meta.set_in_album(name, &album.token, true);
            });
        }
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        if show {
            self.anchor = Some(Anchor {
                key: Key::Album(album.token.clone()),
                spot: Spot::Header,
                offset: 0.,
            });
        }
        self.library_changed(cx);
    }

    pub(super) fn add_to_album(&mut self, token: &str, ids: &[PhotoId], cx: &mut Context<Self>) {
        let Some(album) = self.library.album(token) else {
            return;
        };
        self.save_album(&album, ids, false, cx);
    }

    pub(super) fn remove_from_album(
        &mut self,
        token: &str,
        ids: &[PhotoId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || ids.is_empty() {
            return;
        }
        let neighbour = self.neighbour();
        self.library_will_change();
        self.error = None;
        // Else an album whose last photo leaves would be forgotten.
        if let Some(album) = self.library.album(token) {
            self.remember_album(&album);
        }
        let written = self.library.update_photos(ids, |meta, name, _| {
            meta.set_in_album(name, token, false);
        });
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.selected.retain(|id| !ids.contains(id));
        self.library_changed(cx);
        self.settle_viewer(neighbour, window, cx);
    }

    pub(super) fn delete_album_dialog(
        &mut self,
        token: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(album) = self.library.album(token) else {
            return;
        };
        let name = album.name.unwrap_or_default();
        let token = token.to_owned();
        Self::ask(
            Form::new(tr!("album.delete"), tr!("album.delete")).danger(),
            t!("album.delete_question", name = name).into_owned(),
            window,
            cx,
            move |view, window, cx| view.delete_album(&token, window, cx),
        );
    }

    fn delete_album(&mut self, token: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self
            .viewer
            .as_ref()
            .is_some_and(|v| v.key == Key::Album(token.to_owned()))
        {
            self.close_viewer(window, cx);
        }
        self.library_will_change();
        self.error = None;
        let mut folders = self.library.folders_of_album(token);
        // Photos can be in an album no ini defines any more.
        if let Some(collection) = self.library.position(&Key::Album(token.to_owned())) {
            let members = &self.library.collections[collection].photos;
            folders.extend(members.iter().map(|id| id.folder));
        }
        folders.sort_unstable();
        folders.dedup();
        if let Err(e) = self.albums.remove(token) {
            self.error = Some(t!("error.remember_album", error = e).into_owned());
        }
        self.library.set_albums(self.albums.albums());
        let written = self
            .library
            .update_folders(&folders, |meta| meta.remove_album(token));
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.library_changed(cx);
    }

    pub(super) fn set_hidden(&mut self, hidden: bool, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.targets();
        let neighbour = self.neighbour();
        self.change_photos(&targets, cx, move |meta, name, _| {
            meta.set_hidden(name, hidden);
        });
        // What is no longer shown cannot stay selected, or open.
        if hidden && !self.settings.view.show_hidden && self.viewer.is_none() {
            self.selected.clear();
        }
        self.settle_viewer(neighbour, window, cx);
    }

    /// Puts the photo's caption in the field under the picture.
    pub(super) fn show_caption(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &self.viewer else {
            return;
        };
        let caption = self.library.info(viewer.id).caption.clone();
        let caption = caption.unwrap_or_default();
        self.caption_shown = Some((self.library.photo(viewer.id).path.clone(), caption.clone()));
        self.photo_caption
            .update(cx, |input, cx| input.set_value(caption, window, cx));
    }

    /// Writes the caption if it was edited.
    pub(super) fn commit_caption(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.photo_caption.read(cx).value().trim().to_owned();
        let Some((path, shown)) = &mut self.caption_shown else {
            return;
        };
        if typed == *shown {
            return;
        }
        shown.clone_from(&typed);
        // By path: the photo may have moved in the library, or left it,
        // since the field was filled.
        let Some(id) = self.library.id_of(path) else {
            return;
        };
        let caption = Some(typed).filter(|c| !c.is_empty());
        self.embed(&[id], Embed::Caption(caption), window, cx);
    }

    pub(super) fn add_typed_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.new_tag.read(cx).value().to_string();
        let tags: Vec<String> = typed
            .split(',')
            .map(|tag| tag.trim().to_owned())
            .filter(|tag| !tag.is_empty())
            .collect();
        let targets = self.targets();
        if tags.is_empty() || targets.is_empty() {
            return;
        }
        self.new_tag
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.embed(&targets, Embed::AddTags(tags), window, cx);
    }

    pub(super) fn remove_tag(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.targets();
        self.embed(&targets, Embed::RemoveTag(tag.to_owned()), window, cx);
    }

    /// Changes what photos say about themselves: inside the file where the
    /// format allows it, as Picasa did. Other files can only have a
    /// caption, which goes to the ini.
    fn embed(
        &mut self,
        ids: &[PhotoId],
        change: Embed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() {
            return;
        }
        if self.busy {
            // By path: the photos may be elsewhere in the library by then.
            let paths: Vec<PathBuf> = ids
                .iter()
                .map(|&id| self.library.photo(id).path.clone())
                .collect();
            self.pending.push(Box::new(move |view, window, cx| {
                let ids = view.ids_of(&paths);
                view.embed(&ids, change, window, cx);
            }));
            return;
        }
        self.error = None;
        let (inside, outside): (Vec<PhotoId>, Vec<PhotoId>) = ids
            .iter()
            .partition(|&&id| metadata::can_embed(&self.library.photo(id).path));
        if !outside.is_empty() {
            match &change {
                Embed::Caption(caption) => {
                    let caption = caption.clone();
                    self.change_photos(&outside, cx, move |meta, name, _| {
                        meta.set_caption(name, caption.as_deref());
                    });
                }
                Embed::AddTags(_) | Embed::RemoveTag(_) => {
                    let n = outside.len() as u64;
                    self.error = Some(i18n::plural("error.tags_unsupported", n));
                }
            }
        }
        if inside.is_empty() {
            return;
        }
        // What is known of each file now; a file not read yet is read
        // first, so that a new tag does not replace the ones it has.
        let files: Vec<(PathBuf, Option<Metadata>)> = inside
            .iter()
            .map(|&id| {
                let photo = self.library.photo(id);
                (photo.path.clone(), photo.embedded.clone())
            })
            .collect();
        self.busy = true;
        self.busy_with = WORKING;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let written = cx
                .background_spawn(async move {
                    let mut done = Vec::new();
                    let mut errors = Vec::new();
                    for (path, known) in files {
                        let mut meta = match known.map_or_else(|| metadata::read(&path), Ok) {
                            Ok(meta) => meta,
                            Err(e) => {
                                errors.push(file_error(&path, &e));
                                continue;
                            }
                        };
                        change.apply(&mut meta);
                        match metadata::write(&path, meta.caption.as_deref(), &meta.tags) {
                            Ok(()) => done.push((path, meta)),
                            Err(e) => errors.push(file_error(&path, &e)),
                        }
                    }
                    (done, errors)
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                let (done, errors) = written;
                view.library_will_change();
                for (path, meta) in done {
                    view.library.photo_rewritten(&path, meta);
                }
                if let Some(error) = errors.into_iter().next() {
                    view.error = Some(error);
                }
                view.library_changed(cx);
                view.end_busy(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Runs file operations off the UI thread, then reads the folders
    /// they touched again.
    fn run_files(
        &mut self,
        dirs: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Outcome + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.commit_caption(window, cx);
        if self.busy {
            // The caption is being written into a file this may be about
            // to move or delete: one after the other.
            self.pending.push(Box::new(move |view, window, cx| {
                view.run_files(dirs, window, cx, work);
            }));
            return;
        }
        self.busy = true;
        self.busy_with = WORKING;
        self.error = None;
        let neighbour = self.neighbour();
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let outcome = cx.background_spawn(async move { work() }).await;
            view.update_in(cx, |view, window, cx| {
                // What was found in a photo, and what of it was ignored,
                // is as true of it under another name.
                for (from, to) in &outcome.moved {
                    view.library.found_moved(from, to);
                }
                if let Err(e) = view.ignored.moved(&outcome.moved) {
                    view.error = Some(t!("error.remember_ignored", error = e).into_owned());
                }
                view.library.set_ignored(view.ignored.all());
                if let Err(e) = view.refused.moved(&outcome.moved) {
                    view.error = Some(t!("error.remember_refused", error = e).into_owned());
                }
                view.library.set_refused(view.refused.all());
                view.moved = outcome.moved.into_iter().collect();
                view.viewer_fallback.clone_from(&neighbour);
                for dir in &dirs {
                    view.library.note_written(dir);
                }
                view.rescan_now(&dirs, window, cx);
                view.moved.clear();
                view.viewer_fallback = None;
                view.settle_viewer(neighbour, window, cx);
                view.error = outcome.errors.into_iter().next();
                cx.notify();
                view.end_busy(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Picasa's rename box: one name, which several photos share with a
    /// number each, and optionally the date and the size in pixels.
    pub(super) fn rename_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.target_paths();
        let Some(first) = paths.first() else {
            return;
        };
        let stem = first.file_stem().unwrap_or_default().to_string_lossy();
        let name = Self::dialog_input(&stem, window, cx);
        let many = paths.len() > 1;
        let with_date = Rc::new(Cell::new(false));
        let with_size = Rc::new(Cell::new(false));
        let title = if many {
            tr!("rename.title_many")
        } else {
            tr!("rename.title")
        };
        let form = Form::new(title, tr!("rename.ok")).input(&name);
        let option = |id: &'static str, label: SharedString, state: &Rc<Cell<bool>>| {
            let state = state.clone();
            Checkbox::new(id)
                .label(label)
                .checked(state.get())
                .on_click(move |checked, window, _| {
                    state.set(*checked);
                    window.refresh();
                })
        };
        let body = {
            let (name, with_date, with_size) = (name.clone(), with_date.clone(), with_size.clone());
            move |_: &mut Window, _: &mut App| {
                v_flex()
                    .gap_3()
                    .child(field(tr!("rename.name"), Input::new(&name)))
                    .children(many.then(|| note(tr!("rename.many_hint"))))
                    .child(option("rename-date", tr!("rename.date"), &with_date))
                    .child(option("rename-size", tr!("rename.size"), &with_size))
                    .into_any_element()
            }
        };
        Self::open_form(form, window, cx, body, move |view, window, cx| {
            let base = name.read(cx).value().trim().to_owned();
            view.rename(&paths, &base, with_date.get(), with_size.get(), window, cx);
        });
    }

    pub(super) fn rename(
        &mut self,
        paths: &[PathBuf],
        base: &str,
        with_date: bool,
        with_size: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if base.is_empty() || base.starts_with('.') || base.contains(['/', '\\']) {
            self.error = Some(t!("error.bad_name", name = base).into_owned());
            cx.notify();
            return;
        }
        // The date is the one the library sorts by: when it was taken.
        let plan: Vec<(PathBuf, Option<String>)> = paths
            .iter()
            .map(|path| {
                let date = self
                    .library
                    .id_of(path)
                    .filter(|_| with_date)
                    .map(|id| self.library.info(id).date.format("%Y-%m-%d").to_string());
                (path.clone(), date)
            })
            .collect();
        let mut dirs: Vec<PathBuf> = paths.iter().map(|p| split_name(p).0).collect();
        dirs.sort();
        dirs.dedup();
        let base = base.to_owned();
        self.run_files(dirs, window, cx, move || {
            let mut outcome = Outcome::default();
            for (index, (path, date)) in plan.into_iter().enumerate() {
                let (dir, old) = split_name(&path);
                let mut extras: Vec<String> = date.into_iter().collect();
                if with_size
                    && let Some((width, height)) = mosaic_library::render::dimensions(&path)
                {
                    extras.push(format!("{width}x{height}"));
                }
                let extension = path.extension().unwrap_or_default().to_string_lossy();
                let new = files::batch_name(&base, &extras, index, &extension);
                match files::rename(&dir, &old, &new) {
                    Ok(()) => outcome.moved.push((path, dir.join(new))),
                    Err(e) => outcome.errors.push(file_error(&path, &e)),
                }
            }
            outcome
        });
    }

    /// The Delete key: out of the album when looking at an album, as in
    /// Picasa, and off the disk anywhere else.
    pub(super) fn delete_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Where something is being made, Delete is about that.
        if self.screen().is_some() {
            self.delete_from_screen(window, cx);
            return;
        }
        if let Some(Key::Album(token)) = self.selection_key() {
            let targets = self.targets();
            self.remove_from_album(&token, &targets, window, cx);
        } else {
            self.delete_dialog(window, cx);
        }
    }

    pub(super) fn delete_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.target_paths();
        if paths.is_empty() {
            return;
        }
        Self::ask(
            Form::new(tr!("delete.title"), tr!("menu.delete")).danger(),
            i18n::plural("delete.question", paths.len() as u64),
            window,
            cx,
            move |view, window, cx| view.delete(&paths, window, cx),
        );
    }

    pub(super) fn delete(
        &mut self,
        paths: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = paths.to_vec();
        let mut dirs: Vec<PathBuf> = paths.iter().map(|p| split_name(p).0).collect();
        dirs.sort();
        dirs.dedup();
        self.run_files(dirs, window, cx, move || {
            let mut outcome = Outcome::default();
            for path in paths {
                let (dir, name) = split_name(&path);
                if let Err(e) = files::delete(&dir, &name) {
                    outcome.errors.push(file_error(&path, &e));
                }
            }
            outcome
        });
    }

    /// Asks first, as Picasa does: dragging onto a folder moves files.
    pub(super) fn move_dialog(
        &mut self,
        ids: &[PhotoId],
        to: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths: Vec<PathBuf> = ids
            .iter()
            .map(|&id| self.library.photo(id).path.clone())
            .filter(|path| path.parent() != Some(to))
            .collect();
        if paths.is_empty() {
            return;
        }
        let folder = self.library.folder_index(to).map_or_else(
            || to.display().to_string(),
            |i| self.library.folders[i].display_name(),
        );
        let question =
            i18n::plural("move.question", paths.len() as u64).replace("%{folder}", &folder);
        let to = to.to_owned();
        Self::ask(
            Form::new(tr!("move.title"), tr!("move.ok")),
            question,
            window,
            cx,
            move |view, window, cx| view.move_photos(&paths, &to, window, cx),
        );
    }

    /// Picasa's Move to New Folder: the new folder is made beside the one
    /// the photos are in, or inside it if that one is a folder the library
    /// starts from, since beside it would be outside the library.
    pub(super) fn move_to_new_folder_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = self.target_paths();
        let Some(folder) = paths.first().and_then(|path| path.parent()) else {
            return;
        };
        let top = self.roots.iter().any(|root| root.path == folder);
        let parent = match folder.parent() {
            Some(parent) if !top => parent.to_owned(),
            _ => folder.to_owned(),
        };
        let name = Self::dialog_input("", window, cx);
        let form = Form::new(tr!("move.new_folder"), tr!("move.ok")).input(&name);
        let input = name.clone();
        let place = SharedString::from(t!("move.new_folder_in", folder = parent.display()));
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| {
                v_flex()
                    .gap_3()
                    .child(field(tr!("move.folder_name"), Input::new(&input)))
                    .child(note(place.clone()))
                    .into_any_element()
            },
            move |view, window, cx| {
                let typed = name.read(cx).value().trim().to_owned();
                if typed.is_empty() || typed.starts_with('.') || typed.contains(['/', '\\']) {
                    view.error = Some(t!("error.bad_name", name = typed).into_owned());
                    cx.notify();
                    return;
                }
                view.move_photos(&paths, &parent.join(typed), window, cx);
            },
        );
    }

    pub(super) fn move_photos(
        &mut self,
        paths: &[PathBuf],
        to: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = paths.to_vec();
        let mut dirs: Vec<PathBuf> = paths.iter().map(|p| split_name(p).0).collect();
        dirs.push(to.to_owned());
        dirs.sort();
        dirs.dedup();
        let to = to.to_owned();
        self.run_files(dirs, window, cx, move || {
            let mut outcome = Outcome::default();
            for path in paths {
                let (dir, name) = split_name(&path);
                match files::move_to(&dir, &name, &to) {
                    Ok(()) => outcome.moved.push((path, to.join(name))),
                    Err(e) => outcome.errors.push(file_error(&path, &e)),
                }
            }
            outcome
        });
    }

    /// Photos let go of over an entry of the list on the left.
    pub(super) fn drop_photos(
        &mut self,
        dragged: &DraggedPhotos,
        collection: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = if self.selected.contains(&dragged.origin) {
            self.selected.clone()
        } else {
            vec![dragged.origin]
        };
        let Some(c) = self.library.collections.get(collection) else {
            return;
        };
        match c.key.clone() {
            Key::Starred => {
                self.change_photos(&ids, cx, |meta, name, _| meta.set_starred(name, true));
            }
            Key::Album(token) => self.add_to_album(&token, &ids, cx),
            Key::Folder(path) => self.move_dialog(&ids, &path, window, cx),
            Key::Person(_) | Key::Unnamed => {}
        }
    }
}

/// A day as Picasa writes an album's date: with a time and the offset
/// from UTC, here noon so that no time zone turns it into another day.
pub(super) fn picasa_date(day: NaiveDate) -> Option<String> {
    let noon = Local
        .from_local_datetime(&day.and_hms_opt(12, 0, 0)?)
        .single()?;
    Some(noon.to_rfc3339_opts(SecondsFormat::Secs, false))
}
