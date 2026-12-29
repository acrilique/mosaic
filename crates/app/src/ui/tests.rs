//! Set `MOSAIC_SCREENSHOTS` to a directory to also save pictures of the
//! window at each stage (needs a GPU; skipped with a note if there is none).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, AppContext as _, Context, Entity, HeadlessAppContext, px, size};
use image::{Rgb, RgbImage};
use mosaic_library::print::{Paper, Printers};

use super::*;
use crate::model::tests::temp_dir;

pub(super) struct Fixture {
    pub dir: PathBuf,
    pub cx: HeadlessAppContext,
    pub window: AnyWindowHandle,
    pub view: Entity<MosaicApp>,
    pub outside: Arc<Recorded>,
    pub(super) shots: Option<PathBuf>,
    /// The files outlive this run of the app, for another to find.
    keep: bool,
}

/// Stands in for the system's printers and programs: what would have
/// been printed or opened is only noted.
#[derive(Default)]
pub(super) struct Recorded {
    pub printed: Mutex<Vec<(PathBuf, String, Paper)>>,
    pub opened: Mutex<Vec<PathBuf>>,
    /// As on a computer with nothing to open a file with.
    pub nothing_opens: std::sync::atomic::AtomicBool,
    /// The pictures the desktop was told to show.
    pub desktops: Mutex<Vec<PathBuf>>,
    /// What telling the desktop gives, when not that it worked.
    pub desktop_fails: Mutex<Option<std::io::ErrorKind>>,
    /// The movies asked for, and how many frames each was given.
    pub movies: Arc<Mutex<Vec<(mosaic_library::movie::Spec, usize)>>>,
    /// As on a computer without ffmpeg.
    pub no_encoder: std::sync::atomic::AtomicBool,
    /// Likewise, for showing videos.
    pub no_video: std::sync::atomic::AtomicBool,
    /// What was asked of what takes pictures out of videos.
    pub projected: Arc<Mutex<Vec<Asked>>>,
    /// What the releases say, in a copy of the app that can be replaced.
    pub releases: Mutex<Option<String>>,
    /// What was fetched, installed and started of them.
    pub updated: Arc<Mutex<Vec<String>>>,
}

/// Stands in for the releases: what they say is the newest version on
/// the first line, and its notes on the others. Nothing says there is
/// none newer, `unreachable` that they cannot be asked, and a version
/// that begins with `torn` cannot be fetched.
struct Releases(String, Arc<Mutex<Vec<String>>>);

impl crate::update::Updates for Releases {
    fn newer(&self) -> std::io::Result<Option<crate::update::Release>> {
        let Some((version, notes)) = self.0.split_once('\n') else {
            return match self.0.as_str() {
                "" => Ok(None),
                why => Err(std::io::Error::other(why.to_owned())),
            };
        };
        let (fetched, log) = (version.to_owned(), self.1.clone());
        Ok(Some(crate::update::Release {
            version: version.to_owned(),
            notes: notes.to_owned(),
            fetch: Box::new(move || {
                log.lock().unwrap().push(format!("fetch {fetched}"));
                if fetched.starts_with("torn") {
                    return Err(std::io::Error::other("cut short"));
                }
                Ok(Box::new(move || {
                    log.lock().unwrap().push(format!("install {fetched}"));
                    Ok(())
                }) as crate::update::Install)
            }),
        }))
    }

    fn restart(&self) -> std::io::Result<()> {
        self.1.lock().unwrap().push("restart".to_owned());
        Ok(())
    }
}

/// Something asked of the stand-in for ffmpeg about a video.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Asked {
    Frame(String, f32, u32),
    Clip(String, f32, f32, PathBuf),
}

/// How long the stand-in says every video is.
pub(super) const VIDEO_SECONDS: f32 = 4.;

/// Stands in for ffmpeg reading videos: every video is four seconds of
/// pictures that get lighter as it goes, 320 by 240.
struct Projector(Arc<Mutex<Vec<Asked>>>);

/// The picture the stand-in has for a moment: its grey says which.
pub(super) fn video_shade(at: f32) -> u8 {
    (at * 50.).round().clamp(0., 250.) as u8
}

