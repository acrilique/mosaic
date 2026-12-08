//! Picasa's Create menu, and the entries of it that are a dialog and a
//! piece of work behind the window: Set as Desktop, Make a Poster and Add
//! to Screensaver. Export as HTML Page, which Picasa had under Folder, is
//! here too, being of the same kind. The collage and the movie have
//! screens of their own.

use std::path::{Path, PathBuf};

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, ClickEvent, Context, ImageSource, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, TestSupportExt as _, WeakEntity, Window, div, img, px,
};
use image::RgbImage;
use mosaic_library::export::{Failure, Size};
use mosaic_library::{desktop, poster, print, screensaver, web};

use super::collage::CollageScreen;
use super::dialogs::{Form, field, note};
use super::library::{menu_button, menu_item};
use super::movie::{MovieScreen, Progress};
use super::*;

const DESKTOP: &str = "status.desktop";
const POSTER: &str = "status.poster";
const SCREENSAVER: &str = "status.screensaver";
const WEB: &str = "status.web";

/// The folders Picasa kept what it made in, under its own in Pictures.
/// Not translated, or a change of language would start others.
pub(super) const COLLAGES: &str = "Collages";
pub(super) const MOVIES: &str = "Movies";
const HTML_EXPORTS: &str = "HTML Exports";
const SCREENSAVER_FOLDER: &str = "Screensaver";
/// What Picasa called its album, whatever language it spoke.
const SCREENSAVER_ALBUM: &str = "Screensaver";

/// The longer side of the pictures the screens work with.
const PROOF_PIXELS: u32 = 480;
const CLIP_PIXELS: u32 = 120;
pub(super) const CLIP_SIZE: f32 = 60.;
/// The settings beside what is made: wider than the library's list, for
/// rows of controls whose labels are longer in other languages.
pub(super) const PANEL_WIDTH: f32 = 280.;

/// What is being made on a screen of its own.
pub(super) enum Screen {
    Collage(Entity<CollageScreen>),
    Movie(Entity<MovieScreen>),
}

/// What the app keeps for the Create menu.
pub(super) struct State {
    /// Where what is made goes: collages, movies, pages.
    projects_dir: Option<PathBuf>,
    /// Where the picture that is the desktop's background is kept.
    pub(super) desktop_dir: PathBuf,
    pub(super) poster_dialog: Option<WeakEntity<PosterDialog>>,
    pub(super) web_dialog: Option<WeakEntity<WebDialog>>,
    /// The collage or the movie being made, whose screen has the
    /// window's place.
    pub(super) screen: Option<Screen>,
    /// The library is shown again, for more photos to be picked for
    /// what is being made.
    pub(super) picking: bool,
    /// How far the movie being written is.
    pub(super) movie_progress: Option<Arc<Progress>>,
}

impl State {
    pub(super) fn new(config: &Config) -> Self {
        // Not with the thumbnails: clearing the cache must not take the
        // desktop's picture away.
        let kept = config.state_dir.as_ref().unwrap_or(&config.cache_dir);
        State {
            projects_dir: config.projects_dir.clone(),
            desktop_dir: kept.join("desktop"),
            poster_dialog: None,
            web_dialog: None,
            screen: None,
            picking: false,
            movie_progress: None,
        }
    }
}

/// Why a photo was left out, as Export says it.
pub(super) fn failure_line(path: &Path, failure: &Failure) -> String {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    match failure {
        Failure::Unsupported(edits) => {
            let edits: Vec<String> = edits.iter().map(|e| edit::edit_name(e)).collect();
            t!("export.unsupported", file = file, edits = edits.join(", ")).into_owned()
        }
        Failure::Other(error) => t!("error.file", file = file, error = error).into_owned(),
    }
}

/// A button that says what is chosen and opens the list to choose from.
pub(super) fn choice<T: Clone + 'static>(
    id: &'static str,
    current: SharedString,
    options: Vec<(SharedString, T)>,
    pick: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    Button::new(id)
        .small()
        .dropdown_caret(true)
        .label(current)
        .dropdown_menu(move |menu: PopupMenu, _, _| {
            let mut menu = menu.scrollable(true).max_h(px(320.));
            for (label, value) in &options {
                let (pick, value) = (pick.clone(), value.clone());
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .on_click(move |_, window, cx| pick(value.clone(), window, cx)),
                );
            }
            menu
        })
}

