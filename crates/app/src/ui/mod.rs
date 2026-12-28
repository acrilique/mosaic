//! Laid out like Picasa's library window, which is what its users know.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "layout arithmetic on pixel sizes, which are small and never negative"
)]
#![expect(clippy::unreadable_literal, reason = "colours read best as RRGGBB")]

mod alike;
#[cfg(test)]
mod alike_tests;
mod bottom;
mod collage;
mod create;
#[cfg(test)]
mod create_tests;
mod dialogs;
mod edit;
mod export;
#[cfg(test)]
mod export_tests;
mod folders;
mod library;
mod movie;
mod organise;
#[cfg(test)]
mod organise_tests;
mod panel;
mod people;
#[cfg(test)]
mod people_tests;
mod print;
mod properties;
#[cfg(test)]
mod properties_tests;
mod scan;
#[cfg(test)]
mod scan_tests;
mod show;
#[cfg(test)]
mod show_tests;
mod tags;
#[cfg(test)]
mod tests;
mod tray;
#[cfg(test)]
mod tray_tests;
mod update;
#[cfg(test)]
mod update_tests;
mod video;
#[cfg(test)]
mod video_tests;
mod viewer;

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedReceiver;

use gpui_kit::component::input::{self, InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{Theme, ThemeMode, VirtualListScrollHandle, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Bounds, ClickEvent, Context, Entity, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _, PathPromptOptions,
    Pixels, Render, RenderImage, Rgba, Size, Styled as _, Subscription, Task,
    UniformListScrollHandle, Window, WindowBounds, WindowOptions, actions, point, px, rgb, size,
};

use rust_i18n::t;

use crate::i18n::{self, tr};
use crate::images::{self, ThumbStore};
use crate::model::{self, Filter, GroupKey, Key, Library, PhotoId, Row, SidebarRow, View};
use crate::state::{self, AlbumStore, Mode, Root, Settings};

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
        Save,
        NewAlbum,
        Rename,
        Delete,
        Hold,
        ToggleTags,
        ToggleProperties,
        SelectAll,
        ZoomIn,
        ZoomOut,
        ZoomFit,
        ZoomActual,
        FullScreen,
        Slideshow,
        PlayPause,
        Export,
        Print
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
const TAGS_WIDTH: f32 = 196.;
const SCROLLBAR_WIDTH: f32 = 14.;
/// How long changes in the folders are gathered before they are looked at:
/// a copy of many photos is one change, not many.
const SETTLE: Duration = Duration::from_millis(400);
/// Photos read between two updates of the window while a new library is
/// being read for the first time.
const READ_BATCH: usize = 1000;
/// How long the library must stay as it is before the index is written.
const INDEX_DELAY: Duration = Duration::from_secs(3);
/// What the status bar says while photos are saved, or files moved about.
const SAVING: &str = "status.saving";
const WORKING: &str = "status.working";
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
    /// Screen pixels per pixel of the photo; `None` shows it whole,
    /// whatever the size of the view.
    zoom: Option<f32>,
    /// How far the middle of a zoomed picture is from the middle of the view.
    pan: (f32, f32),
    /// Where the drag that moves the picture last was.
    pan_from: Option<gpui_kit::Point<Pixels>>,
    /// The photo at its full size, read once it is zoomed into further
    /// than `working` has pixels for.
    full: Option<Arc<mosaic_library::Working>>,
    full_task: Option<Task<()>>,
    /// Whether `image` was drawn from `full`.
    sharp: bool,
    /// Where the part of the window the picture is in was last drawn.
    room: Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The photo's faces, as the People panel lists them.
    faces: Vec<people::FaceRow>,
    /// What was ignored in the photo, listed after them.
    ignored: Vec<people::IgnoredRow>,
    /// The open one is a video: the moment of it that is shown.
    video: Option<video::Still>,
    /// The histogram of the picture as it is shown, while its box is.
    histogram: Option<Arc<RenderImage>>,
}

/// Remembers what was at the top of the thumbnail view, so it can be put
/// back there after the rows change (resize, zoom, filter, starring).
struct Anchor {
    key: Key,
    spot: Spot,
    offset: f32,
}

/// A place among the rows of a collection that can be found again when
/// the rows are others.
enum Spot {
    Header,
    /// The row with this photo of the collection.
    Photo(usize),
    /// A group of unnamed faces: the row with this one of its faces, or
    /// what is above them.
    Faces(GroupKey, Option<usize>),
    /// The faces asked about for a person: the row with this one of
    /// them, or what is above them.
    Asked(Option<usize>),
}