fn video_picture(at: f32, longest: u32) -> RgbImage {
    let width = longest.min(320);
    RgbImage::from_pixel(width, width * 3 / 4, Rgb([video_shade(at); 3]))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl mosaic_library::video::Tools for Projector {
    fn probe(&self, video: &Path) -> std::io::Result<mosaic_library::video::Probe> {
        // A file that is no video is told apart by its first bytes.
        if std::fs::read(video)?.starts_with(b"broken") {
            return Err(std::io::Error::other("not a video"));
        }
        Ok(mosaic_library::video::Probe {
            seconds: VIDEO_SECONDS,
            size: (320, 240),
            sound: true,
        })
    }

    fn frame(&self, video: &Path, at: f32, longest: u32) -> std::io::Result<RgbImage> {
        let asked = Asked::Frame(file_name(video), at, longest);
        self.0.lock().unwrap().push(asked);
        if at >= VIDEO_SECONDS || std::fs::read(video)?.starts_with(b"broken") {
            return Err(std::io::Error::other("no picture there"));
        }
        Ok(video_picture(at, longest))
    }

    fn clip(&self, video: &Path, from: f32, to: f32, out: &Path) -> std::io::Result<()> {
        let asked = Asked::Clip(file_name(video), from, to, out.to_owned());
        self.0.lock().unwrap().push(asked);
        std::fs::write(out, b"clip")
    }
}

/// Stands in for ffmpeg: counts the frames and writes a file that is no
/// movie.
struct Filming(Arc<Mutex<Vec<(mosaic_library::movie::Spec, usize)>>>);

struct Reel {
    movies: Arc<Mutex<Vec<(mosaic_library::movie::Spec, usize)>>>,
    spec: mosaic_library::movie::Spec,
    to: PathBuf,
    frames: usize,
}

impl mosaic_library::movie::Encoder for Filming {
    fn extension(&self) -> &'static str {
        "mp4"
    }

    fn audio_seconds(&self, _: &Path) -> std::io::Result<f32> {
        Ok(30.)
    }

    fn start(
        &self,
        spec: &mosaic_library::movie::Spec,
        to: &Path,
    ) -> std::io::Result<Box<dyn mosaic_library::movie::Sink>> {
        Ok(Box::new(Reel {
            movies: self.0.clone(),
            spec: spec.clone(),
            to: to.to_owned(),
            frames: 0,
        }))
    }
}

impl mosaic_library::movie::Sink for Reel {
    fn frame(&mut self, pixels: &[u8]) -> std::io::Result<()> {
        assert_eq!(
            pixels.len(),
            (self.spec.size.0 * self.spec.size.1 * 3) as usize
        );
        self.frames += 1;
        Ok(())
    }

    fn finish(self: Box<Self>) -> std::io::Result<()> {
        self.movies.lock().unwrap().push((self.spec, self.frames));
        std::fs::write(&self.to, b"movie")
    }
}

impl Outside for Recorded {
    fn printers(&self) -> Printers {
        Printers {
            names: vec!["Office_Laser".to_owned(), "Photo-Inkjet".to_owned()],
            default: Some("Office_Laser".to_owned()),
        }
    }

    fn print(&self, pdf: &Path, printer: &str, paper: Paper, _: &str) -> std::io::Result<()> {
        let job = (pdf.to_owned(), printer.to_owned(), paper);
        self.printed.lock().unwrap().push(job);
        Ok(())
    }

    fn open(&self, path: &Path) -> std::io::Result<()> {
        if self
            .nothing_opens
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Err(std::io::Error::other("nothing opens it"));
        }
        self.opened.lock().unwrap().push(path.to_owned());
        Ok(())
    }

    fn set_desktop(&self, picture: &Path) -> std::io::Result<()> {
        self.desktops.lock().unwrap().push(picture.to_owned());
        match *self.desktop_fails.lock().unwrap() {
            Some(kind) => Err(std::io::Error::new(kind, "no")),
            None => Ok(()),
        }
    }

    fn movie_encoder(&self) -> Option<Arc<dyn mosaic_library::movie::Encoder>> {
        let none = self.no_encoder.load(std::sync::atomic::Ordering::Relaxed);
        (!none).then(|| Arc::new(Filming(self.movies.clone())) as _)
    }

    fn video(&self) -> Option<Arc<dyn mosaic_library::video::Tools>> {
        let none = self.no_video.load(std::sync::atomic::Ordering::Relaxed);
        (!none).then(|| Arc::new(Projector(self.projected.clone())) as _)
    }

    fn updates(&self) -> Option<Arc<dyn crate::update::Updates>> {
        let say = self.releases.lock().unwrap().clone()?;
        Some(Arc::new(Releases(say, self.updated.clone())))
    }
}

/// A file of this name beside the photos' folder makes the computer of
/// the test one without ffmpeg.
pub(super) const NO_FFMPEG: &str = "no-ffmpeg";

/// A file of this name there makes the app of the test a copy that can
/// be replaced by a newer one, and is what the releases say.
pub(super) const RELEASES: &str = "releases";