/// A row of colours to pick from; `current` is ringed.
pub(super) fn swatches(
    name: &'static str,
    current: Option<[u8; 3]>,
    pick: impl Fn([u8; 3], &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    h_flex()
        .flex_wrap()
        .gap_1()
        .children(
            edit::PALETTE
                .into_iter()
                .enumerate()
                .map(move |(index, [r, g, b])| {
                    let pick = pick.clone();
                    let ring = if current == Some([r, g, b]) {
                        ACCENT
                    } else {
                        BORDER
                    };
                    div()
                        .id((name, index))
                        .size_5()
                        .rounded(px(3.))
                        .border_2()
                        .border_color(color(ring))
                        .bg(gpui_kit::rgb(
                            u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b),
                        ))
                        .cursor_pointer()
                        .on_click(move |_: &ClickEvent, window, cx| pick([r, g, b], window, cx))
                        .test_support()
                }),
        )
}

/// A photo a collage or a movie can use.
pub(super) struct Clip {
    pub photo: print::Photo,
    /// The photo small, with its edits, to draw the preview from. `None`
    /// until it is read, and for good if it cannot be.
    pub proof: Option<Arc<RgbImage>>,
    /// Smaller still, for the lists.
    pub thumb: Option<Arc<RenderImage>>,
    pub tried: bool,
}

impl Clip {
    pub(super) fn new(photo: print::Photo) -> Self {
        Clip {
            photo,
            proof: None,
            thumb: None,
            tried: false,
        }
    }

    /// Reads the photo; for a thread that is not the window's.
    pub(super) fn read(photo: &print::Photo) -> Option<(Arc<RgbImage>, Arc<RenderImage>)> {
        let proof = print::proof(photo, PROOF_PIXELS).ok()?;
        let small =
            image::DynamicImage::ImageRgb8(proof.clone()).thumbnail(CLIP_PIXELS, CLIP_PIXELS);
        Some((Arc::new(proof), images::to_render_image(small)))
    }

    /// The clip in a list, `size` on its longer side at most.
    pub(super) fn picture(&self, size: f32) -> gpui_kit::AnyElement {
        match &self.thumb {
            Some(thumb) => {
                let pixels = thumb.size(0);
                let (width, height) = (pixels.width.0 as f32, pixels.height.0 as f32);
                let scale = size / width.max(height).max(1.);
                img(ImageSource::Render(thumb.clone()))
                    .w(px(width * scale))
                    .h(px(height * scale))
                    .object_fit(ObjectFit::Fill)
                    .into_any_element()
            }
            None => div()
                .w(px(size))
                .h(px(size * 0.75))
                .bg(color(CHROME))
                .into_any_element(),
        }
    }
}

/// The photos of the Clips tab, to pick from: `picked` are ringed, and
/// those `used` already marked.
pub(super) fn clip_grid<V: 'static>(
    clips: &[Clip],
    picked: &[usize],
    used: &[bool],
    cx: &mut Context<V>,
    toggle: fn(&mut V, usize, &mut Context<V>),
) -> impl IntoElement + use<V> {
    let cells = clips.iter().enumerate().map(|(index, clip)| {
        let ring = if picked.contains(&index) {
            ACCENT
        } else {
            PANEL
        };
        div()
            .id(("clip", index))
            .p(px(2.))
            .border_2()
            .border_color(color(ring))
            .rounded(px(3.))
            .cursor_pointer()
            .when(used.get(index) == Some(&true), |this| this.opacity(0.45))
            .child(clip.picture(CLIP_SIZE))
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| toggle(view, index, cx)))
            .test_support()
    });
    h_flex()
        .id("clips")
        .flex_wrap()
        .gap_1()
        .max_h(px(360.))
        .overflow_y_scroll()
        .children(cells.collect::<Vec<_>>())
}

/// What Make a Poster asks.
pub(super) struct PosterDialog {
    pub(super) options: poster::Options,
}