pub struct MosaicApp {
    focus: FocusHandle,
    roots: Vec<Root>,
    /// Where `roots` is saved; `None` when they came from the command line.
    roots_file: Option<PathBuf>,
    /// Where the settings are saved.
    settings_file: Option<PathBuf>,
    index_file: PathBuf,
    /// Folders the index holds for other runs than this one (one given
    /// folders on the command line), kept so that saving does not drop them.
    foreign: Vec<mosaic_library::Folder>,
    picasa_dirs: Vec<PathBuf>,
    pub(crate) library: Library,
    albums: AlbumStore,
    people: state::PeopleStore,
    /// What the user said is no face.
    ignored: state::IgnoredFaces,
    /// What the user said faces are not.
    refused: state::RefusedFaces,
    alike: alike::Alike,
    face_scan: scan::FaceScan,
    faces_file: PathBuf,
    settings: Settings,
    /// Nothing can be shown yet: there is no index and the first scan runs.
    loading: bool,
    watch: bool,
    watcher: Option<mosaic_library::watch::Watcher>,
    scan_task: Option<Task<()>>,
    read_task: Option<Task<()>>,
    /// How many of the photos being read have been, and of how many: the
    /// search for faces waits for the last, which on a first run is long
    /// enough to look like it is not going to start.
    reading: Option<(usize, usize)>,
    watch_task: Option<Task<()>>,
    index_task: Option<Task<()>>,
    collapsed: [bool; 3],
    /// Directories of the tree view whose contents are folded away.
    closed_dirs: HashSet<PathBuf>,
    pub(crate) thumbs: ThumbStore,
    thumb_size: f32,
    slider: Entity<SliderState>,
    zoom_slider: Entity<SliderState>,
    search: Entity<InputState>,
    date_slider: Entity<SliderState>,
    /// The caption under the picture in the viewer.
    photo_caption: Entity<InputState>,
    new_tag: Entity<InputState>,
    /// The name of a face drawn by hand, in the People panel.
    new_face: Entity<InputState>,
    /// The edit panel's sliders, in the order of [`edit::Knob::ALL`].
    knobs: Vec<Entity<SliderState>>,
    /// The Text tool's input.
    caption: Entity<InputState>,
    /// What Copy All Effects took.
    copied: Vec<picasa_format::Filter>,
    /// Photos are being saved or reverted, or files moved about.
    busy: bool,
    /// What `busy` is about, as the key of what the status bar says.
    busy_with: &'static str,
    /// The caption as last put in the field, and whose it is, to tell
    /// when it was edited.
    caption_shown: Option<(PathBuf, String)>,
    /// While folders are read again after files were renamed or moved:
    /// where each went, so that the selection follows.
    moved: std::collections::HashMap<PathBuf, PathBuf>,
    /// Likewise, the photo to show if the open one is gone.
    viewer_fallback: Option<PathBuf>,
    /// What was asked for while `busy` and could not be refused without
    /// losing something the user typed; done once the work ends.
    pending: Vec<Pending>,
    /// The library's revision as the index last written has it.
    indexed: u64,
    /// The Folder Manager, while its dialog is open.
    folder_manager: Option<gpui_kit::WeakEntity<folders::FolderManager>>,
    export_dialog: Option<gpui_kit::WeakEntity<export::ExportDialog>>,
    print_dialog: Option<gpui_kit::WeakEntity<print::PrintDialog>>,
    /// Where an export goes when no place has been chosen yet.
    export_dir: Option<PathBuf>,
    /// Where the sheets of the last print are written.
    print_dir: PathBuf,
    /// What the Create menu keeps: where things go, and the collage or
    /// the movie being made.
    create: create::State,
    outside: Arc<dyn Outside>,
    /// What knows of newer versions, in a copy of the app that can be
    /// replaced by one.
    updates: Option<Arc<dyn crate::update::Updates>>,
    update: update::State,
    /// What reads the pictures of videos, if this computer has it.
    video: Option<Arc<dyn mosaic_library::video::Tools>>,
    /// The bar under an open video: the moment of it that is shown.
    video_slider: Entity<SliderState>,
    /// What the last export or print said when it ended.
    report: Option<Vec<String>>,
    /// What was just done, for the status bar to say until something
    /// else is looked at.
    notice: Option<String>,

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
    /// The photos held in the Photo Tray. Like the selection, they are
    /// not kept from one run to the next.
    tray: crate::tray::Tray,
    viewer: Option<Viewer>,
    /// The open photo has the whole screen, for a slideshow or without.
    show: Option<show::Show>,
    /// What the Properties panel and the histogram box say of a file.
    properties: properties::Shown,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

pub use print::{Outside, System};

type Pending = Box<dyn FnOnce(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>)>;

pub struct Config {
    pub roots: Vec<Root>,
    /// Where `roots` is saved; `None` when they came from the command line.
    pub roots_file: Option<PathBuf>,
    /// Where the settings and the lists of albums and people are kept.
    pub state_dir: Option<PathBuf>,
    /// For the thumbnails and the index.
    pub cache_dir: PathBuf,
    /// Picasa's own data folders, for the current names of people.
    pub picasa_dirs: Vec<PathBuf>,
    /// Whether to follow changes in the folders as they happen.
    pub watch: bool,
    /// Where exports go until the user chooses a place.
    pub export_dir: Option<PathBuf>,
    /// Where collages, movies and exported pages go, each in a folder
    /// of its own.
    pub projects_dir: Option<PathBuf>,
    /// The printers, and the programs files are opened with.
    pub outside: Arc<dyn Outside>,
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
            let opening = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| MosaicApp::new(config, window, cx))
            });
            // Not only logged: with no window there is nothing to close,
            // and the app would stay running unseen.
            cx.spawn(async move |_| {
                opening.await.expect("open the window");
            })
            .detach();

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}

/// Where a key that means something while typing or in a menu is the
/// app's. A field and an open menu pass on the keys they have no use
/// for, and the app is above both.
const PLAIN: &str = "Mosaic && !Input && !PopupMenu";
/// The same while a collage or a movie is being made: their screens
/// have fields and menus too, and far fewer keys.
const CREATING: &str = "Create && !Input && !PopupMenu";