/// A picture with some structure, so thumbnails are easy to tell apart.
fn picture(width: u32, height: u32, seed: u32) -> RgbImage {
    let hue = |offset: u32| ((seed * 47 + offset) % 200 + 40) as f32;
    RgbImage::from_fn(width, height, |x, y| {
        let (fx, fy) = (x as f32 / width as f32, y as f32 / height as f32);
        let sun = ((fx - 0.7).powi(2) + (fy - 0.3).powi(2)).sqrt() < 0.12;
        if sun {
            Rgb([250, 230, 150])
        } else if fy > 0.62 {
            Rgb([
                (hue(0) * 0.4) as u8,
                (hue(60) * (1.3 - fy)) as u8,
                (hue(120) * 0.5) as u8,
            ])
        } else {
            Rgb([
                (hue(0) * fy) as u8,
                (hue(60) * (0.5 + fy / 2.)) as u8,
                (hue(120) + 15.) as u8,
            ])
        }
    })
}

pub(super) fn build_library(root: &Path) {
    let mut seed = 0;
    for (folder, count, ini) in [
        (
            "2011 Estiu",
            9,
            "[Picasa]\r\nname=Estiu a la Costa Brava\r\ndate=40725.000000\r\n\
             description=Vacances amb la família\r\n\
             [Contacts2]\r\n8e62398ebda8c1a5=Maria;;\r\n\
             [.album:abc]\r\nname=Millors fotos\r\ntoken=abc\r\n\
             [foto_01.jpg]\r\nstar=yes\r\nalbums=abc\r\n\
             faces=rect64(3f845bcb59418507),8e62398ebda8c1a5\r\n\
             [foto_02.jpg]\r\ncaption=A la platja\r\nfilters=crop64=1,20002000e000e000;enhance=1;\r\n\
             [foto_04.jpg]\r\nalbums=abc\r\nrotate=rotate(1)\r\n",
        ),
        (
            "2014 Nadal",
            14,
            "[Picasa]\r\nname=Nadal 2014\r\ndate=42000.000000\r\n",
        ),
        ("Varis", 5, ""),
    ] {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 1..=count {
            seed += 1;
            let (w, h) = if seed % 4 == 0 {
                (150, 200)
            } else {
                (200, 150)
            };
            picture(w, h, seed)
                .save(dir.join(format!("foto_{n:02}.jpg")))
                .unwrap();
        }
        if !ini.is_empty() {
            std::fs::write(dir.join(".picasa.ini"), ini).unwrap();
        }
    }
}

/// The system's fonts, for text to be measured as the app measures it.
///
/// One for all the tests: each platform made to get them keeps files
/// open, and with a platform per test the system's limit is reached.
#[cfg(not(target_os = "macos"))]
fn text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
    static FONTS: std::sync::OnceLock<Arc<dyn gpui_kit::PlatformTextSystem>> =
        std::sync::OnceLock::new();
    FONTS
        .get_or_init(|| gpui_kit::platform::current_platform(true).text_system())
        .clone()
}

/// The platform of a Mac can only be made on the main thread, which is
/// not where tests run. Its fonts have no such need.
#[cfg(target_os = "macos")]
fn text_system() -> Arc<dyn gpui_kit::PlatformTextSystem> {
    Arc::new(gpui_platform_apple::AppleTextSystem::new())
}

impl Fixture {
    pub(super) fn new(name: &str) -> Self {
        let dir = temp_dir(name);
        build_library(&dir.join("photos"));
        Self::start(dir)
    }

    /// Starts the app on what is in `dir`, as a second run would.
    pub(super) fn start(dir: PathBuf) -> Self {
        Self::start_watching(dir, false)
    }

