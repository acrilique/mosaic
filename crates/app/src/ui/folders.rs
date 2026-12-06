//! Picasa's Folder Manager: the disk's folders on the left, each to be
//! scanned once, watched always or left out, and the watched ones listed
//! on the right.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div, px,
};

use super::dialogs::Form;
use super::*;

const ROW: f32 = 22.;

pub(super) struct FolderManager {
    /// The choices as they will be if the dialog is confirmed.
    pub roots: Vec<Root>,
    tops: Vec<PathBuf>,
    open: HashSet<PathBuf>,
    selected: Option<PathBuf>,
    /// The directories inside each one opened so far.
    children: HashMap<PathBuf, Vec<PathBuf>>,
    scroll: gpui_kit::ScrollHandle,
    /// The selected folder has yet to be brought into view.
    reveal: bool,
}

/// The directories inside `dir` that could hold photos.
fn subdirectories(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort_by_key(|path| path.to_string_lossy().to_lowercase());
    found
}

impl FolderManager {
    pub fn new(roots: Vec<Root>) -> Self {
        // The home folder, the top of the disk, and whatever the library
        // already has that is under neither.
        let mut tops: Vec<PathBuf> = dirs::home_dir().into_iter().collect();
        tops.extend(Path::new("/").is_dir().then(|| PathBuf::from("/")));
        let mut manager = FolderManager {
            roots,
            tops,
            open: HashSet::new(),
            selected: None,
            children: HashMap::new(),
            scroll: gpui_kit::ScrollHandle::new(),
            reveal: true,
        };
        // Open down to each folder that has a choice, so it can be seen.
        for root in manager.roots.clone() {
            let top = manager.tops.iter().find(|top| root.path.starts_with(top));
            let Some(top) = top.cloned() else {
                manager.tops.push(root.path);
                continue;
            };
            let above: Vec<PathBuf> = root
                .path
                .ancestors()
                .skip(1)
                .take_while(|dir| dir.starts_with(&top))
                .map(Path::to_owned)
                .collect();
            for dir in above {
                manager.set_open(&dir, true);
            }
        }
        // Start on a folder of the library, so that the choices on the
        // right say something.
        manager.selected = manager.roots.first().map(|root| root.path.clone());
        manager
    }

    fn set_open(&mut self, dir: &Path, open: bool) {
        if open {
            self.children
                .entry(dir.to_owned())
                .or_insert_with(|| subdirectories(dir));
            self.open.insert(dir.to_owned());
        } else {
            self.open.remove(dir);
        }
    }

    pub fn select(&mut self, dir: &Path) {
        self.selected = Some(dir.to_owned());
    }

    pub fn choose(&mut self, mode: Option<Mode>) {
        if let Some(dir) = &self.selected {
            state::set_mode(&mut self.roots, dir, mode);
        }
    }

    /// The rows now in view: each directory with how deep it is.
    fn rows(&self) -> Vec<(PathBuf, usize)> {
        let mut rows = Vec::new();
        let mut waiting: Vec<(PathBuf, usize)> =
            self.tops.iter().rev().map(|top| (top.clone(), 0)).collect();
        while let Some((dir, depth)) = waiting.pop() {
            if self.open.contains(&dir)
                && let Some(children) = self.children.get(&dir)
            {
                waiting.extend(children.iter().rev().map(|c| (c.clone(), depth + 1)));
            }
            rows.push((dir, depth));
        }
        rows
    }

