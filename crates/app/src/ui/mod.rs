//! Laid out like Picasa's library window, which is what its users know.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "layout arithmetic on pixel sizes, which are small and never negative"
)]
#![expect(clippy::unreadable_literal, reason = "colours read best as RRGGBB")]

mod bottom;
mod edit;
mod library;
mod panel;
#[cfg(test)]
mod tests;
mod viewer;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{Theme, ThemeMode, VirtualListScrollHandle, v_flex};
use gpui_kit::{
    App, AppContext as _, Bounds, ClickEvent, Context, Entity, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, PathPromptOptions,
    Pixels, Render, RenderImage, Rgba, Size, Styled as _, Subscription, Task,
    UniformListScrollHandle, Window, WindowBounds, WindowOptions, actions, point, px, rgb, size,
};

use mosaic_library::Metadata;
use rust_i18n::t;

use crate::i18n::{self, tr};
use crate::images::{self, ThumbStore};
use crate::model::{self, Filter, Key, Library, PhotoId, Row, SidebarRow};

actions!(
    mosaic,
    [
        Back,
        Previous,
        Next,
        OpenSelected,
        ToggleStar,
        RotateClockwise,
        RotateCounterClockwise,
        Undo,
        Redo,
        Save
    ]
);

// Picasa's palette, approximately: blue-grey chrome, white lists, blue selection.
const CHROME: u32 = 0xdfe3e8;
const CHROME_DARK: u32 = 0xc9ced6;
const STATUS: u32 = 0xc3cfdf;
const BORDER: u32 = 0xa4acb8;
const PANEL: u32 = 0xffffff;
const LIGHTBOX: u32 = 0xf2f3f5;
const VIEWER: u32 = 0xb4b8be;
const ACCENT: u32 = 0x3b73c8;
const TEXT: u32 = 0x1f2328;
const MUTED: u32 = 0x626b78;
const STAR: u32 = 0xf2a900;
const ERROR: u32 = 0xa61b1b;

const MENU_HEIGHT: f32 = 28.;
const TOOLBAR_HEIGHT: f32 = 44.;
const STATUS_HEIGHT: f32 = 24.;
const TRAY_HEIGHT: f32 = 68.;
const SIDEBAR_WIDTH: f32 = 236.;
const SCROLLBAR_WIDTH: f32 = 14.;
const LIGHTBOX_PADDING: f32 = 14.;
const HEADER_HEIGHT: f32 = 66.;
/// Space around each thumbnail inside its cell.
const CELL_MARGIN: f32 = 16.;
const THUMB_MIN: f32 = 64.;
const THUMB_MAX: f32 = 240.;
const THUMB_DEFAULT: f32 = 128.;

fn color(hex: u32) -> Rgba {
    rgb(hex)
}

struct Viewer {
    /// The collection it was opened from, which Previous and Next walk.
    key: Key,
    id: PhotoId,
    image: Option<Arc<RenderImage>>,
    pixels: Option<(u32, u32)>,
    meta: Metadata,
    failed: bool,
    /// Held so that dropping or replacing it abandons the load.
    task: Option<Task<()>>,
    /// The photo as it is on disk, shrunk to screen size; every change to
    /// the edits is drawn from it.
    working: Option<Arc<mosaic_library::Working>>,
    render_task: Option<Task<()>>,
    tab: edit::Tab,
    tool: Option<edit::Tool>,
    /// A tuning edit being dragged: shown, but not yet in the ini.
    pending: Option<picasa_format::Filter>,
    /// The tuning edit made during this visit to the tab, and the length
    /// of the edit list with it at the end.
    session: Option<(&'static str, usize)>,
    /// The colour picked as neutral during this visit.
    neutral: Option<[u8; 3]>,
    /// The effect buttons' pictures, and what they were drawn for.
    previews: Vec<Arc<RenderImage>>,
    previews_for: Option<(PhotoId, String)>,
    previews_task: Option<Task<()>>,
    /// Where the picture was last drawn in the window.
    bounds: Rc<std::cell::Cell<Bounds<Pixels>>>,
}

/// Remembers what was at the top of the thumbnail view, so it can be put
/// back there after the rows change (resize, zoom, filter, starring).
struct Anchor {
    key: Key,
    /// `None` for the collection's header, else a photo index within it.
    photo: Option<usize>,
    offset: f32,
}

pub struct MosaicApp {
    focus: FocusHandle,
    roots: Vec<PathBuf>,
    /// Where `roots` is saved; `None` when they came from the command line.
    roots_file: Option<PathBuf>,
    picasa_dirs: Vec<PathBuf>,
    library: Library,
    loading: bool,
    collapsed: [bool; 3],
    pub(crate) thumbs: ThumbStore,
    thumb_size: f32,
    slider: Entity<SliderState>,
    search: Entity<InputState>,
    /// The edit panel's sliders, in the order of [`edit::Knob::ALL`].
    knobs: Vec<Entity<SliderState>>,
    /// The Text tool's input.
    caption: Entity<InputState>,
    /// What Copy All Effects took.
    copied: Vec<picasa_format::Filter>,
    /// Photos are being saved or reverted.
    busy: bool,