    /// Changes are fed in by hand unless `watch`, so that a test does not
    /// depend on when the system reports them.
    pub(super) fn start_watching(dir: PathBuf, watch: bool) -> Self {
        let photos = dir.join("photos");

        let shots = std::env::var_os("MOSAIC_SCREENSHOTS").map(PathBuf::from);
        // Only pictures of the window need a GPU, and a machine that
        // runs the tests by itself often has none.
        let draws = shots.is_some();
        let mut cx = HeadlessAppContext::with_platform(
            text_system(),
            Arc::new(gpui_kit::assets::AllAssets),
            move || {
                if draws {
                    gpui_kit::platform::current_headless_renderer()
                } else {
                    Ok(None)
                }
            },
        );
        cx.update(|cx| {
            gpui_kit::init(cx);
            init(cx);
        });
        let cache = dir.join("cache");
        let state = dir.join("state");
        // As the program does: the folders of the run before, if there was one.
        let roots_file = state.join("folders.txt");
        let roots = if roots_file.exists() {
            state::load_roots(&roots_file)
        } else {
            vec![Root {
                path: photos,
                mode: Mode::Always,
            }]
        };
        // Picasa's central list knows Maria under a newer name.
        let picasa = dir.join("Picasa2");
        std::fs::create_dir_all(picasa.join("contacts")).unwrap();
        std::fs::write(
            picasa.join("contacts/contacts.xml"),
            r#"<contacts><contact id="8e62398ebda8c1a5" name="Maria Sim&#xF3;"/></contacts>"#,
        )
        .unwrap();
        let exports = dir.join("exports");
        let projects = dir.join("projects");
        let outside = Arc::new(Recorded::default());
        // The app asks once, when it starts, what the computer has: a
        // test says beforehand, with a file of this name.
        if dir.join(NO_FFMPEG).exists() {
            let relaxed = std::sync::atomic::Ordering::Relaxed;
            outside.no_video.store(true, relaxed);
            outside.no_encoder.store(true, relaxed);
        }
        *outside.releases.lock().unwrap() = std::fs::read_to_string(dir.join(RELEASES)).ok();
        let shared = outside.clone();
        let opening = cx.update(|cx| {
            gpui_kit::open_window(
                gpui_kit::WindowOptions {
                    window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                        origin: gpui_kit::Point::default(),
                        size: size(px(1100.), px(700.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let config = Config {
                        roots,
                        roots_file: Some(roots_file),
                        state_dir: Some(state),
                        cache_dir: cache,
                        picasa_dirs: vec![picasa],
                        watch,
                        export_dir: Some(exports),
                        projects_dir: Some(projects),
                        outside: shared,
                    };
                    cx.new(|cx| MosaicApp::new(config, window, cx))
                },
            )
        });
        let (window, view) = cx.foreground_executor().block_test(opening).unwrap();
        let mut fixture = Fixture {
            dir,
            cx,
            window,
            view,
            outside,
            shots,
            keep: false,
        };
        fixture.settle();
        fixture
    }

    /// Lets the scan and thumbnail loading finish, redrawing as they do.
    pub(super) fn settle(&mut self) {
        for _ in 0..6 {
            self.cx.run_until_parked();
            self.cx
                .update_window(self.window, |_, window, cx| window.render_frame(cx))
                .unwrap();
        }
    }

    pub(super) fn act(&mut self, action: impl FnOnce(&mut Window, &mut App)) {
        self.cx
            .update_window(self.window, |_, window, cx| action(window, cx))
            .unwrap();
        self.settle();
    }

    pub(super) fn read<R>(&mut self, read: impl FnOnce(&MosaicApp) -> R) -> R {
        let view = self.view.clone();
        self.cx.update(|cx| read(view.read(cx)))
    }

    pub(super) fn shot(&mut self, name: &str) {
        let Some(dir) = self.shots.clone() else {
            return;
        };
        match self.cx.capture_screenshot(self.window) {
            Ok(image) => {
                std::fs::create_dir_all(&dir).unwrap();
                image.save(dir.join(format!("{name}.png"))).unwrap();
            }
            Err(e) => eprintln!("no screenshot of {name}: {e}"),
        }
    }

    pub(super) fn folder_key(&self, folder: &str) -> Key {
        Key::Folder(self.dir.join("photos").join(folder))
    }

    pub(super) fn ini(&self, folder: &str) -> String {
        std::fs::read_to_string(self.dir.join("photos").join(folder).join(".picasa.ini"))
            .unwrap_or_default()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

impl Fixture {
    /// Closes the app and starts it again on the same files.
    pub(super) fn restart(self) -> Self {
        self.restart_after(|| {})
    }

    /// Like [`Fixture::restart`], with something done to the files while
    /// the app is closed.
    pub(super) fn restart_after(mut self, between: impl FnOnce()) -> Self {
        self.keep = true;
        let dir = self.dir.clone();
        drop(self);
        between();
        Self::start(dir)
    }
}

pub(super) fn show(fx: &mut Fixture, title: &str) -> usize {
    let sidebar_row = fx.read(|view| {
        let collection = view
            .library
            .collections
            .iter()
            .position(|c| c.title == title)
            .unwrap();
        view.sidebar_rows
            .iter()
            .position(|row| row.collection() == Some(collection))
            .unwrap()
    });
    fx.act(|window, cx| window.click(("sidebar-row", sidebar_row), cx));
    fx.read(|view| first_thumb_row(view, title))
}

fn first_thumb_row(view: &MosaicApp, title: &str) -> usize {
    let collection = view
        .library
        .collections
        .iter()
        .position(|c| c.title == title)
        .expect("collection");
    // Under "Unnamed" there are faces, not photos: the first row of those.
    let first = |row: &Row| {
        matches!(
            row,
            Row::Thumbs { start: 0, .. } | Row::Faces { .. } | Row::Loners { .. }
        )
    };
    view.rows
        .iter()
        .position(|row| row.collection() == collection && first(row))
        .expect("row")
}

/// Where a face of a photo is among those shown under "Unnamed": what
/// its small picture is called.
pub(super) fn face_of(view: &MosaicApp, photo: PhotoId) -> Option<(&'static str, usize)> {
    let groups = &view.library.face_groups;
    view.rows.iter().enumerate().find_map(|(row, shown)| {
        let faces: Vec<PhotoId> = match *shown {
            Row::Faces {
                group, start, end, ..
            } => groups[group].faces[start..end]
                .iter()
                .map(|f| f.photo)
                .collect(),
            Row::Loners { start, end, .. } => {
                let loners = groups[start..end].iter();
                loners.map(|group| group.faces[0].photo).collect()
            }
            _ => Vec::new(),
        };
        let column = faces.iter().position(|shown| *shown == photo)?;
        Some(("face", row * 1000 + column))
    })
}

#[test]
fn library_view_selects_stars_and_rotates() {
    let mut fx = Fixture::new("ui-library");
    let titles = fx.read(|view| {
        view.library
            .collections
            .iter()
            .map(|c| c.title.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        titles,
        [
            "Starred Photos",
            "Millors fotos",
            "Maria Simó",
            "Varis",
            "Nadal 2014",
            "Estiu a la Costa Brava"
        ]
    );
    assert_eq!(
        fx.read(|view| view.current.clone()),
        Some(fx.folder_key("Varis"))
    );
    fx.shot("1-library");

    let row = show(&mut fx, "Varis");
    fx.act(|window, cx| window.click(("thumb", row * 1000), cx));
    assert_eq!(fx.read(|view| view.selected.len()), 1);
    fx.act(|window, cx| {
        window.click_with_modifiers(
            ("thumb", row * 1000 + 2),
            gpui_kit::Modifiers::secondary_key(cx),
            cx,
        );
    });
    assert_eq!(fx.read(|view| view.selected.len()), 2);

    assert_eq!(fx.ini("Varis"), "");
    fx.act(|window, cx| window.click("star", cx));
    assert_eq!(
        fx.ini("Varis"),
        "[foto_01.jpg]\r\nstar=yes\r\n[foto_03.jpg]\r\nstar=yes\r\n"
    );
    assert_eq!(fx.read(|view| view.library.collections[0].photos.len()), 3);
    assert_eq!(fx.read(|view| view.error.clone()), None);
    fx.shot("2-selected-and-starred");

    fx.act(|window, cx| window.click("star", cx));
    assert_eq!(fx.ini("Varis"), "");

    let row = show(&mut fx, "Estiu a la Costa Brava");
    assert_eq!(
        fx.read(|view| view.current.clone()),
        Some(fx.folder_key("2011 Estiu"))
    );
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 3), cx));
    fx.act(|window, cx| window.click("rotate-cw", cx));
    assert!(
        fx.ini("2011 Estiu")
            .contains("[foto_04.jpg]\r\nalbums=abc\r\nrotate=rotate(2)\r\n")
    );
    fx.act(|window, cx| window.click("rotate-ccw", cx));
    assert!(fx.ini("2011 Estiu").contains("rotate=rotate(1)"));

    fx.act(|window, cx| window.click("filter-starred", cx));
    assert_eq!(fx.read(|view| view.library.photo_count()), 28);
    let shown: usize = fx.read(|view| {
        view.library
            .collections
            .iter()
            .filter(|c| c.kind == model::Kind::Folder)
            .map(|c| c.photos.len())
            .sum()
    });
    assert_eq!(shown, 1);
    fx.shot("3-starred-filter");
}

#[test]
fn viewer_opens_steps_and_closes() {
    let mut fx = Fixture::new("ui-viewer");
    let row = show(&mut fx, "Estiu a la Costa Brava");
    fx.act(|window, cx| window.double_click(("thumb", row * 1000 + 1), cx));
    let shown = |fx: &mut Fixture| {
        fx.read(|view| {
            let viewer = view.viewer.as_ref().expect("viewer open");
            (
                view.library.photo(viewer.id).file_name.clone(),
                viewer.pixels,
                viewer.failed,
            )
        })
    };
    // foto_02 is 200x150 with a crop of the middle three quarters.
    assert_eq!(
        shown(&mut fx),
        ("foto_02.jpg".to_owned(), Some((150, 112)), false)
    );
    fx.shot("4-viewer");

    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(shown(&mut fx).0, "foto_03.jpg");
    fx.act(|window, cx| window.click("previous", cx));
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(shown(&mut fx).0, "foto_01.jpg");
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(shown(&mut fx).0, "foto_01.jpg");

    fx.act(|window, cx| window.click("rotate-cw", cx));
    assert_eq!(shown(&mut fx).1, Some((150, 200)));
    fx.act(|window, cx| window.click("rotate-ccw", cx));
    assert_eq!(shown(&mut fx).1, Some((200, 150)));

    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.viewer.is_none()));

    show(&mut fx, "Nadal 2014");
    assert_eq!(
        fx.read(|view| view.current.clone()),
        Some(fx.folder_key("2014 Nadal"))
    );
}

impl Fixture {
    pub(super) fn update(
        &mut self,
        change: impl FnOnce(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>),
    ) {
        let view = self.view.clone();
        self.act(|window, cx| view.update(cx, |view, cx| change(view, window, cx)));
    }