fn paper_name(paper: poster::Paper) -> SharedString {
    match paper {
        poster::Paper::FourBySix => tr!("create.paper_4x6"),
        poster::Paper::Letter => tr!("create.paper_letter"),
    }
}

impl Render for PosterDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog = cx.entity();
        let sizes = poster::SIZES
            .iter()
            .map(|&percent| (SharedString::from(format!("{percent}%")), percent))
            .collect();
        let papers = [poster::Paper::FourBySix, poster::Paper::Letter]
            .into_iter()
            .map(|paper| (paper_name(paper), paper))
            .collect();
        let (by_size, by_paper) = (dialog.clone(), dialog);
        v_flex()
            .gap_3()
            .text_size(px(13.))
            .child(note(tr!("create.poster_hint")))
            .child(field(
                tr!("create.poster_size"),
                choice(
                    "poster-size",
                    format!("{}%", self.options.percent).into(),
                    sizes,
                    move |percent, _, cx| {
                        by_size.update(cx, |dialog, cx| {
                            dialog.options.percent = percent;
                            cx.notify();
                        });
                    },
                ),
            ))
            .child(field(
                tr!("create.paper_size"),
                choice(
                    "poster-paper",
                    paper_name(self.options.paper),
                    papers,
                    move |paper, _, cx| {
                        by_paper.update(cx, |dialog, cx| {
                            dialog.options.paper = paper;
                            cx.notify();
                        });
                    },
                ),
            ))
            .child(
                Checkbox::new("poster-overlap")
                    .label(tr!("create.overlap"))
                    .checked(self.options.overlap)
                    .on_click(cx.listener(|dialog, checked: &bool, _, cx| {
                        dialog.options.overlap = *checked;
                        cx.notify();
                    })),
            )
    }
}

/// What Export as HTML Page asks, over its two steps.
pub(super) struct WebDialog {
    pub(super) location: Option<PathBuf>,
    pub(super) folder: Entity<InputState>,
    pub(super) title: Entity<InputState>,
    pub(super) size: Size,
    pub(super) template: web::Template,
    /// The template is being chosen: the second step.
    second: bool,
    count: usize,
}

fn template_name(template: web::Template) -> SharedString {
    match template {
        web::Template::TwoPageGrey => tr!("web.two_grey"),
        web::Template::TwoPageBlack => tr!("web.two_black"),
        web::Template::OnePageGrey => tr!("web.one_grey"),
        web::Template::OnePageBlack => tr!("web.one_black"),
        web::Template::OnePageWhite => tr!("web.one_white"),
        web::Template::Xml => tr!("web.xml"),
    }
}

impl WebDialog {
    fn browse(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr!("export.choose")),
        });
        cx.spawn_in(window, async move |dialog, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            dialog
                .update(cx, |dialog, cx| {
                    dialog.location = paths.into_iter().next().or(dialog.location.take());
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }

    fn render_first(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let location = self.location.as_ref().map_or_else(
            || tr!("export.no_location"),
            |location| SharedString::from(location.display().to_string()),
        );
        let chosen = self.size;
        let sizes = web::SIZES
            .iter()
            .map(|&pixels| {
                let label = t!("export.pixels", n = pixels).into_owned();
                (
                    pixels as usize,
                    SharedString::from(label),
                    Size::LongestSide(pixels),
                )
            })
            .chain([(0, tr!("web.original"), Size::Original)]);
        let sizes = sizes.map(|(id, label, size)| {
            Radio::new(("web-size", id))
                .label(label)
                .checked(size == chosen)
                .on_click(cx.listener(move |dialog, _: &bool, _, cx| {
                    dialog.size = size;
                    cx.notify();
                }))
        });
        v_flex()
            .gap_3()
            .text_size(px(13.))
            .child(note(i18n::plural("web.count", self.count as u64)))
            .child(field(
                tr!("web.size"),
                h_flex()
                    .gap_4()
                    .flex_wrap()
                    .children(sizes.collect::<Vec<_>>()),
            ))
            .child(field(tr!("web.title_field"), Input::new(&self.title)))
            .child(field(
                tr!("web.location"),
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .bg(color(LIGHTBOX))
                            .border_1()
                            .border_color(color(BORDER))
                            .truncate()
                            .child(location),
                    )
                    .child(
                        Button::new("web-browse")
                            .label(tr!("export.browse"))
                            .on_click(cx.listener(|_, _: &ClickEvent, window, cx| {
                                Self::browse(window, cx);
                            })),
                    ),
            ))
            .child(field(tr!("web.folder"), Input::new(&self.folder)))
            .into_any_element()
    }

    fn render_second(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let chosen = self.template;
        let templates = web::Template::ALL
            .into_iter()
            .enumerate()
            .map(|(id, template)| {
                Radio::new(("web-template", id))
                    .label(template_name(template))
                    .checked(template == chosen)
                    .on_click(cx.listener(move |dialog, _: &bool, _, cx| {
                        dialog.template = template;
                        cx.notify();
                    }))
            });
        v_flex()
            .gap_2()
            .text_size(px(13.))
            .children(templates.collect::<Vec<_>>())
            .child(note(tr!("web.template_hint")))
            .into_any_element()
    }
}