/// A key held with the modifier the system's own shortcuts have, which
/// is also the one clicks follow. `secondary-` would say it, but
/// `KeyBinding::new` does not know the system it is on.
macro_rules! secondary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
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
        KeyBinding::new("escape", Back, Some(PLAIN)),
        KeyBinding::new("left", Previous, Some(PLAIN)),
        KeyBinding::new("right", Next, Some(PLAIN)),
        KeyBinding::new("enter", OpenSelected, Some(PLAIN)),
        KeyBinding::new(secondary!("8"), ToggleStar, Some("Mosaic")),
        KeyBinding::new(secondary!("right"), RotateClockwise, Some(PLAIN)),
        KeyBinding::new(secondary!("left"), RotateCounterClockwise, Some(PLAIN)),
        KeyBinding::new(secondary!("z"), Undo, Some(PLAIN)),
        KeyBinding::new(secondary!("y"), Redo, Some(PLAIN)),
        KeyBinding::new(secondary!("s"), Save, Some("Mosaic")),
        KeyBinding::new(secondary!("shift-s"), Export, Some("Mosaic")),
        KeyBinding::new(secondary!("p"), Print, Some("Mosaic")),
        KeyBinding::new(secondary!("n"), NewAlbum, Some("Mosaic")),
        KeyBinding::new("f2", Rename, Some(PLAIN)),
        KeyBinding::new("delete", Delete, Some(PLAIN)),
        // Picasa's own key for Hold, which is why hiding has none.
        KeyBinding::new(secondary!("h"), Hold, Some("Mosaic")),
        KeyBinding::new(secondary!("t"), ToggleTags, Some("Mosaic")),
        // Not from a field or a menu: the panel takes the place of the
        // one the field is in, and Enter is theirs with or without Alt.
        KeyBinding::new("alt-enter", ToggleProperties, Some(PLAIN)),
        KeyBinding::new(secondary!("a"), SelectAll, Some(PLAIN)),
        KeyBinding::new(secondary!("="), ZoomIn, Some("Mosaic")),
        KeyBinding::new(secondary!("+"), ZoomIn, Some("Mosaic")),
        KeyBinding::new(secondary!("-"), ZoomOut, Some("Mosaic")),
        KeyBinding::new(secondary!("0"), ZoomFit, Some("Mosaic")),
        KeyBinding::new(secondary!("1"), ZoomActual, Some("Mosaic")),
        KeyBinding::new("f11", FullScreen, Some("Mosaic")),
        KeyBinding::new(secondary!("4"), Slideshow, Some("Mosaic")),
        KeyBinding::new("space", PlayPause, Some(PLAIN)),
        // With the photo alone on the screen only these keys do anything:
        // nothing shows what Delete or Hold would have done.
        KeyBinding::new("escape", Back, Some(CREATING)),
        KeyBinding::new("delete", Delete, Some(CREATING)),
        KeyBinding::new("escape", Back, Some("Show")),
        KeyBinding::new("left", Previous, Some("Show")),
        KeyBinding::new("right", Next, Some("Show")),
        KeyBinding::new("space", PlayPause, Some("Show")),
        KeyBinding::new(secondary!("="), ZoomIn, Some("Show")),
        KeyBinding::new(secondary!("+"), ZoomIn, Some("Show")),
        KeyBinding::new(secondary!("-"), ZoomOut, Some("Show")),
        KeyBinding::new(secondary!("0"), ZoomFit, Some("Show")),
        KeyBinding::new(secondary!("1"), ZoomActual, Some("Show")),
        KeyBinding::new("f11", FullScreen, Some("Show")),
        KeyBinding::new(secondary!("4"), Slideshow, Some("Show")),
    ]);
}

impl MosaicApp {
    pub fn new(config: Config, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (search, searched) = Self::search_field(window, cx);
        let ([slider, zoom_slider], size_subscriptions) = Self::size_sliders(window, cx);
        let (caption, typed) = Self::text_field(window, cx);
        let (photo_caption, new_tag, date_slider, organising) = Self::organising_fields(window, cx);
        let (knobs, knob_subscriptions) = Self::knobs(window, cx);
        let (new_face, face_named) = Self::new_face_field(window, cx);
        let (video_slider, video_moved) = Self::video_bar(window, cx);
        let mut subscriptions = vec![face_named, searched, typed, video_moved];
        subscriptions.extend(size_subscriptions);
        subscriptions.extend(organising);
        subscriptions.extend(knob_subscriptions);
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        let state_file = |name: &str| config.state_dir.as_ref().map(|dir| dir.join(name));
        let settings_file = state_file("settings.ini");
        let settings = settings_file.as_deref().map_or_default(Settings::load);
        let (create, video) = (create::State::new(&config), config.outside.video());
        let updates = config.outside.updates();
        let mut view = MosaicApp {
            focus,
            roots: config.roots,
            roots_file: config.roots_file,
            settings_file,
            index_file: config.cache_dir.join("index.bin"),
            foreign: Vec::new(),
            picasa_dirs: config.picasa_dirs,
            library: Library::default(),
            albums: AlbumStore::load(state_file("albums.ini")),
            people: state::PeopleStore::load(state_file("people.ini")),
            ignored: state::IgnoredFaces::load(state_file("ignored-faces.txt")),
            refused: state::RefusedFaces::load(state_file("refused-faces.txt")),
            alike: alike::Alike::new(settings.alike, config.cache_dir.join("groups.bin")),
            face_scan: scan::FaceScan::new(),
            faces_file: config.cache_dir.join("faces.bin"),
            settings,
            loading: false,
            watch: config.watch,
            watcher: None,
            scan_task: None,
            read_task: None,
            reading: None,
            watch_task: None,
            index_task: None,
            collapsed: [false; 3],
            closed_dirs: HashSet::new(),
            thumbs: ThumbStore::new(config.cache_dir.join("thumbnails"), video.clone()),
            thumb_size: THUMB_DEFAULT,
            slider,
            zoom_slider,
            search,
            date_slider,
            photo_caption,
            new_tag,
            new_face,
            knobs,
            caption,
            copied: Vec::new(),
            busy: false,
            busy_with: SAVING,
            caption_shown: None,
            moved: std::collections::HashMap::new(),
            viewer_fallback: None,
            pending: Vec::new(),
            indexed: 0,
            folder_manager: None,
            export_dialog: None,
            print_dialog: None,
            export_dir: config.export_dir,
            print_dir: config.cache_dir.join("print"),
            create,
            outside: config.outside,
            updates,
            update: update::State::default(),
            video,
            video_slider,
            report: None,
            notice: None,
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
            tray: crate::tray::Tray::default(),
            viewer: None,
            show: None,
            properties: properties::Shown::default(),
            error: None,
            _subscriptions: subscriptions,
        };
        view.open_index(window, cx);
        view.look_for_update_at_start(window, cx);
        view
    }