    /// The ini lines of one photo.
    pub(super) fn section(&self, folder: &str, file: &str) -> String {
        let ini = self.ini(folder);
        let Some(start) = ini.find(&format!("[{file}]\r\n")) else {
            return String::new();
        };
        let body = &ini[start + file.len() + 4..];
        body[..body.find('[').unwrap_or(body.len())].to_owned()
    }

    pub(super) fn open(&mut self, title: &str, photo: usize) {
        let row = show(self, title);
        // "Unnamed" shows faces: the photo is opened from one of its own.
        let title = title.to_owned();
        let face = self.read(move |view| {
            let c = view.library.collections.iter().find(|c| c.title == title);
            let c = c.filter(|c| c.key == Key::Unnamed)?;
            face_of(view, *c.photos.get(photo)?)
        });
        match face {
            Some(face) => self.act(|window, cx| window.double_click(face, cx)),
            None => self.act(|window, cx| window.double_click(("thumb", row * 1000 + photo), cx)),
        }
    }
}

#[test]
fn edits_are_recorded_undone_and_redone_like_picasa() {
    use super::edit::{Knob, Tab};

    let mut fx = Fixture::new("ui-edit");
    fx.open("Varis", 0);
    fx.shot("5-basic-fixes");

    fx.act(|window, cx| window.click("tab-effects", cx));
    assert_eq!(
        fx.read(|view| view.viewer.as_ref().unwrap().tab),
        Tab::Effects
    );
    assert_eq!(
        fx.read(|view| view.viewer.as_ref().unwrap().previews.len()),
        12
    );
    fx.shot("6-effects");
    fx.act(|window, cx| window.click("effect-sepia", cx));
    assert_eq!(fx.section("Varis", "foto_01.jpg"), "filters=sepia=1;\r\n");

    // Undo keeps what it took back, as Picasa does, so Redo survives a restart.
    fx.act(|window, cx| window.click("undo", cx));
    assert_eq!(fx.section("Varis", "foto_01.jpg"), "redo=sepia=1;\r\n");
    fx.act(|window, cx| window.press("secondary-y", cx));
    assert_eq!(fx.section("Varis", "foto_01.jpg"), "filters=sepia=1;\r\n");

    fx.act(|window, cx| window.click("tab-basic", cx));
    fx.act(|window, cx| window.click("tool-lucky", cx));
    assert_eq!(
        fx.section("Varis", "foto_01.jpg"),
        "filters=sepia=1;enhance=1;\r\n"
    );

    // An effect with settings opens its own panel and is added on Apply.
    fx.act(|window, cx| window.click("tab-effects", cx));
    fx.act(|window, cx| window.click("effect-sat", cx));
    assert_eq!(
        fx.section("Varis", "foto_01.jpg"),
        "filters=sepia=1;enhance=1;\r\n"
    );
    fx.shot("7-effect-settings");
    fx.act(|window, cx| window.click("apply", cx));
    assert_eq!(
        fx.section("Varis", "foto_01.jpg"),
        "filters=sepia=1;enhance=1;sat=1,0.161800;\r\n"
    );
    fx.act(|window, cx| window.click("effect-radsat", cx));
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.viewer.as_ref().is_some_and(|v| v.tool.is_none())));

    // The tuning sliders shape one edit for as long as the tab is open.
    fx.act(|window, cx| window.click("tab-tuning", cx));
    let tune = |fx: &mut Fixture, knob: Knob, value: f32| {
        fx.update(move |view, window, cx| {
            view.knob(knob)
                .update(cx, |slider, cx| slider.set_value(value, window, cx));
            view.on_knob(knob, value, false, window, cx);
            view.on_knob(knob, value, true, window, cx);
        });
    };
    tune(&mut fx, Knob::Shadows, 0.12);
    tune(&mut fx, Knob::Temperature, -0.5);
    fx.shot("8-tuning");
    assert!(fx.section("Varis", "foto_01.jpg").ends_with(
        "sat=1,0.161800;finetune2=1,0.000000,0.000000,0.120000,00000000,-0.500000;\r\n"
    ));
    tune(&mut fx, Knob::Shadows, 0.);
    tune(&mut fx, Knob::Temperature, 0.);
    assert!(
        fx.section("Varis", "foto_01.jpg")
            .ends_with("sat=1,0.161800;\r\n")
    );
}