impl Render for WebDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.second {
            self.render_second(cx)
        } else {
            self.render_first(cx)
        }
    }
}

impl MosaicApp {
    /// The photos as the library's own drawing takes them, without those
    /// that have an edit that is not drawn here, and what to say of
    /// each of these.
    pub(super) fn drawable(&self, targets: &[PhotoId]) -> (Vec<print::Photo>, Vec<String>) {
        let (targets, videos) = self.without_videos(targets);
        let (drawn, held_back): (Vec<PhotoId>, Vec<PhotoId>) = targets
            .iter()
            .partition(|&&id| self.library.info(id).edits.unsupported.is_empty());
        let photos = drawn.iter().map(|&id| self.print_photo(id)).collect();
        let held_back = held_back
            .iter()
            .map(|&id| {
                let unsupported = self.library.info(id).edits.unsupported.clone();
                failure_line(
                    &self.library.photo(id).path,
                    &Failure::Unsupported(unsupported),
                )
            })
            .chain(videos)
            .collect();
        (photos, held_back)
    }

    fn print_photo(&self, id: PhotoId) -> print::Photo {
        let info = self.library.info(id);
        print::Photo {
            path: self.library.photo(id).path.clone(),
            edits: info.edits.clone(),
            caption: info.caption.clone(),
        }
    }

    /// One of the folders Mosaic keeps what it makes in.
    pub(super) fn project_dir(&self, name: &str) -> Option<PathBuf> {
        self.create.projects_dir.as_ref().map(|dir| dir.join(name))
    }

    /// Whether a collage or a movie is being made: the menus that would
    /// start another are held back meanwhile.
    pub(super) fn creating(&self) -> bool {
        self.create.screen.is_some()
    }

    pub(super) fn collage(&self) -> Option<Entity<CollageScreen>> {
        match &self.create.screen {
            Some(Screen::Collage(screen)) => Some(screen.clone()),
            _ => None,
        }
    }

    pub(super) fn movie(&self) -> Option<Entity<MovieScreen>> {
        match &self.create.screen {
            Some(Screen::Movie(screen)) => Some(screen.clone()),
            _ => None,
        }
    }

    /// The screen that has the window's place: the collage or the movie
    /// being made, unless the library is shown to pick more photos.
    pub(super) fn screen(&self) -> Option<gpui_kit::AnyView> {
        match &self.create.screen {
            _ if self.create.picking => None,
            Some(Screen::Collage(screen)) => Some(screen.clone().into()),
            Some(Screen::Movie(screen)) => Some(screen.clone().into()),
            None => None,
        }
    }