    /// The search box, which filters as it is typed in.
    fn search_field(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("toolbar.search")));
        let searched = cx.subscribe(&search, |view, search, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = search.read(cx).value().to_string();
                view.change_filter(cx, |filter| filter.query = query);
            }
        });
        (search, searched)
    }

    /// The sliders at the bottom right: the size of the thumbnails, and
    /// of the open photo.
    fn size_sliders(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ([Entity<SliderState>; 2], [Subscription; 2]) {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(THUMB_MIN)
                .max(THUMB_MAX)
                .step(4.)
                .default_value(THUMB_DEFAULT)
        });
        let zoom_slider = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.005));
        let subscriptions = [
            cx.subscribe(&slider, |view, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                view.thumb_size = value.end();
                cx.notify();
            }),
            cx.subscribe_in(
                &zoom_slider,
                window,
                |view, _, event: &SliderEvent, window, cx| {
                    let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                    view.zoom_slider_moved(value.end(), window, cx);
                },
            ),
        ];
        ([slider, zoom_slider], subscriptions)
    }

    /// The Text tool's field, whose text goes to the caption being drawn.
    fn text_field(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<InputState>, Subscription) {
        let caption = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("text.placeholder")));
        let typed = cx.subscribe_in(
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
        );
        (caption, typed)
    }

    /// The edit panel's sliders, each telling the view when it is moved.
    fn knobs(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Vec<Entity<SliderState>>, Vec<Subscription>) {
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
        let subscriptions = edit::Knob::ALL
            .into_iter()
            .zip(&knobs)
            .map(|(knob, state)| {
                cx.subscribe_in(
                    state,
                    window,
                    move |view, _, event: &SliderEvent, window, cx| {
                        let (value, released) = match event {
                            SliderEvent::Change(value) => (value.end(), false),
                            SliderEvent::Release(value) => (value.end(), true),
                        };
                        view.on_knob(knob, value, released, window, cx);
                    },
                )
            })
            .collect();
        (knobs, subscriptions)
    }

    /// The caption line, the tag field and the date slider, told what
    /// to do.
    fn organising_fields(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (
        Entity<InputState>,
        Entity<InputState>,
        Entity<SliderState>,
        [Subscription; 3],
    ) {
        let photo_caption =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr!("viewer.make_caption")));
        let new_tag = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("tags.add")));
        let date_slider = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.005));
        let subscriptions =
            Self::organising_subscriptions(&date_slider, &photo_caption, &new_tag, window, cx);
        (photo_caption, new_tag, date_slider, subscriptions)
    }

    /// What the date slider, the caption line and the tag field do.
    fn organising_subscriptions(
        date_slider: &Entity<SliderState>,
        photo_caption: &Entity<InputState>,
        new_tag: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> [Subscription; 3] {
        [
            cx.subscribe(date_slider, |view, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                view.set_date_filter(value.end(), cx);
            }),
            // Enter keeps the caption, and so does clicking elsewhere.
            cx.subscribe_in(
                photo_caption,
                window,
                |view, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        view.commit_caption(window, cx);
                        // Back to the picture, where the arrow keys step.
                        view.focus.focus(window, cx);
                    }
                    InputEvent::Blur => view.commit_caption(window, cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                new_tag,
                window,
                |view, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        view.add_typed_tag(window, cx);
                    }
                },
            ),
        ]
    }

    fn shown_roots(&self) -> Vec<PathBuf> {
        let mut roots = state::with_mode(&self.roots, Mode::Always);
        roots.extend(state::with_mode(&self.roots, Mode::Once));
        roots
    }

    /// Whether a folder belongs to the library as the roots now define it.
    fn in_library(&self, path: &std::path::Path) -> bool {
        matches!(
            state::mode_of(&self.roots, path),
            Some(Mode::Always | Mode::Once)
        )
    }

    /// Shows what the index remembers, then looks at the folders
    /// themselves, which takes longer.
    fn open_index(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let file = self.index_file.clone();
        let faces_file = self.faces_file.clone();
        let picasa_dirs = self.picasa_dirs.clone();
        let (groups_file, alike) = self.alike.kept();
        self.loading = true;
        self.scan_task = Some(cx.spawn_in(window, async move |view, cx| {
            let (folders, central, found, groups) = cx
                .background_spawn(async move {
                    let folders = mosaic_library::index::load(&file);
                    let found = mosaic_library::FaceCache::open(faces_file);
                    let groups = mosaic_library::likeness::load_groups(&groups_file, alike);
                    (folders, model::central_names(&picasa_dirs), found, groups)
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.alike.remember(groups);
                let (ours, foreign): (Vec<_>, Vec<_>) =
                    folders.into_iter().partition(|f| view.in_library(&f.path));
                // With remembered folders, what is outside them was removed.
                if view.roots_file.is_none() {
                    view.foreign = foreign;
                }
                view.library = Library::new(ours, central);
                view.library.set_roots(view.shown_roots());
                view.library.set_albums(view.albums.albums());
                view.library.set_people(view.people.names());
                view.library.set_face_cache(found);
                view.library.set_ignored(view.ignored.all());
                view.library.set_refused(view.refused.all());
                view.library.set_view(view.settings.view);
                view.loading = view.library.folders.is_empty();
                view.show_first_folder();
                view.library_changed(cx);
                view.rescan(false, window, cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Open on the folders, as Picasa does, not on the albums above them.
    /// Applied when the rows are next laid out.
    fn show_first_folder(&mut self) {
        let first = self
            .library
            .collections
            .iter()
            .find(|c| c.kind == model::Kind::Folder);
        self.anchor = first.map(|c| Anchor {
            key: c.key.clone(),
            spot: Spot::Header,
            offset: 0.,
        });
    }

    /// Looks through all the folders again. Those scanned once are only
    /// looked at if `all`, or if nothing is known of them yet.
    pub(super) fn rescan(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut always = state::with_mode(&self.roots, Mode::Always);
        let mut once = state::with_mode(&self.roots, Mode::Once);
        if all {
            always.append(&mut once);
        }
        let excluded = state::with_mode(&self.roots, Mode::Excluded);
        let known = self.library.folders.clone();
        self.library.take_written();
        self.library.set_roots(self.shown_roots());
        self.scan_task = Some(cx.spawn_in(window, async move |view, cx| {
            let folders = cx
                .background_spawn(
                    async move { model::scan_roots(&always, &once, &excluded, known) },
                )
                .await;
            view.update_in(cx, |view, window, cx| {
                let first = view.loading;
                view.loading = false;
                // What the app wrote while the scan ran is newer than
                // what the scan saw of it.
                let stale = view.library.take_written();
                if folders != view.library.folders {
                    view.restructure(window, cx, |library| library.set_folders(folders));
                }
                if !stale.is_empty() {
                    view.rescan_now(&stale, window, cx);
                }
                if first {
                    view.show_first_folder();
                }
                view.forget_gone_photos();
                view.tell_of_ffmpeg(window, cx);
                cx.notify();
                view.read_photos(window, cx);
                view.start_watching(window, cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Reads, a batch at a time, the photos no scan has opened yet, for
    /// their dates, captions and tags; then saves the index.
    fn read_photos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let unread = self.library.unread();
        let total = unread.len();
        self.reading = (total > 0).then_some((0, total));
        self.read_task = Some(cx.spawn_in(window, async move |view, cx| {
            for (batch_index, batch) in unread.chunks(READ_BATCH).enumerate() {
                let batch = batch.to_vec();
                let done = batch_index * READ_BATCH + batch.len();
                let read = cx
                    .background_spawn(async move {
                        let paths: Vec<PathBuf> = batch.iter().map(|(p, _)| p.clone()).collect();
                        let read = mosaic_library::scan::read_embedded(&paths);
                        let known = batch.into_iter().zip(read);
                        known
                            .filter_map(|((path, stamp), e)| Some((path, stamp, e?)))
                            .collect()
                    })
                    .await;
                let applied = view.update(cx, |view, cx| {
                    view.reading = (done < total).then_some((done, total));
                    view.library_will_change();
                    view.library.set_embedded(read);
                    view.library_changed(cx);
                });
                if applied.is_err() {
                    return;
                }
            }
            if let Ok(saving) = view.read_with(cx, Self::index_snapshot) {
                cx.background_spawn(saving).await;
            }
            // Once the photos are known for what they are; it is the
            // slower of the two by far, and nothing waits for it.
            view.update_in(cx, Self::find_faces).ok();
        }));
    }

    fn start_watching(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.watch {
            return;
        }
        let (sender, receiver) = futures::channel::mpsc::unbounded();
        let watched = state::with_mode(&self.roots, Mode::Always);
        self.watcher = mosaic_library::watch::watch(&watched, move |dir| {
            let _ = sender.unbounded_send(dir);
        })
        .ok();
        self.watch_task = Some(cx.spawn_in(window, async move |view, cx| {
            let mut receiver: UnboundedReceiver<PathBuf> = receiver;
            while let Some(first) = receiver.next().await {
                cx.background_executor().timer(SETTLE).await;
                let mut dirs = vec![first];
                while let Ok(dir) = receiver.try_recv() {
                    dirs.push(dir);
                }
                let told = view.update_in(cx, |view, window, cx| {
                    view.folders_changed(dirs, window, cx);
                });
                if told.is_err() {
                    return;
                }
            }
        }));
    }

    /// Something happened in these directories: they are read again in
    /// the background, and the library follows if they are not as it has
    /// them.
    pub(crate) fn folders_changed(
        &mut self,
        mut dirs: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        dirs.sort();
        dirs.dedup();
        // A folder scanned once is not followed, even inside a watched one.
        dirs.retain(|dir| state::mode_of(&self.roots, dir) == Some(Mode::Always));
        if dirs.is_empty() {
            return;
        }
        let (known, existing, excluded) = self.rescan_inputs(&dirs);
        cx.spawn_in(window, async move |view, cx| {
            let changes = cx
                .background_spawn(async move { model::rescan(&dirs, &known, &existing, &excluded) })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.apply_changes(changes, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn rescan_inputs(
        &self,
        dirs: &[PathBuf],
    ) -> (mosaic_library::scan::Known, Vec<PathBuf>, Vec<PathBuf>) {
        let folders = &self.library.folders;
        let known = dirs
            .iter()
            .filter_map(|dir| self.library.folder_index(dir))
            .map(|index| (folders[index].path.clone(), folders[index].clone()))
            .collect();
        let existing = folders.iter().map(|f| f.path.clone()).collect();
        (
            known,
            existing,
            state::with_mode(&self.roots, Mode::Excluded),
        )
    }

    /// Reads directories again at once, for after the app itself changed
    /// what is in them.
    pub(super) fn rescan_now(
        &mut self,
        dirs: &[PathBuf],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (known, existing, excluded) = self.rescan_inputs(dirs);
        let changes = model::rescan(dirs, &known, &existing, &excluded);
        self.apply_changes(changes, window, cx);
    }

    fn apply_changes(
        &mut self,
        mut changes: Vec<(PathBuf, Option<mosaic_library::Folder>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Most of what the watcher reports is the app's own writing, which
        // the library already knows of.
        changes.retain(|(path, folder)| {
            let known = self.library.folder_index(path);
            known.map(|index| &self.library.folders[index]) != folder.as_ref()
        });
        if changes.is_empty() {
            return;
        }
        self.restructure(window, cx, |library| library.apply(changes));
        self.read_photos(window, cx);
    }

    /// Changes which folders and photos there are. Positions shift when
    /// that happens, so what is selected or open is found again by path.
    pub(super) fn restructure(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Library),
    ) {
        self.library_will_change();
        let path_of = |library: &Library, id: PhotoId| library.photo(id).path.clone();
        let selected: Vec<PathBuf> = self
            .selected
            .iter()
            .map(|&id| path_of(&self.library, id))
            .collect();
        let in_tray: std::collections::HashMap<PhotoId, PathBuf> = self
            .tray
            .held()
            .iter()
            .chain(&self.tray.picked(&self.selection()))
            .map(|&id| (id, path_of(&self.library, id)))
            .collect();
        let open = self.viewer.as_ref().map(|v| path_of(&self.library, v.id));
        let fallback = self.viewer_fallback.take().or_else(|| self.neighbour());
        change(&mut self.library);
        let find =
            |view: &Self, path: &PathBuf| view.library.id_of(view.moved.get(path).unwrap_or(path));
        self.selected = selected
            .iter()
            .filter_map(|path| find(self, path))
            .collect();
        let mut tray = std::mem::take(&mut self.tray);
        tray.remap(|held| find(self, in_tray.get(&held)?));
        self.tray = tray;
        self.library_changed(cx);
        let Some(open) = open else {
            return;
        };
        if let Some(id) = find(self, &open) {
            if let Some(viewer) = &mut self.viewer {
                viewer.id = id;
            }
        } else if let Some(id) = fallback.and_then(|path| self.library.id_of(&path)) {
            self.show_in_viewer(id, window, cx);
        } else {
            self.close_viewer(window, cx);
        }
    }

    pub(super) fn set_roots(
        &mut self,
        roots: Vec<Root>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if roots == self.roots {
            return;
        }
        self.roots = roots;
        if let Some(file) = &self.roots_file
            && let Err(e) = state::save_roots(file, &self.roots)
        {
            self.error = Some(t!("error.remember_folder", error = e).into_owned());
        }
        self.loading = self.library.folders.is_empty();
        self.rescan(false, window, cx);
    }

    pub(super) fn change_view(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut View)) {
        change(&mut self.settings.view);
        self.library_will_change();
        self.library.set_view(self.settings.view);
        self.library_changed(cx);
        self.save_settings();
    }

    pub(super) fn save_settings(&mut self) {
        if let Some(file) = &self.settings_file
            && let Err(e) = self.settings.save(file)
        {
            self.error = Some(t!("error.remember_settings", error = e).into_owned());
        }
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
            view.update_in(cx, |view, window, cx| {
                let mut roots = view.roots.clone();
                for path in paths {
                    state::set_mode(&mut roots, &path, Some(Mode::Always));
                }
                view.set_roots(roots, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The slider runs from the oldest photo to the newest; at its left
    /// end nothing is left out.
    fn set_date_filter(&mut self, position: f32, cx: &mut Context<Self>) {
        let since = self
            .library
            .date_span()
            .filter(|_| position > 0.)
            .and_then(|(first, last)| {
                let days = (last - first).num_days() as f32;
                first.checked_add_days(chrono::Days::new((days * position).round() as u64))
            });
        self.change_filter(cx, |filter| filter.since = since);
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
                Row::Thumbs { .. } | Row::Faces { .. } => self.cell(),
                Row::Group { .. } => alike::GROUP_HEIGHT,
                Row::Loners { .. } => self.cell() + alike::UNDER_FACE + alike::GUESS_HEIGHT,
                Row::Asked(_) => alike::ASKED_HEIGHT,
                Row::Suggestions { .. } => self.cell() + alike::UNDER_FACE,
            };
            self.row_tops.push(top);
            sizes.push(size(px(width), px(height)));
            top += height;
        }
        self.row_sizes = Rc::new(sizes);

        if let Some(anchor) = self.anchor.take()
            && let Some(collection) = self.library.position(&anchor.key)
        {
            let row = self.find_spot(collection, &anchor.spot);
            if let Some(row) = row {
                let y = self.row_tops[row] + anchor.offset.min(self.cell() - 1.);
                self.scroll.base_handle().set_offset(point(px(0.), px(-y)));
            }
        }
    }

    /// The row a remembered place of a collection is in now.
    fn find_spot(&self, collection: usize, spot: &Spot) -> Option<usize> {
        let rows = || self.rows.iter().copied();
        let within = |row: Row| row.collection() == collection;
        let groups = &self.library.face_groups;
        match spot {
            Spot::Header => rows().position(|row| row == Row::Header(collection)),
            Spot::Photo(photo) => rows().position(|row| {
                matches!(row, Row::Thumbs { start, end, .. } if within(row) && (start..end).contains(photo))
            }),
            Spot::Faces(key, face) => {
                let wanted = groups.iter().position(|group| group.key == *key)?;
                let exact = rows().position(|row| match (row, face) {
                    (Row::Faces { group, start, end, .. }, Some(face)) => {
                        group == wanted && (start..end).contains(face)
                    }
                    (Row::Loners { start, end, .. }, _) => (start..end).contains(&wanted),
                    _ => false,
                });
                exact.or_else(|| {
                    rows().position(|row| matches!(row, Row::Group { group, .. } if group == wanted))
                })
            }
            Spot::Asked(face) => {
                let exact = face.and_then(|face| {
                    rows().position(|row| {
                        matches!(row, Row::Suggestions { start, end, .. } if within(row) && (start..end).contains(&face))
                    })
                });
                exact.or_else(|| rows().position(|row| row == Row::Asked(collection)))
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
        let group = |group: usize| self.library.face_groups.get(group).map(|g| g.key.clone());
        let spot = match self.rows[row] {
            Row::Header(_) => Spot::Header,
            Row::Thumbs { start, .. } => Spot::Photo(start),
            Row::Group { group: at, .. } => Spot::Faces(group(at)?, None),
            Row::Faces {
                group: at, start, ..
            } => Spot::Faces(group(at)?, Some(start)),
            Row::Loners { start, .. } => Spot::Faces(group(start)?, None),
            Row::Asked(_) => Spot::Asked(None),
            Row::Suggestions { start, .. } => Spot::Asked(Some(start)),
        };
        Some(Anchor {
            key,
            spot,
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
        self.release_hidden();
        self.release_faces();
        cx.notify();
        self.compare_faces(cx);
        // Filtering and sorting come through here too, and leave the
        // index as it is.
        if self.library.revision() == self.indexed {
            return;
        }
        // The index holds the ini files too; once things are quiet it is
        // written again, or the next start would show them as they were.
        self.index_task = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(INDEX_DELAY).await;
            let snapshot = view.update(cx, |view, cx| {
                view.indexed = view.library.revision();
                view.index_snapshot(cx)
            });
            let Ok(saving) = snapshot else {
                return;
            };
            cx.background_spawn(saving).await;
        }));
    }

    /// Ends the work `busy` stood for, and starts what had to wait for it.
    pub(super) fn end_busy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = false;
        self.busy_with = SAVING;
        while !self.busy && !self.pending.is_empty() {
            let next = self.pending.remove(0);
            next(self, window, cx);
        }
        // A photo that was saved is another picture now.
        self.find_faces(window, cx);
    }

    /// Writes the index as the library is now; to be run off the UI thread.
    fn index_snapshot(&self, _: &App) -> impl Future<Output = ()> + use<> {
        let file = self.index_file.clone();
        let mut folders = self.library.folders.clone();
        folders.extend(self.foreign.iter().cloned());
        async move {
            // Without it the next start is only slower.
            let _ = mosaic_library::index::save(&file, &folders);
        }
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
        self.notice = None;
        let Some(c) = self.library.collections.get(collection) else {
            return;
        };
        let Some(&id) = c.photos.get(index) else {
            return;
        };
        let key = c.key.clone();

        if event.click_count() >= 2 {
            self.open_photo(key, id, window, cx);
            return;
        }
        self.alike.picked.clear();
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

    fn toggle_star(&mut self, cx: &mut Context<Self>) {
        let targets = self.targets();
        // As in Picasa: star everything unless everything is already starred.
        let star = !targets.iter().all(|&id| self.library.info(id).starred);
        self.change_photos(&targets, cx, move |meta, name, _| {
            meta.set_starred(name, star);
        });
    }

    fn rotate(&mut self, quarter_turns: u8, window: &mut Window, cx: &mut Context<Self>) {
        // Picasa turned photos only; a video here is shown as it says.
        let (targets, _) = self.without_videos(&self.targets());
        self.change_photos(&targets, cx, move |meta, name, rotation| {
            meta.set_rotation(name, (rotation + quarter_turns) % 4);
        });
        self.refresh_picture(window, cx);
    }

    pub(super) fn report_folder_error(&mut self, (folder, error): &model::FolderError) {
        let folder = folder.display();
        self.error = Some(t!("error.save_change", folder = folder, error = error).into_owned());
    }

    pub(super) fn change_photos(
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
        let written = self.library.update_photos(targets, |meta, name, info| {
            change(meta, name, info.edits.rotation);
        });
        if let Err(e) = written {
            self.report_folder_error(&e);
        }
        self.library_changed(cx);
    }

    fn open_viewer(&mut self, key: Key, id: PhotoId, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(window, cx);
        self.viewer = Some(Viewer::new(key, id));
        let path = self.library.photo(id).path.clone();
        self.find_faces_first(&path);
        self.end_session(window, cx);
        self.selected = vec![id];
        self.show_caption(window, cx);
        self.load_viewer_image(window, cx);
        cx.notify();
    }

    fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_caption(window, cx);
        self.end_show(window, cx);
        self.notice = None;
        self.alike.picked.clear();
        cx.notify();
        if let Some(mut viewer) = self.viewer.take() {
            let faces = viewer.take_faces();
            let images = viewer.image.into_iter().chain(viewer.previews);
            for image in images.chain(faces).chain(viewer.histogram) {
                cx.drop_image(image, Some(window));
            }
            self.focus.focus(window, cx);
        }
    }

    fn load_viewer_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let id = viewer.id;
        if self.library.info(id).video {
            // Still the same video: read again because another file
            // changed, it goes on from where it was.
            if viewer.video.is_none() {
                self.load_video(window, cx);
            }
            return;
        }
        viewer.video = None;
        let path = self.library.photo(id).path.clone();
        viewer.failed = false;
        // Of the file as it was before.
        viewer.full = None;
        viewer.full_task = None;
        // Replacing the task abandons a load that is still running.
        viewer.task = Some(cx.spawn_in(window, async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    mosaic_library::Working::load(&path, images::WORKING_PIXELS)
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                let Some(viewer) = &mut view.viewer else {
                    return;
                };
                if viewer.id != id {
                    return;
                }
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

    /// The one before or after the open one. With the photo alone on
    /// the screen the videos are passed over: one would not play there.
    fn beside(&self, forward: bool) -> Option<PhotoId> {
        let (collection, index) = self.viewer_position()?;
        let photos = &self.library.collections[collection].photos;
        let wanted = |id: &&PhotoId| self.show.is_none() || !self.is_video(**id);
        if forward {
            photos[index + 1..].iter().find(wanted).copied()
        } else {
            photos[..index].iter().rfind(wanted).copied()
        }
    }

    fn step_viewer(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.beside(forward) {
            self.show_in_viewer(id, window, cx);
        }
    }

    fn show_in_viewer(&mut self, id: PhotoId, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_caption(window, cx);
        self.notice = None;
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        viewer.id = id;
        // Cut from the photo being left.
        for face in viewer.take_faces() {
            cx.drop_image(face, Some(window));
        }
        // Of the photo being left, as its histogram is.
        if let Some(plot) = viewer.histogram.take() {
            cx.drop_image(plot, Some(window));
        }
        let pixels = viewer.pixels.take();
        viewer.working = None;
        viewer.video = None;
        viewer.tool = None;
        viewer.fit_to_view();
        // Until it is decoded the thumbnail stands in, not the previous photo.
        if let Some(old) = viewer.image.take() {
            self.retire_picture(old, pixels, window, cx);
        }
        let path = self.library.photo(id).path.clone();
        self.find_faces_first(&path);
        self.selected = vec![id];
        self.end_session(window, cx);
        self.show_caption(window, cx);
        self.load_viewer_image(window, cx);
        cx.notify();
    }
}

impl MosaicApp {
    /// Which of the sets of keys bound in [`init`] the window answers to.
    fn key_context(making: bool, alone: bool) -> &'static str {
        if making {
            "Create"
        } else if alone {
            "Show"
        } else {
            "Mosaic"
        }
    }

    /// Escape leaves a tool before it leaves the picture.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen().is_some() {
            self.leave_screen(window, cx);
        } else if self.show.is_some() {
            self.leave_show(window, cx);
        } else if self.viewer.as_ref().is_some_and(|v| v.tool.is_some()) {
            self.cancel_tool(window, cx);
        } else {
            self.close_viewer(window, cx);
        }
    }
}

impl Render for MosaicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.thumbs.begin_frame();
        self.alike.begin_frame();
        let alone = self.show.is_some() && self.viewer.is_some();
        let screen = self.screen();
        let making = screen.is_some();
        let body = if let Some(screen) = screen {
            screen.into_any_element()
        } else if alone {
            self.render_show(window, cx).into_any_element()
        } else if self.viewer.is_some() {
            self.render_viewer(window, cx).into_any_element()
        } else {
            self.render_library(window, cx).into_any_element()
        };

        v_flex()
            .id("mosaic")
            .key_context(Self::key_context(making, alone))
            .track_focus(&self.focus)
            .size_full()
            .bg(if alone { rgb(0x000000) } else { color(CHROME) })
            .text_color(color(TEXT))
            .text_size(px(13.))
            .on_action(cx.listener(|view, _: &Back, window, cx| view.back(window, cx)))
            // Escape in a field, which the field passes on: back to the
            // picture, where the keys are the app's again.
            .on_action(cx.listener(|view, _: &input::Escape, window, cx| {
                view.focus.focus(window, cx);
            }))
            .on_action(cx.listener(|view, _: &Undo, window, cx| view.undo(window, cx)))
            .on_action(cx.listener(|view, _: &Redo, window, cx| view.redo(window, cx)))
            .on_action(cx.listener(|view, _: &Save, window, cx| view.save_targets(window, cx)))
            .on_action(cx.listener(|view, _: &Export, window, cx| {
                view.export_dialog(window, cx);
            }))
            .on_action(cx.listener(|view, _: &Print, window, cx| view.print_dialog(window, cx)))
            .on_action(cx.listener(|view, _: &Previous, window, cx| {
                view.step_show(false, window, cx);
            }))
            .on_action(cx.listener(|view, _: &Next, window, cx| view.step_show(true, window, cx)))
            .on_action(cx.listener(|view, _: &ZoomIn, window, cx| {
                view.zoom_by(show::KEY_STEP, window, cx);
            }))
            .on_action(cx.listener(|view, _: &ZoomOut, window, cx| {
                view.zoom_by(1. / show::KEY_STEP, window, cx);
            }))
            .on_action(cx.listener(|view, _: &ZoomFit, window, cx| {
                view.set_zoom(None, None, window, cx);
            }))
            .on_action(cx.listener(|view, _: &ZoomActual, window, cx| {
                view.set_zoom(Some(1.), None, window, cx);
            }))
            .on_action(cx.listener(|view, _: &FullScreen, window, cx| {
                view.toggle_full_screen(window, cx);
            }))
            .on_action(cx.listener(|view, _: &Slideshow, window, cx| {
                view.enter_show(true, window, cx);
            }))
            .on_action(cx.listener(|view, _: &PlayPause, window, cx| {
                view.play_or_pause(window, cx);
            }))
            .on_action(cx.listener(|view, _: &OpenSelected, window, cx| {
                if view.viewer.is_none()
                    && let Some((key, index)) = view.range_start.clone()
                    && let Some(collection) = view.library.position(&key)
                    && let Some(&id) = view.library.collections[collection].photos.get(index)
                {
                    view.open_photo(key, id, window, cx);
                }
            }))
            .on_action(cx.listener(|view, _: &ToggleStar, _, cx| view.toggle_star(cx)))
            .on_action(cx.listener(|view, _: &NewAlbum, window, cx| {
                view.new_album_dialog(window, cx);
            }))
            .on_action(cx.listener(|view, _: &Rename, window, cx| view.rename_dialog(window, cx)))
            .on_action(cx.listener(|view, _: &Delete, window, cx| view.delete_pressed(window, cx)))
            .on_action(cx.listener(|view, _: &Hold, _, cx| view.hold(cx)))
            .on_action(cx.listener(|view, _: &ToggleTags, window, cx| {
                view.toggle_tags_panel(window, cx);
            }))
            .on_action(cx.listener(Self::on_toggle_properties))
            .on_action(cx.listener(|view, _: &SelectAll, _, cx| view.select_all(cx)))
            .on_action(cx.listener(|view, _: &RotateClockwise, window, cx| {
                view.rotate(1, window, cx);
            }))
            .on_action(cx.listener(|view, _: &RotateCounterClockwise, window, cx| {
                view.rotate(3, window, cx);
            }))
            .when(!alone && !making, |this| {
                this.child(self.render_menu_bar(cx))
                    .child(self.render_toolbar(cx))
            })
            .child(body)
            .when(!alone, |this| this.child(self.render_status(cx)))
            .when(!alone && !making, |this| {
                this.child(self.render_tray(window, cx))
            })
    }
}