#[test]
fn straighten_crop_and_text_tools() {
    use super::edit::{Knob, Tool};

    let mut fx = Fixture::new("ui-tools");
    fx.open("Varis", 0);
    fx.act(|window, cx| window.click("tool-straighten", cx));
    fx.update(|view, window, cx| view.on_knob(Knob::Straighten, 0.5, true, window, cx));
    fx.shot("9-straighten");
    fx.act(|window, cx| window.click("apply", cx));
    assert_eq!(
        fx.section("Varis", "foto_01.jpg"),
        "filters=tilt=1,0.500000,0.000000;\r\n"
    );

    // Cropping: drag a rectangle on the picture, then Apply.
    fx.act(|window, cx| window.click("tool-crop", cx));
    let bounds = fx.read(|view| view.viewer.as_ref().unwrap().bounds.get());
    // The whole frame is shown while cropping (this photo stands upright).
    assert_eq!(
        fx.read(|view| view.viewer.as_ref().unwrap().pixels),
        Some((150, 200))
    );
    let at = |fx: f32, fy: f32| {
        gpui_kit::point(
            bounds.origin.x + bounds.size.width * fx,
            bounds.origin.y + bounds.size.height * fy,
        )
    };
    fx.act(|window, cx| window.drag(at(0.25, 0.2), at(0.75, 0.8), cx));
    let rect = fx.read(|view| match &view.viewer.as_ref().unwrap().tool {
        Some(Tool::Crop { rect, .. }) => *rect,
        _ => None,
    });
    let drawn = rect.expect("a rectangle was drawn");
    for (edge, wanted) in drawn.into_iter().zip([0.25, 0.2, 0.75, 0.8]) {
        assert!((edge - wanted).abs() < 0.02, "{drawn:?}");
    }
    fx.shot("10-crop");
    // A shape from the list replaces it with the largest one that fits.
    fx.act(|window, cx| window.click(("crop-shape", 2usize), cx));
    let square = fx.read(|view| match &view.viewer.as_ref().unwrap().tool {
        Some(Tool::Crop { rect, .. }) => rect.unwrap(),
        _ => panic!("crop tool closed"),
    });
    let (width, height) = (
        (square[2] - square[0]) * 150.,
        (square[3] - square[1]) * 200.,
    );
    assert!((width - height).abs() < 2., "{width} {height}");
    fx.act(|window, cx| window.click("apply", cx));
    let section = fx.section("Varis", "foto_01.jpg");
    assert!(
        section.contains(";crop64=1,") && section.contains("\r\ncrop=rect64("),
        "{section}"
    );
    let (width, height) = fx
        .read(|view| view.viewer.as_ref().unwrap().pixels)
        .unwrap();
    assert!(
        width.abs_diff(height) <= 2 && width < 150,
        "{width} {height}"
    );
    assert_eq!(fx.read(|view| view.error.clone()), None);

    // The caption goes into its own key, in Picasa's form.
    fx.act(|window, cx| window.click("tool-text", cx));
    fx.update(|view, window, cx| {
        view.caption
            .update(cx, |input, cx| input.set_value("Estiu", window, cx));
        view.change_tool(window, cx, |tool| {
            if let Tool::Text { block, .. } = tool {
                block.text = "Estiu".into();
            }
        });
    });
    fx.act(|window, cx| window.click("text-bold", cx));
    fx.shot("11-text");
    fx.act(|window, cx| window.click("apply", cx));
    let section = fx.section("Varis", "foto_01.jpg");
    assert!(
        section.contains("text=1;") && section.contains(";5;Estiu;"),
        "{section}"
    );
    assert!(
        section.contains(",700,2,49152;;\r\ntextactive=1\r\n"),
        "{section}"
    );
    assert_eq!(
        fx.read(|view| view
            .library
            .info(view.viewer.as_ref().unwrap().id)
            .edits
            .text
            .len()),
        1
    );
}