    /// The Close button and Escape, on a screen where something is
    /// made: nothing is kept of it, so if anything was done there since
    /// it opened, it is asked first.
    pub(super) fn leave_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (changed, title, question) = match &self.create.screen {
            Some(Screen::Collage(screen)) => (
                screen.read(cx).changed(),
                tr!("collage.discard_title"),
                t!("collage.discard_question"),
            ),
            Some(Screen::Movie(screen)) => (
                screen.read(cx).changed(),
                tr!("movie.discard_title"),
                t!("movie.discard_question"),
            ),
            None => return,
        };
        if !changed {
            self.close_screen(window, cx);
        // Asked once: Close can be clicked again under the question.
        } else if !window.has_active_dialog(cx) {
            Self::ask(
                Form::new(title, tr!("create.discard")).danger(),
                question.into_owned(),
                window,
                cx,
                Self::close_screen,
            );
        }
    }

    /// Leaves the collage or the movie being made, which is not kept,
    /// without asking: for when it was made, or the question answered.
    pub(super) fn close_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create.screen = None;
        self.create.picking = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Picasa's Get More: back to the library, to select photos there.
    pub(super) fn get_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create.picking = self.creating();
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Picasa's Back to Collage and Back to Movie Maker: the photos
    /// selected meanwhile are offered on the Clips tab.
    pub(super) fn back_to_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.create.picking {
            return;
        }
        let (photos, held_back) = self.drawable(&self.ordered_tray());
        self.close_viewer(window, cx);
        self.error = held_back.into_iter().next();
        self.create.picking = false;
        if let Some(collage) = self.collage() {
            collage.update(cx, |screen, cx| screen.add_clips(photos, window, cx));
        } else if let Some(movie) = self.movie() {
            movie.update(cx, |screen, cx| screen.add_clips(photos, window, cx));
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Delete, on a screen where something is made: the picture or the
    /// slide that is selected leaves what is made, not the disk.
    pub(super) fn delete_from_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(collage) = self.collage() {
            collage.update(cx, |screen, cx| screen.remove_selected(window, cx));
        } else if let Some(movie) = self.movie() {
            movie.update(cx, |screen, cx| screen.remove_slide(window, cx));
        }
    }

    /// Picasa's Create menu, without what needed a service that is gone
    /// and without the Gift CD.
    pub(super) fn create_menu(&self, view: &Entity<Self>) -> impl IntoElement + use<> {
        let free = !self.busy && !self.creating();
        let one = self.selection().len() == 1 && free;
        let some = !self.tray_photos().is_empty() && free;
        let view = view.clone();
        menu_button("menu-create", tr!("menu.create")).dropdown_menu(
            move |menu: PopupMenu, window, cx| {
                let movie = view.clone();
                menu.item(
                    menu_item(&view, tr!("create.desktop"), MosaicApp::desktop_dialog)
                        .disabled(!one),
                )
                .item(
                    menu_item(&view, tr!("create.poster"), MosaicApp::poster_dialog).disabled(!one),
                )
                .item(
                    menu_item(&view, tr!("create.collage"), MosaicApp::collage_screen)
                        .disabled(!some),
                )
                .item(
                    menu_item(
                        &view,
                        tr!("create.screensaver"),
                        MosaicApp::add_to_screensaver,
                    )
                    .disabled(!some),
                )
                .submenu(tr!("create.movie"), window, cx, move |menu, _, _| {
                    menu.item(
                        menu_item(
                            &movie,
                            tr!("create.movie_selection"),
                            MosaicApp::movie_screen,
                        )
                        .disabled(!some),
                    )
                })
            },
        )
    }

    /// The photo an entry for one photo is about: the one selected,
    /// whatever else the tray holds.
    fn one_target(&self) -> Option<PhotoId> {
        match self.selection()[..] {
            [id] if !self.busy => Some(id),
            _ => None,
        }
    }

    /// Like [`Self::one_target`], for what is made of a picture: of a
    /// video it says why not.
    fn one_picture(&mut self, cx: &mut Context<Self>) -> Option<PhotoId> {
        let id = self.one_target()?;
        if self.is_video(id) {
            self.error = self.without_videos(&[id]).1.pop();
            cx.notify();
            return None;
        }
        Some(id)
    }

    /// Picasa's Set as Desktop, which asks first: it changes something
    /// outside the app.
    pub(super) fn desktop_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.one_picture(cx) else {
            return;
        };
        let path = self.library.photo(id).path.clone();
        Self::ask(
            Form::new(tr!("create.desktop_title"), tr!("create.desktop_ok")),
            t!("create.desktop_question").into_owned(),
            window,
            cx,
            move |view, window, cx| view.set_as_desktop(&path, window, cx),
        );
    }

    fn set_as_desktop(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.library.id_of(path).filter(|_| !self.busy) else {
            return;
        };
        let photo = self.print_photo(id);
        let (dir, outside) = (self.create.desktop_dir.clone(), self.outside.clone());
        self.busy = true;
        self.busy_with = DESKTOP;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let done = cx
                .background_spawn(async move {
                    let picture = match desktop::write_picture(&photo, &dir) {
                        Ok(picture) => picture,
                        Err(failure) => return Err(failure_line(&photo.path, &failure)),
                    };
                    let told =
                        desktop::tell(&picture, &dir, |picture| outside.set_desktop(picture));
                    Ok((told, picture))
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.end_busy(window, cx);
                view.report_desktop(done, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Says what became of a picture meant for the desktop: `done` is
    /// what telling the desktop gave, and the picture it was told of.
    pub(super) fn report_desktop(
        &mut self,
        done: Result<(std::io::Result<()>, PathBuf), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = tr!("create.desktop_title");
        match done {
            Ok((Ok(()), _)) => {
                let lines = vec![t!("create.desktop_done").into_owned()];
                self.report_dialog(title, lines, None, window, cx);
            }
            // The picture is there: it can still be set by hand.
            Ok((Err(e), picture)) if e.kind() == std::io::ErrorKind::Unsupported => {
                let file = picture.display();
                let lines = vec![t!("create.desktop_unknown", file = file).into_owned()];
                let folder = picture.parent().unwrap_or(&picture).to_owned();
                let shown = Some((tr!("export.show"), folder));
                self.report_dialog(title, lines, shown, window, cx);
            }
            Ok((Err(e), _)) => self.error = Some(t!("error.desktop", error = e).into_owned()),
            Err(line) => self.error = Some(line),
        }
    }

    /// Picasa's Make a Poster, for the selected photo or the open one.
    pub(super) fn poster_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.one_picture(cx) else {
            return;
        };
        let path = self.library.photo(id).path.clone();
        let options = self.settings.create.poster;
        let dialog = cx.new(|_| PosterDialog { options });
        self.create.poster_dialog = Some(dialog.downgrade());
        let shown = dialog.clone();
        Self::open_form(
            Form::new(tr!("create.poster_title"), tr!("dialog.ok")),
            window,
            cx,
            move |_, _| shown.clone().into_any_element(),
            move |view, window, cx| {
                let options = dialog.read(cx).options;
                view.settings.create.poster = options;
                view.save_settings();
                view.make_poster(&path, options, window, cx);
            },
        );
    }

    fn make_poster(
        &mut self,
        path: &Path,
        options: poster::Options,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.library.id_of(path).filter(|_| !self.busy) else {
            return;
        };
        let photo = self.print_photo(id);
        self.busy = true;
        self.busy_with = POSTER;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let made = cx
                .background_spawn(async move {
                    let made = poster::make(&photo, &options);
                    made.map_err(|failure| failure_line(&photo.path, &failure))
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.end_busy(window, cx);
                match made {
                    Ok(sheets) => view.report_poster(&sheets, window, cx),
                    Err(line) => view.error = Some(line),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn report_poster(&mut self, sheets: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = sheets.first().and_then(|sheet| sheet.parent()) else {
            return;
        };
        // They are photos of the folder now, like any other.
        self.rescan_now(&[folder.to_owned()], window, cx);
        let done = i18n::plural("create.poster_done", sheets.len() as u64);
        let lines = vec![done.replace("%{folder}", &folder.display().to_string())];
        let shown = Some((tr!("export.show"), folder.to_owned()));
        self.report_dialog(tr!("create.poster_title"), lines, shown, window, cx);
    }

    /// The album Picasa's Add to Screensaver filled: the one of that
    /// name, in English as Picasa wrote it or as this language has it,
    /// or a new one.
    fn screensaver_album(&self) -> picasa_format::Album {
        let ours = t!("create.screensaver_album");
        let known = self.library.album_list().into_iter().find(|album| {
            let name = album.name.as_deref().unwrap_or_default();
            name.eq_ignore_ascii_case(SCREENSAVER_ALBUM) || name == ours
        });
        known.unwrap_or_else(|| picasa_format::Album {
            token: state::new_token(),
            name: Some(ours.into_owned()),
            date: organise::picasa_date(chrono::Local::now().date_naive()),
            description: None,
        })
    }

    /// Picasa's Add to Screensaver: the photos join the Screensaver
    /// album. Picasa then had its own screensaver show the album; here a
    /// folder of copies is kept for the system's.
    pub(super) fn add_to_screensaver(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.ordered_tray();
        if targets.is_empty() || self.busy {
            return;
        }
        let album = self.screensaver_album();
        self.save_album(&album, &targets, false, cx);
        // Everything the album holds, whatever the filters hide.
        let mut paths = Vec::new();
        for (folder, found) in self.library.folders.iter().enumerate() {
            for photo in 0..found.photos.len() {
                let id = PhotoId { folder, photo };
                let info = self.library.info(id);
                // A system's screensaver shows pictures: the videos of
                // the album stay in the album.
                if info.albums.contains(&album.token) && !info.video {
                    paths.push(self.library.photo(id).path.clone());
                }
            }
        }
        let name = album.name.unwrap_or_default();
        let added = i18n::plural("create.screensaver_added", targets.len() as u64);
        let added = added.replace("%{album}", &name);
        let Some(dir) = self.project_dir(SCREENSAVER_FOLDER) else {
            self.report_dialog(
                tr!("create.screensaver_title"),
                vec![added],
                None,
                window,
                cx,
            );
            return;
        };
        self.busy = true;
        self.busy_with = SCREENSAVER;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let folder = dir.clone();
            let synced = cx
                .background_spawn(async move { screensaver::sync(&paths, &folder) })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.end_busy(window, cx);
                let mut lines = vec![added];
                let mut shown = None;
                match synced {
                    Ok(report) => {
                        let copies =
                            i18n::plural("create.screensaver_copies", report.exported.len() as u64);
                        lines.push(copies.replace("%{folder}", &dir.display().to_string()));
                        lines.push(t!("create.screensaver_hint").into_owned());
                        let skipped = report.skipped.iter();
                        lines.extend(skipped.map(|(path, failure)| failure_line(path, failure)));
                        shown = Some((tr!("export.show"), dir.clone()));
                    }
                    Err(e) => lines.push(organise::file_error(&dir, &e)),
                }
                view.report_dialog(tr!("create.screensaver_title"), lines, shown, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Picasa's Export as HTML Page, for the album or folder being
    /// looked at: the first of its two steps.
    pub(super) fn web_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.selection_key().or_else(|| self.current.clone());
        let Some(collection) = key.and_then(|key| self.library.position(&key)) else {
            return;
        };
        let ids = self.library.collections[collection].photos.clone();
        if ids.is_empty() || self.busy {
            return;
        }
        let photos: Vec<print::Photo> = ids.iter().map(|&id| self.print_photo(id)).collect();
        let title = self.library.collections[collection].title.clone();
        let remembered = self.settings.create.web.clone();
        let location = remembered
            .location
            .or_else(|| self.project_dir(HTML_EXPORTS));
        let name = export::folder_name(&title);
        let dialog = cx.new(|cx| WebDialog {
            location,
            folder: cx.new(|cx| InputState::new(window, cx).default_value(name)),
            title: cx.new(|cx| InputState::new(window, cx).default_value(title)),
            size: remembered.size,
            template: remembered.template,
            second: false,
            count: photos.len(),
        });
        self.create.web_dialog = Some(dialog.downgrade());
        Self::web_step(dialog, Rc::new(photos), window, cx);
    }

    /// Shows the step the dialog is at. Next and Back each close the
    /// dialog and open it again on the other step.
    fn web_step(
        dialog: Entity<WebDialog>,
        photos: Rc<Vec<print::Photo>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let second = dialog.read(cx).second;
        let mut form = if second {
            Form::new(tr!("web.template_title"), tr!("web.finish"))
        } else {
            Form::new(tr!("web.title"), tr!("web.next"))
        };
        form.width = 520.;
        let view = cx.entity();
        let (shown, again) = (dialog.clone(), photos.clone());
        Self::open_form(
            form,
            window,
            cx,
            move |_, cx| {
                let body = v_flex().gap_3().child(shown.clone());
                if !shown.read(cx).second {
                    return body.into_any_element();
                }
                let (view, dialog, photos) = (view.clone(), shown.clone(), again.clone());
                body.child(
                    h_flex().child(
                        Button::new("web-back")
                            .small()
                            .label(tr!("web.back"))
                            .on_click(move |_: &ClickEvent, window, cx| {
                                window.close_dialog(cx);
                                dialog.update(cx, |dialog, _| dialog.second = false);
                                let (dialog, photos) = (dialog.clone(), photos.clone());
                                view.update(cx, |_, cx| Self::web_step(dialog, photos, window, cx));
                            }),
                    ),
                )
                .into_any_element()
            },
            move |view, window, cx| {
                if second {
                    view.export_web(&dialog, &photos, window, cx);
                } else {
                    dialog.update(cx, |dialog, _| dialog.second = true);
                    Self::web_step(dialog.clone(), photos.clone(), window, cx);
                }
            },
        );
    }

    fn export_web(
        &mut self,
        dialog: &Entity<WebDialog>,
        photos: &Rc<Vec<print::Photo>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let (location, folder, options) = {
            let dialog = dialog.read(cx);
            let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
            let options = web::Options {
                size: dialog.size,
                title: text(&dialog.title),
                template: dialog.template,
            };
            (dialog.location.clone(), text(&dialog.folder), options)
        };
        self.settings.create.web = state::WebSettings {
            location: location.clone(),
            size: options.size,
            template: options.template,
        };
        self.save_settings();
        let Some(location) = location else {
            self.error = Some(t!("error.export_nowhere").into_owned());
            cx.notify();
            return;
        };
        if folder.is_empty() || folder != export::folder_name(&folder) {
            self.error = Some(t!("error.bad_name", name = folder).into_owned());
            cx.notify();
            return;
        }
        self.busy = true;
        self.busy_with = WEB;
        self.error = None;
        cx.notify();
        let photos: Vec<print::Photo> = photos.to_vec();
        cx.spawn_in(window, async move |view, cx| {
            let to = location.join(&folder);
            let exported = cx
                .background_spawn(async move { web::export(&photos, &location, &folder, &options) })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.end_busy(window, cx);
                match exported {
                    Ok(report) => view.report_web(&report, window, cx),
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => {
                        let folder = to.display();
                        view.error =
                            Some(t!("error.export_own_folder", folder = folder).into_owned());
                    }
                    Err(e) => view.error = Some(organise::file_error(&to, &e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn report_web(&mut self, report: &web::Report, window: &mut Window, cx: &mut Context<Self>) {
        let done = i18n::plural("export.done", report.exported as u64);
        let mut lines = vec![done.replace("%{folder}", &report.folder.display().to_string())];
        let skipped = report.skipped.iter();
        lines.extend(skipped.map(|(path, failure)| failure_line(path, failure)));
        let shown = (report.exported > 0).then(|| (tr!("web.open"), report.index.clone()));
        self.report_dialog(tr!("web.title"), lines, shown, window, cx);
    }

    /// Has a folder Mosaic makes things in shown in the library, as
    /// Picasa's own folders were by being inside Pictures, and goes to
    /// the picture just made there.
    pub(super) fn show_made(
        &mut self,
        picture: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = picture.parent().map(Path::to_owned) else {
            return;
        };
        if !self.in_library(&folder) {
            let mut roots = self.roots.clone();
            state::set_mode(&mut roots, &folder, Some(Mode::Always));
            self.set_roots(roots, window, cx);
        }
        self.rescan_now(std::slice::from_ref(&folder), window, cx);
        let key = Key::Folder(folder);
        let place = self.library.position(&key).and_then(|collection| {
            let id = self.library.id_of(picture)?;
            let photos = &self.library.collections[collection].photos;
            Some((id, photos.iter().position(|&photo| photo == id)?))
        });
        if let Some((id, index)) = place {
            self.selected = vec![id];
            self.range_start = Some((key.clone(), index));
            self.anchor = Some(Anchor {
                key,
                spot: Spot::Photo(index),
                offset: 0.,
            });
        }
        cx.notify();
    }
}