    /// Bumped whenever `library.collections` changes.
    generation: u64,
    /// What `rows` was built for: columns, thumbnail size, generation.
    layout: (usize, u32, u64),
    rows: Vec<Row>,
    row_sizes: Rc<Vec<Size<Pixels>>>,
    row_tops: Vec<f32>,
    anchor: Option<Anchor>,
    scroll: VirtualListScrollHandle,
    sidebar_rows: Vec<SidebarRow>,
    sidebar_scroll: UniformListScrollHandle,
    /// Collection highlighted in the list: the one at the top of the
    /// thumbnail view when last drawn, or the picked one.
    current: Option<Key>,
    /// A collection picked from the list and the scroll position that gave.
    /// It stays highlighted until the view is scrolled, even when it is too
    /// near the end to reach the top.
    picked: Option<(Key, f32)>,

    selected: Vec<PhotoId>,
    range_start: Option<(Key, usize)>,
    viewer: Option<Viewer>,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

pub struct Config {
    pub roots: Vec<PathBuf>,
    /// Where `roots` is saved; `None` when they came from the command line.
    pub roots_file: Option<PathBuf>,
    pub cache_dir: PathBuf,
    /// Picasa's own data folders, for the current names of people.
    pub picasa_dirs: Vec<PathBuf>,
}

pub fn run(config: Config) {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1280.), px(800.)),
                    cx,
                ))),
                titlebar: Some(gpui_kit::TitlebarOptions {
                    title: Some("Mosaic".into()),
                    ..Default::default()
                }),
                app_id: Some("mosaic".to_owned()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| MosaicApp::new(config, window, cx))
            })
            .expect("open the window");

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}

/// Theme and keys, shared by the app and its tests.
pub fn init(cx: &mut App) {
    Theme::change(ThemeMode::Light, None, cx);
    Theme::update(cx, |theme| {
        let accent: Hsla = color(ACCENT).into();
        theme.primary = accent;
        theme.ring = accent;
        theme.slider_bar = accent;
        theme.slider_thumb = color(PANEL).into();
    });
    cx.bind_keys([
        KeyBinding::new("escape", Back, Some("Mosaic")),
        KeyBinding::new("left", Previous, Some("Mosaic")),
        KeyBinding::new("right", Next, Some("Mosaic")),
        KeyBinding::new("enter", OpenSelected, Some("Mosaic")),
        KeyBinding::new("ctrl-8", ToggleStar, Some("Mosaic")),
        KeyBinding::new("ctrl-right", RotateClockwise, Some("Mosaic")),
        KeyBinding::new("ctrl-left", RotateCounterClockwise, Some("Mosaic")),
        KeyBinding::new("ctrl-z", Undo, Some("Mosaic")),
        KeyBinding::new("ctrl-y", Redo, Some("Mosaic")),
        KeyBinding::new("ctrl-s", Save, Some("Mosaic")),
    ]);
}