#[test]
fn save_revert_and_batch_edits() {
    let mut fx = Fixture::new("ui-save");
    let folder = fx.dir.join("photos/Varis");
    let before = std::fs::read(folder.join("foto_02.jpg")).unwrap();

    // Batch: an edit for two photos at once, then copied to a third.
    let row = show(&mut fx, "Varis");
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 1), cx));
    fx.act(|window, cx| {
        window.click_with_modifiers(
            ("thumb", row * 1000 + 2),
            gpui_kit::Modifiers::secondary_key(cx),
            cx,
        );
    });
    fx.update(|view, window, cx| view.batch_edit("bw", window, cx));
    fx.update(|view, window, cx| view.batch_edit("unsharp2", window, cx));
    for file in ["foto_02.jpg", "foto_03.jpg"] {
        assert_eq!(
            fx.section("Varis", file),
            "filters=bw=1;unsharp2=1,0.600000;\r\n"
        );
    }
    fx.update(|view, _, cx| view.copy_effects(cx));
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 3), cx));
    fx.update(MosaicApp::paste_effects);
    assert_eq!(
        fx.section("Varis", "foto_04.jpg"),
        "filters=bw=1;unsharp2=1,0.600000;\r\n"
    );
    fx.shot("12-batch");

    // Save rewrites the photo and keeps the original where Picasa would.
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 1), cx));
    fx.act(|window, cx| window.press("secondary-s", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);
    assert_eq!(fx.section("Varis", "foto_02.jpg"), "");
    let kept = folder.join(".picasaoriginals/foto_02.jpg");
    assert_eq!(std::fs::read(&kept).unwrap(), before);
    let saved = image::open(folder.join("foto_02.jpg")).unwrap().to_rgb8();
    assert!(
        saved
            .pixels()
            .all(|p| p[0].abs_diff(p[1]) < 6 && p[1].abs_diff(p[2]) < 6)
    );
    let record = std::fs::read_to_string(folder.join(".picasaoriginals/.picasa.ini")).unwrap();
    assert!(record.starts_with("[foto_02.jpg]\r\nfilters=bw=1;unsharp2=1,0.600000;\r\nmoddate="));
    assert!(
        record.contains("width=200\r\nheight=150\r\ntextactive=0\r\n"),
        "{record}"
    );
    let id = fx.read(|view| view.selected[0]);
    assert!(fx.read(|view| view.library.photo(id).original.is_some()));
    assert!(fx.read(|view| view.library.info(id).edits.is_identity()));

    // Undo Save: the original is back and the edits are unsaved again.
    fx.update(|view, window, cx| view.revert_targets(true, window, cx));
    assert_eq!(std::fs::read(folder.join("foto_02.jpg")).unwrap(), before);
    assert!(!folder.join(".picasaoriginals").exists());
    assert_eq!(
        fx.section("Varis", "foto_02.jpg"),
        "filters=bw=1;unsharp2=1,0.600000;\r\n"
    );
    assert!(fx.read(|view| view.library.photo(id).original.is_none()));

    // Revert: nothing is left of the edits.
    fx.update(|view, window, cx| view.revert_targets(false, window, cx));
    assert_eq!(fx.section("Varis", "foto_02.jpg"), "");
    assert_eq!(std::fs::read(folder.join("foto_02.jpg")).unwrap(), before);
    assert_eq!(
        fx.section("Varis", "foto_03.jpg"),
        "filters=bw=1;unsharp2=1,0.600000;\r\n"
    );
}