    fn render_row(
        &self,
        index: usize,
        dir: &Path,
        depth: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.open.contains(dir);
        let selected = self.selected.as_deref() == Some(dir);
        let name = match dir.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => dir.display().to_string(),
        };
        // The same three marks as Picasa: an eye, a tick and a cross.
        let (mark, tone) = match state::mode_of(&self.roots, dir) {
            Some(Mode::Always) => (Glyph::Eye, ACCENT),
            Some(Mode::Once) => (Glyph::Check, ACCENT),
            Some(Mode::Excluded) => (Glyph::X, ERROR),
            None => (Glyph::Folder, MUTED),
        };
        let (toggled, picked) = (dir.to_owned(), dir.to_owned());
        h_flex()
            .id(("manager-row", index))
            .h(px(ROW))
            .pl(px(4. + 14. * depth as f32))
            .pr_2()
            .gap_1()
            .cursor_pointer()
            .when(selected, |row| {
                row.bg(color(ACCENT)).text_color(color(PANEL))
            })
            .when(!selected, |row| row.hover(|row| row.bg(color(LIGHTBOX))))
            .child(
                div()
                    .id(("manager-toggle", index))
                    .child(
                        Icon::new(if open {
                            Glyph::ChevronDown
                        } else {
                            Glyph::ChevronRight
                        })
                        .small(),
                    )
                    .on_click(cx.listener(move |manager, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        manager.set_open(&toggled, !open);
                        cx.notify();
                    })),
            )
            .child(
                Icon::new(mark)
                    .small()
                    .text_color(color(if selected { PANEL } else { tone })),
            )
            .child(div().truncate().child(SharedString::from(name)))
            .on_click(cx.listener(move |manager, _: &ClickEvent, _, cx| {
                manager.select(&picked);
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }

    /// Picasa's three choices, with the one marked that `mode` is: the
    /// selected folder's, if one is `selected`.
    fn render_choices(
        selected: bool,
        chosen: Option<Mode>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        [
            (
                "manager-once",
                tr!("manager.once"),
                Some(Mode::Once),
                Glyph::Check,
            ),
            ("manager-remove", tr!("manager.remove"), None, Glyph::X),
            (
                "manager-always",
                tr!("manager.always"),
                Some(Mode::Always),
                Glyph::Eye,
            ),
        ]
        .into_iter()
        .map(|(id, label, mode, glyph)| {
            // Left out is how a folder outside the library is, too.
            let shown = selected
                && match mode {
                    Some(mode) => chosen == Some(mode),
                    None => matches!(chosen, None | Some(Mode::Excluded)),
                };
            h_flex()
                .gap_2()
                .child(
                    Radio::new(id)
                        .label(label)
                        .checked(shown)
                        .disabled(!selected)
                        .on_click(cx.listener(move |manager, _: &bool, _, cx| {
                            manager.choose(mode);
                            cx.notify();
                        })),
                )
                .child(Icon::new(glyph).small().text_color(color(MUTED)))
                .into_any_element()
        })
        .collect()
    }
}

impl Render for FolderManager {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows();
        if std::mem::take(&mut self.reveal)
            && let Some(at) = rows
                .iter()
                .position(|(dir, _)| Some(dir) == self.selected.as_ref())
        {
            self.scroll.scroll_to_item(at);
        }
        let chosen = self
            .selected
            .as_deref()
            .and_then(|dir| state::mode_of(&self.roots, dir));
        let choices = Self::render_choices(self.selected.is_some(), chosen, cx);
        let tree: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(index, (dir, depth))| self.render_row(index, dir, *depth, cx))
            .collect();
        let watched = state::with_mode(&self.roots, Mode::Always);
        h_flex()
            .h(px(380.))
            .gap_3()
            .items_stretch()
            .text_size(px(13.))
            .child(
                v_flex()
                    .id("manager-tree")
                    .w(px(330.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .bg(color(PANEL))
                    .border_1()
                    .border_color(color(BORDER))
                    .children(tree),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().truncate().font_weight(FontWeight::BOLD).child(
                        SharedString::from(self.selected.as_ref().map_or_else(
                            || t!("manager.pick").into_owned(),
                            |dir| dir.display().to_string(),
                        )),
                    ))
                    .children(choices)
                    .child(
                        div()
                            .mt_3()
                            .font_weight(FontWeight::BOLD)
                            .text_color(color(MUTED))
                            .child(tr!("manager.watched")),
                    )
                    .child(
                        v_flex()
                            .id("manager-watched")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_1()
                            .bg(color(PANEL))
                            .border_1()
                            .border_color(color(BORDER))
                            .text_size(px(12.))
                            .children(watched.into_iter().map(|dir| {
                                div()
                                    .truncate()
                                    .child(SharedString::from(dir.display().to_string()))
                            })),
                    ),
            )
    }
}

impl MosaicApp {
    pub(super) fn folder_manager_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let manager = cx.new(|_| FolderManager::new(self.roots.clone()));
        self.folder_manager = Some(manager.downgrade());
        let mut form = Form::new(tr!("manager.title"), tr!("dialog.ok"));
        form.width = 680.;
        let shown = manager.clone();
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| shown.clone().into_any_element(),
            move |view, window, cx| {
                let roots = manager.read(cx).roots.clone();
                view.set_roots(roots, window, cx);
            },
        );
    }

    /// Picasa's Remove from Picasa: the folder's photos stay on the disk
    /// and leave the library.
    pub(super) fn remove_folder_dialog(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.library.folder_index(path).map_or_else(
            || path.display().to_string(),
            |i| self.library.folders[i].display_name(),
        );
        let path = path.to_owned();
        Self::ask(
            Form::new(tr!("manager.remove"), tr!("manager.remove_ok")),
            t!("manager.remove_question", folder = name).into_owned(),
            window,
            cx,
            move |view, window, cx| {
                let mut roots = view.roots.clone();
                state::set_mode(&mut roots, &path, None);
                view.set_roots(roots, window, cx);
            },
        );
    }
}