impl MosaicApp {
    pub fn new(config: Config, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("toolbar.search")));
        let slider = cx.new(|_| {
            SliderState::new()
                .min(THUMB_MIN)
                .max(THUMB_MAX)
                .step(4.)
                .default_value(THUMB_DEFAULT)
        });
        let caption = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("text.placeholder")));
        let knobs: Vec<Entity<SliderState>> = edit::Knob::ALL
            .iter()
            .map(|knob| {
                let (min, max) = knob.range();
                cx.new(|_| {
                    SliderState::new()
                        .min(min)
                        .max(max)
                        .step((max - min) / 200.)
                        .default_value(min.max(0.))
                })
            })
            .collect();
        let mut subscriptions = vec![
            cx.subscribe(&search, |view, search, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = search.read(cx).value().to_string();
                    view.change_filter(cx, |filter| filter.query = query);
                }
            }),
            cx.subscribe(&slider, |view, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                view.thumb_size = value.end();
                cx.notify();
            }),
            cx.subscribe_in(
                &caption,
                window,
                |view, caption, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let text = caption.read(cx).value().to_string();
                        view.change_tool(window, cx, |tool| {
                            if let edit::Tool::Text { block, .. } = tool {
                                block.text = text;
                            }
                        });
                    }
                },
            ),
        ];
        for (knob, state) in edit::Knob::ALL.into_iter().zip(&knobs) {
            subscriptions.push(cx.subscribe_in(
                state,
                window,
                move |view, _, event: &SliderEvent, window, cx| {
                    let (value, released) = match event {
                        SliderEvent::Change(value) => (value.end(), false),
                        SliderEvent::Release(value) => (value.end(), true),
                    };
                    view.on_knob(knob, value, released, window, cx);
                },
            ));
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        let mut view = MosaicApp {
            focus,
            roots: config.roots,
            roots_file: config.roots_file,
            picasa_dirs: config.picasa_dirs,
            library: Library::default(),
            loading: false,
            collapsed: [false; 3],
            thumbs: ThumbStore::new(config.cache_dir),
            thumb_size: THUMB_DEFAULT,
            slider,
            search,
            knobs,
            caption,
            copied: Vec::new(),
            busy: false,
            generation: 0,
            layout: (0, 0, u64::MAX),
            rows: Vec::new(),
            row_sizes: Rc::new(Vec::new()),
            row_tops: Vec::new(),
            anchor: None,
            scroll: VirtualListScrollHandle::new(),
            sidebar_rows: Vec::new(),
            sidebar_scroll: UniformListScrollHandle::new(),
            current: None,
            picked: None,
            selected: Vec::new(),
            range_start: None,
            viewer: None,
            error: None,
            _subscriptions: subscriptions,
        };
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let roots = self.roots.clone();
        let picasa_dirs = self.picasa_dirs.clone();
        let filter = self.library.filter().clone();
        self.loading = true;
        cx.notify();
        cx.spawn(async move |view, cx| {
            let library = cx
                .background_spawn(async move {
                    let mut library = model::load(&roots, &picasa_dirs);
                    library.set_filter(filter);
                    library
                })
                .await;
            view.update(cx, |view, cx| {
                // Photo positions belong to the old scan.
                view.selected.clear();
                view.range_start = None;
                view.viewer = None;
                view.library = library;
                view.loading = false;
                // Open on the folders, as Picasa does, not on the albums above
                // them. Applied when the rows are next laid out.
                view.anchor = view
                    .library
                    .collections
                    .iter()
                    .find(|c| c.kind == model::Kind::Folder)
                    .map(|c| Anchor {
                        key: c.key.clone(),
                        photo: None,
                        offset: 0.,
                    });
                view.library_changed(cx);
            })
            .ok();
        })
        .detach();
    }

    fn add_folder(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some(tr!("dialog.add_folder")),
        });
        cx.spawn_in(window, async move |view, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            view.update(cx, |view, cx| {
                for path in paths {
                    if !view.roots.contains(&path) {
                        view.roots.push(path);
                    }
                }
                if let Some(file) = &view.roots_file
                    && let Err(e) = model::save_roots(file, &view.roots)
                {
                    view.error = Some(t!("error.remember_folder", error = e).into_owned());
                }
                view.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    fn cell(&self) -> f32 {
        self.thumb_size + CELL_MARGIN
    }

    fn ensure_layout(&mut self, width: f32) {
        let columns = (((width - 2. * LIGHTBOX_PADDING) / self.cell()).floor() as usize).max(1);
        let layout = (columns, self.thumb_size as u32, self.generation);
        if layout == self.layout {
            return;
        }
        if self.anchor.is_none() {
            self.anchor = self.capture_anchor();
        }
        self.layout = layout;
        self.rows = self.library.lightbox_rows(columns);
        let mut top = 0.;
        self.row_tops.clear();
        let mut sizes = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            let height = match row {
                Row::Header(_) => HEADER_HEIGHT,
                Row::Thumbs { .. } => self.cell(),
            };
            self.row_tops.push(top);
            sizes.push(size(px(width), px(height)));
            top += height;
        }
        self.row_sizes = Rc::new(sizes);

        if let Some(anchor) = self.anchor.take()
            && let Some(collection) = self.library.position(&anchor.key)
        {
            let row = self.rows.iter().position(|row| match (*row, anchor.photo) {
                (Row::Header(c), None) => c == collection,
                (
                    Row::Thumbs {
                        collection: c,
                        start,
                        end,
                    },
                    Some(photo),
                ) => c == collection && (start..end).contains(&photo),
                _ => false,
            });
            if let Some(row) = row {
                let y = self.row_tops[row] + anchor.offset.min(self.cell() - 1.);
                self.scroll.base_handle().set_offset(point(px(0.), px(-y)));
            }
        }
    }

    fn top_row(&self) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        let y = -f32::from(self.scroll.base_handle().offset().y);
        Some(
            self.row_tops
                .partition_point(|&top| top <= y)
                .saturating_sub(1),
        )
    }

    fn capture_anchor(&self) -> Option<Anchor> {
        let row = self.top_row()?;
        let y = -f32::from(self.scroll.base_handle().offset().y);
        let key = self
            .library
            .collections
            .get(self.rows[row].collection())?
            .key
            .clone();
        let photo = match self.rows[row] {
            Row::Header(_) => None,
            Row::Thumbs { start, .. } => Some(start),
        };
        Some(Anchor {
            key,
            photo,
            offset: (y - self.row_tops[row]).max(0.),
        })
    }

    /// Call before changing the library, so the view can stay where it was.
    fn library_will_change(&mut self) {
        if self.anchor.is_none() {
            self.anchor = self.capture_anchor();
        }
    }

    fn library_changed(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        cx.notify();
    }

    fn change_filter(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Filter)) {
        let mut filter = self.library.filter().clone();
        change(&mut filter);
        self.library_will_change();
        self.library.set_filter(filter);
        self.library_changed(cx);
    }

    fn show_collection(&mut self, collection: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(window, cx);
        // Rows are up to date here: they were laid out when the list was drawn.
        if let Some(row) = self
            .rows
            .iter()
            .position(|row| *row == Row::Header(collection))
        {
            let handle = self.scroll.base_handle();
            let y = self.row_tops[row].min(f32::from(handle.max_offset().y).max(0.));
            handle.set_offset(point(px(0.), px(-y)));
            self.anchor = None;
            self.picked = Some((self.library.collections[collection].key.clone(), y));
        }
        cx.notify();
    }

    fn click_photo(
        &mut self,
        collection: usize,
        index: usize,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        let Some(c) = self.library.collections.get(collection) else {
            return;
        };
        let Some(&id) = c.photos.get(index) else {
            return;
        };
        let key = c.key.clone();

        if event.click_count() >= 2 {
            self.open_viewer(key, id, window, cx);
            return;
        }
        let modifiers = event.modifiers();
        let range_from = match &self.range_start {
            Some((start_key, start)) if modifiers.shift && *start_key == key => Some(*start),
            _ => None,
        };
        if let Some(from) = range_from {
            let (low, high) = (from.min(index), from.max(index).min(c.photos.len() - 1));
            self.selected = c.photos[low..=high].to_vec();
        } else {
            if modifiers.secondary(cx) {
                match self.selected.iter().position(|&s| s == id) {
                    Some(at) => drop(self.selected.remove(at)),
                    None => self.selected.push(id),
                }
            } else {
                self.selected = vec![id];
            }
            self.range_start = Some((key, index));
        }
        cx.notify();
    }

    fn targets(&self) -> Vec<PhotoId> {
        match &self.viewer {
            Some(viewer) => vec![viewer.id],
            None => self.selected.clone(),
        }
    }

    fn toggle_star(&mut self, cx: &mut Context<Self>) {
        let targets = self.targets();
        // As in Picasa: star everything unless everything is already starred.
        let star = !targets.iter().all(|&id| self.library.info(id).starred);
        self.change_photos(&targets, cx, move |meta, name, _| {
            meta.set_starred(name, star);
        });
    }

    fn rotate(&mut self, quarter_turns: u8, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.targets();
        self.change_photos(&targets, cx, move |meta, name, rotation| {
            meta.set_rotation(name, (rotation + quarter_turns) % 4);
        });
        self.refresh_picture(window, cx);
    }

    fn change_photos(
        &mut self,
        targets: &[PhotoId],
        cx: &mut Context<Self>,
        change: impl Fn(&mut picasa_format::FolderMeta, &str, u8),
    ) {
        // A save in progress writes the same ini when it ends.
        if targets.is_empty() || self.busy {
            return;
        }
        self.library_will_change();
        self.error = None;
        for &id in targets {
            let rotation = self.library.info(id).edits.rotation;
            if let Err(e) = self
                .library
                .update_meta(id, |meta, name| change(meta, name, rotation))
            {
                let folder = self.library.folders[id.folder].path.display();
                self.error = Some(t!("error.save_change", folder = folder, error = e).into_owned());
                break;
            }
        }
        self.library_changed(cx);
    }

    fn open_viewer(&mut self, key: Key, id: PhotoId, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(window, cx);
        self.viewer = Some(Viewer::new(key, id));
        self.end_session(window, cx);
        self.selected = vec![id];
        self.load_viewer_image(window, cx);
        cx.notify();
    }

    fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(viewer) = self.viewer.take() {
            for image in viewer.image.into_iter().chain(viewer.previews) {
                cx.drop_image(image, Some(window));
            }
            self.focus.focus(window, cx);
            cx.notify();
        }
    }

    fn load_viewer_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let id = viewer.id;
        let path = self.library.photo(id).path.clone();
        viewer.failed = false;
        // Replacing the task abandons a load that is still running.
        viewer.task = Some(cx.spawn_in(window, async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let meta = mosaic_library::metadata::read(&path).unwrap_or_default();
                    let working = mosaic_library::Working::load(&path, images::WORKING_PIXELS);
                    (working, meta)
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                let Some(viewer) = &mut view.viewer else {
                    return;
                };
                if viewer.id != id {
                    return;
                }
                let (loaded, meta) = loaded;
                viewer.meta = meta;
                match loaded {
                    Ok(working) => {
                        viewer.working = Some(Arc::new(working));
                        view.refresh_picture(window, cx);
                    }
                    Err(_) => viewer.failed = true,
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn viewer_position(&self) -> Option<(usize, usize)> {
        let viewer = self.viewer.as_ref()?;
        let collection = self.library.position(&viewer.key)?;
        let index = self.library.collections[collection]
            .photos
            .iter()
            .position(|&p| p == viewer.id)?;
        Some((collection, index))
    }

    fn step_viewer(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((collection, index)) = self.viewer_position() else {
            return;
        };
        let photos = &self.library.collections[collection].photos;
        let next = if forward {
            index + 1
        } else {
            index.wrapping_sub(1)
        };
        if let Some(&id) = photos.get(next) {
            self.show_in_viewer(id, window, cx);
        }
    }

    fn show_in_viewer(&mut self, id: PhotoId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        viewer.id = id;
        viewer.pixels = None;
        viewer.working = None;
        viewer.tool = None;
        viewer.meta = Metadata::default();
        // Until it is decoded the thumbnail stands in, not the previous photo.
        if let Some(old) = viewer.image.take() {
            cx.drop_image(old, Some(window));
        }
        self.selected = vec![id];
        self.end_session(window, cx);
        self.load_viewer_image(window, cx);
        cx.notify();
    }
}

impl Render for MosaicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.thumbs.begin_frame();
        let body = if self.viewer.is_some() {
            self.render_viewer(window, cx).into_any_element()
        } else {
            self.render_library(window, cx).into_any_element()
        };

        v_flex()
            .id("mosaic")
            .key_context("Mosaic")
            .track_focus(&self.focus)
            .size_full()
            .bg(color(CHROME))
            .text_color(color(TEXT))
            .text_size(px(13.))
            .on_action(cx.listener(|view, _: &Back, window, cx| {
                // Escape leaves a tool before it leaves the picture.
                if view.viewer.as_ref().is_some_and(|v| v.tool.is_some()) {
                    view.cancel_tool(window, cx);
                } else {
                    view.close_viewer(window, cx);
                }
            }))
            .on_action(cx.listener(|view, _: &Undo, window, cx| view.undo(window, cx)))
            .on_action(cx.listener(|view, _: &Redo, window, cx| view.redo(window, cx)))
            .on_action(cx.listener(|view, _: &Save, window, cx| view.save_targets(window, cx)))
            .on_action(cx.listener(|view, _: &Previous, window, cx| {
                view.step_viewer(false, window, cx);
            }))
            .on_action(cx.listener(|view, _: &Next, window, cx| view.step_viewer(true, window, cx)))
            .on_action(cx.listener(|view, _: &OpenSelected, window, cx| {
                if view.viewer.is_none()
                    && let Some((key, index)) = view.range_start.clone()
                    && let Some(collection) = view.library.position(&key)
                    && let Some(&id) = view.library.collections[collection].photos.get(index)
                {
                    view.open_viewer(key, id, window, cx);
                }
            }))
            .on_action(cx.listener(|view, _: &ToggleStar, _, cx| view.toggle_star(cx)))
            .on_action(cx.listener(|view, _: &RotateClockwise, window, cx| {
                view.rotate(1, window, cx);
            }))
            .on_action(cx.listener(|view, _: &RotateCounterClockwise, window, cx| {
                view.rotate(3, window, cx);
            }))
            .child(self.render_menu_bar(cx))
            .child(self.render_toolbar(cx))
            .child(body)
            .child(self.render_status(cx))
            .child(self.render_tray(window, cx))
    }
}