impl Fixture {
    pub(super) fn type_in(
        &mut self,
        field: impl FnOnce(&MosaicApp) -> Entity<InputState>,
        text: &str,
    ) {
        use gpui_kit::Focusable as _;

        self.update(|view, window, cx| field(view).read(cx).focus_handle(cx).focus(window, cx));
        self.act(|window, cx| window.input(text, cx));
    }

    pub(super) fn viewed(&mut self) -> Option<String> {
        self.read(|view| {
            let viewer = view.viewer.as_ref()?;
            Some(view.library.photo(viewer.id).file_name.clone())
        })
    }

    pub(super) fn asks(&mut self) -> bool {
        let mut asks = false;
        self.act(|window, _| asks = window.try_find("dialog-ok").is_some());
        asks
    }
}

#[test]
fn a_key_typed_in_a_field_is_not_a_shortcut_of_the_app() {
    let mut fx = Fixture::new("ui-field-keys");
    // Enter opens the photo last clicked, F2 renames it and Delete
    // deletes it: none of them from the search box.
    let row = show(&mut fx, "Varis");
    fx.act(|window, cx| window.click(("thumb", row * 1000 + 1), cx));
    fx.type_in(|view| view.search.clone(), "foto_0");
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.viewed(), None);
    fx.act(|window, cx| window.press("f2", cx));
    assert!(!fx.asks());
    fx.act(|window, cx| window.press("delete", cx));
    assert!(!fx.asks());
    // Escape leaves the field, and the keys are the app's again.
    fx.act(|window, cx| window.press("escape", cx));
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_02.jpg"));
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_03.jpg"));

    // The arrows at either end of the caption stay in the caption, and
    // Escape leaves it without leaving the picture.
    fx.type_in(|view| view.photo_caption.clone(), "ab");
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_03.jpg"));
    fx.act(|window, cx| window.press("home", cx));
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_03.jpg"));
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_03.jpg"));
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_04.jpg"));
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.viewed(), None);
}

#[test]
fn the_arrows_in_an_open_menu_do_not_step_through_the_photos() {
    let mut fx = Fixture::new("ui-menu-keys");
    fx.open("Varis", 2);
    fx.act(|window, cx| window.click("menu-view", cx));
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_03.jpg"));
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_03.jpg"));
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_03.jpg"));
}
