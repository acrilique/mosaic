//! Picasa's collage screen: the settings and the photos to choose from on
//! the left, the collage on the right, where the photos of a picture
//! pile are dragged about, turned and sized.
//!
//! The collage is drawn by the library, the same way small for this
//! screen as large for the file, so what is seen here is what is made.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, FontWeight, ImageSource,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, ParentElement as _, Point, Render, SharedString, Styled as _,
    StyledImage as _, TestSupportExt as _, WeakEntity, Window, canvas, div, img, px,
};
use image::RgbImage;
use mosaic_library::collage::{
    self, Background, Border, Collage, Format, HANDLE_SIZE, Orientation, Style, USUAL_SHAPE,
};
use mosaic_library::{desktop, print};

use super::create::{COLLAGES, Clip, choice, clip_grid, swatches};
use super::*;

const MAKING: &str = "status.collage";
/// How tall the collage is drawn for the screen, in pixels.
const PREVIEW_PIXELS: u32 = 720;
/// The longer side of the picture a collage is written as.
const LONGEST: u32 = 3000;
const BAR_HEIGHT: f32 = 40.;
const MARGIN: f32 = 16.;
/// What the page is taken to be when the screen cannot be asked.
const USUAL_SCREEN: (u32, u32) = (1920, 1080);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Settings,
    Clips,
}

/// What the mouse has hold of.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    /// A picture of the pile, and how far from its middle it was taken.
    Move { piece: usize, from: (f32, f32) },
    /// The handle that turns and sizes a picture of the pile.
    Handle { piece: usize },
    /// A picture of another style, to trade places with the one it is
    /// let go over.
    Swap { piece: usize },
}

/// A collage as it was left: what Create Collage is given.
pub(super) struct Job {
    pub collage: Collage,
    pub photos: Vec<print::Photo>,
    pub shapes: Vec<f32>,
}

pub(super) struct CollageScreen {
    app: WeakEntity<MosaicApp>,
    /// Every photo that can be used; the collage's pieces go by their
    /// places here.
    pub(super) clips: Vec<Clip>,
    pub(super) collage: Collage,
    /// The collage and the photos offered for it as the screen opened
    /// with them: leaving asks first when they are no longer so.
    opened: (Collage, Vec<PathBuf>),
    /// The piece that was clicked.
    pub(super) selected: Option<usize>,
    /// The clips picked on the Clips tab.
    pub(super) picked: Vec<usize>,
    pub(super) tab: Tab,
    spacing: Entity<SliderState>,
    pub(super) preview: Option<Arc<RenderImage>>,
    preview_task: Option<Task<()>>,
    load_task: Option<Task<()>>,
    drag: Option<Drag>,
    /// Where the collage was last drawn in the window.
    pub(super) bounds: Rc<Cell<Bounds<Pixels>>>,
    screen: (u32, u32),
    _spacing: Subscription,
}

fn style_name(style: Style) -> SharedString {
    match style {
        Style::PicturePile => tr!("collage.pile"),
        Style::Mosaic => tr!("collage.mosaic"),
        Style::FrameMosaic => tr!("collage.frame_mosaic"),
        Style::Grid => tr!("collage.grid"),
        Style::ContactSheet => tr!("collage.contact_sheet"),
        Style::MultipleExposure => tr!("collage.multiple_exposure"),
    }
}

fn format_name(format: Format) -> SharedString {
    match format {
        Format::Display(width, height) => {
            SharedString::from(t!("collage.display", width = width, height = height))
        }
        Format::Square => tr!("crop.square"),
        Format::FourBySix => tr!("crop.4x6"),
        Format::FiveBySeven => tr!("crop.5x7"),
        Format::EightByTen => tr!("crop.8x10"),
        Format::Standard => tr!("crop.4x3"),
        Format::Widescreen => tr!("crop.16x10"),
        Format::Hd => tr!("crop.16x9"),
        Format::A4 => "A4".into(),
        Format::Letter => tr!("print.letter"),
    }
}

fn heading(text: SharedString) -> impl IntoElement {
    div()
        .mt_1()
        .font_weight(FontWeight::BOLD)
        .text_color(color(MUTED))
        .child(text)
}

impl CollageScreen {
    fn new(
        app: WeakEntity<MosaicApp>,
        photos: Vec<print::Photo>,
        mut settings: collage::Settings,
        screen: (u32, u32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Format::Display(..) = settings.format {
            settings.format = Format::Display(screen.0, screen.1);
        }
        let spacing = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(1.)
                .step(0.01)
                .default_value(settings.spacing)
        });
        let moved = cx.subscribe_in(
            &spacing,
            window,
            |screen, _, event: &SliderEvent, window, cx| {
                let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                let spacing = value.end();
                screen.change(window, cx, |settings| settings.spacing = spacing);
            },
        );
        cx.on_release(|screen, cx| {
            let thumbs = screen.clips.drain(..).filter_map(|clip| clip.thumb);
            for image in thumbs.chain(screen.preview.take()) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        // Another scatter each time, as in Picasa.
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let seed = now.map_or(1, |since| since.as_nanos() as u64);
        let collage = Collage::new(photos.len(), settings, seed);
        let offered = photos.iter().map(|photo| photo.path.clone()).collect();
        let mut screen = CollageScreen {
            app,
            opened: (collage.clone(), offered),
            collage,
            clips: photos.into_iter().map(Clip::new).collect(),
            selected: None,
            picked: Vec::new(),
            tab: Tab::Settings,
            spacing,
            preview: None,
            preview_task: None,
            load_task: None,
            drag: None,
            bounds: Rc::default(),
            screen,
            _spacing: moved,
        };
        screen.load(window, cx);
        screen
    }

    /// Reads the clips that have not been read, behind the window.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let unread: Vec<(PathBuf, print::Photo)> = self
            .clips
            .iter()
            .filter(|clip| !clip.tried)
            .map(|clip| (clip.photo.path.clone(), clip.photo.clone()))
            .collect();
        if unread.is_empty() {
            self.refresh(window, cx);
            return;
        }
        self.load_task = Some(cx.spawn_in(window, async move |screen, cx| {
            let read = cx
                .background_spawn(async move {
                    let read = unread.into_iter();
                    read.map(|(path, photo)| (path, Clip::read(&photo)))
                        .collect::<Vec<_>>()
                })
                .await;
            screen
                .update_in(cx, |screen, window, cx| {
                    for (path, read) in read {
                        // By path: clips may have come or gone meanwhile.
                        let clip = screen.clips.iter_mut().find(|c| c.photo.path == path);
                        let Some(clip) = clip.filter(|clip| !clip.tried) else {
                            continue;
                        };
                        clip.tried = true;
                        if let Some((proof, thumb)) = read {
                            clip.proof = Some(proof);
                            clip.thumb = Some(thumb);
                        }
                    }
                    screen.refresh(window, cx);
                })
                .ok();
        }));
    }

    /// Whether anything of what would be made is other than it was
    /// when the screen opened: the pictures, where and how they lie, the
    /// settings, the photos to choose from. What is only looked at (the
    /// tab, the picture selected) does not count, nor does a change
    /// that was taken back.
    pub(super) fn changed(&self) -> bool {
        let (collage, offered) = &self.opened;
        let clips = self.clips.iter().map(|clip| &clip.photo.path);
        self.collage != *collage || !clips.eq(offered)
    }

    /// The width over the height of each clip's photo.
    pub(super) fn shapes(&self) -> Vec<f32> {
        let shape = |proof: &Arc<RgbImage>| proof.width() as f32 / proof.height().max(1) as f32;
        let clips = self.clips.iter();
        clips
            .map(|clip| clip.proof.as_ref().map_or(USUAL_SHAPE, shape))
            .collect()
    }

    /// Draws the collage as it is now, behind the window.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let collage = self.collage.clone();
        let proofs: Vec<Option<Arc<RgbImage>>> =
            self.clips.iter().map(|clip| clip.proof.clone()).collect();
        let captions: Vec<Option<String>> = self
            .clips
            .iter()
            .map(|clip| clip.photo.caption.clone())
            .collect();
        let selected = self.selected;
        cx.notify();
        // Replacing the task abandons a drawing the mouse has overtaken.
        self.preview_task = Some(cx.spawn_in(window, async move |screen, cx| {
            let drawn = cx
                .background_spawn(async move {
                    let drawn =
                        collage::render(&collage, &proofs, &captions, PREVIEW_PIXELS, selected);
                    images::to_render_image(drawn.into())
                })
                .await;
            screen
                .update_in(cx, |screen, window, cx| {
                    if let Some(old) = screen.preview.replace(drawn) {
                        cx.drop_image(old, Some(window));
                    }
                    cx.notify();
                })
                .ok();
        }));
    }

    /// Changes a setting, and shows the collage so.
    pub(super) fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut collage::Settings),
    ) {
        let before = self.collage.settings;
        change(&mut self.collage.settings);
        if self.collage.settings != before {
            self.refresh(window, cx);
        }
    }

    pub(super) fn set_style(&mut self, style: Style, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        self.change(window, cx, |settings| settings.style = style);
    }

    /// Does something to the collage's pieces, and shows it.
    fn rearrange(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Self),
    ) {
        change(self);
        self.refresh(window, cx);
    }

    pub(super) fn shuffle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rearrange(window, cx, |screen| {
            screen.collage.shuffle();
            screen.selected = None;
        });
    }

    pub(super) fn scramble(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rearrange(window, cx, |screen| {
            screen.collage.scramble();
            screen.selected = None;
        });
    }

    /// Takes the selected picture off the collage. It stays among the
    /// clips, to be put back.
    pub(super) fn remove_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(piece) = self.selected.take() else {
            return;
        };
        self.rearrange(window, cx, |screen| {
            screen.collage.remove(piece);
        });
    }

    pub(super) fn bring_to_top(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(piece) = self.selected {
            self.rearrange(window, cx, |screen| {
                screen.selected = Some(screen.collage.bring_to_top(piece));
            });
        }
    }

    pub(super) fn send_to_bottom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(piece) = self.selected {
            self.rearrange(window, cx, |screen| {
                screen.collage.send_to_bottom(piece);
                screen.selected = Some(0);
            });
        }
    }

    pub(super) fn set_frame_centre(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(piece) = self.selected {
            self.rearrange(window, cx, |screen| {
                screen.collage.set_centre(piece);
                screen.selected = Some(0);
            });
        }
    }

    /// Picasa's Set as Background: the selected picture fills the page
    /// behind the others.
    pub(super) fn set_as_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let photo = self
            .selected
            .and_then(|piece| self.collage.pieces.get(piece));
        if let Some(photo) = photo.map(|piece| piece.photo) {
            self.change(window, cx, |settings| {
                settings.background = Background::Picture(photo);
            });
        }
    }

    fn toggle_clip(&mut self, clip: usize, cx: &mut Context<Self>) {
        match self.picked.iter().position(|&picked| picked == clip) {
            Some(at) => drop(self.picked.remove(at)),
            None => self.picked.push(clip),
        }
        cx.notify();
    }

    fn on_collage(&self, clip: usize) -> bool {
        self.collage.pieces.iter().any(|piece| piece.photo == clip)
    }

    /// The Clips tab's plus: the picked clips go onto the collage, or all
    /// that are not on it when none is picked.
    pub(super) fn add_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut wanted = std::mem::take(&mut self.picked);
        if wanted.is_empty() {
            wanted = (0..self.clips.len()).collect();
        }
        wanted.sort_unstable();
        self.rearrange(window, cx, |screen| {
            for clip in wanted {
                if !screen.on_collage(clip) {
                    screen.collage.add(clip);
                }
            }
        });
    }

    /// The Clips tab's cross: the picked clips are no longer offered,
    /// nor on the collage.
    pub(super) fn drop_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut gone = std::mem::take(&mut self.picked);
        gone.sort_unstable();
        self.selected = None;
        for clip in gone.into_iter().rev() {
            if clip >= self.clips.len() {
                continue;
            }
            if let Some(thumb) = self.clips.remove(clip).thumb {
                cx.drop_image(thumb, Some(window));
            }
            // The pieces go by the clips' places, which have shifted.
            self.collage.pieces.retain(|piece| piece.photo != clip);
            for piece in &mut self.collage.pieces {
                if piece.photo > clip {
                    piece.photo -= 1;
                }
            }
            let settings = &mut self.collage.settings;
            settings.background = match settings.background {
                Background::Picture(photo) if photo == clip => Background::default(),
                Background::Picture(photo) if photo > clip => Background::Picture(photo - 1),
                background => background,
            };
        }
        self.refresh(window, cx);
    }

    /// Offers more photos, which Get More went to the library for.
    pub(super) fn add_clips(
        &mut self,
        photos: Vec<print::Photo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for photo in photos {
            if !self.clips.iter().any(|clip| clip.photo.path == photo.path) {
                self.clips.push(Clip::new(photo));
            }
        }
        self.tab = Tab::Clips;
        self.load(window, cx);
    }

    /// A place in the window as a place on the page.
    fn on_page(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = self.bounds.get();
        let height = f32::from(bounds.size.height);
        (height > 0.).then(|| {
            (
                f32::from(position.x - bounds.origin.x) / height,
                f32::from(position.y - bounds.origin.y) / height,
            )
        })
    }

    fn mouse_down(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(point) = self.on_page(position) else {
            return;
        };
        let shapes = self.shapes();
        let free = self.collage.settings.style.is_free();
        let placed = self.collage.placed(&shapes);
        // The handle first: it is outside the picture it belongs to, and
        // may be over another.
        let on_handle = self.selected.filter(|_| free).filter(|&piece| {
            let handle = placed.iter().find(|placed| placed.piece == piece);
            handle.is_some_and(|placed| {
                let (x, y) = placed.handle();
                (point.0 - x).hypot(point.1 - y) <= HANDLE_SIZE * 1.6
            })
        });
        if let Some(piece) = on_handle {
            self.drag = Some(Drag::Handle { piece });
            return;
        }
        let hit = self.collage.piece_at(&shapes, point);
        self.drag = hit.map(|piece| {
            if free {
                let at = self.collage.pieces[piece];
                let from = (point.0 - at.x, point.1 - at.y);
                Drag::Move { piece, from }
            } else {
                Drag::Swap { piece }
            }
        });
        if self.selected != hit {
            self.selected = hit;
            self.refresh(window, cx);
        }
    }

    fn mouse_move(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(drag), Some(point)) = (self.drag, self.on_page(position)) else {
            return;
        };
        match drag {
            Drag::Move { piece, from } => {
                self.collage
                    .move_to(piece, (point.0 - from.0, point.1 - from.1));
            }
            Drag::Handle { piece } => {
                let photo = self.collage.pieces.get(piece).map(|piece| piece.photo);
                let shapes = self.shapes();
                let shape = photo.and_then(|photo| shapes.get(photo).copied());
                self.collage
                    .pull_handle(piece, shape.unwrap_or(USUAL_SHAPE), point);
            }
            Drag::Swap { .. } => return,
        }
        self.refresh(window, cx);
    }

    fn mouse_up(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let over = self
            .on_page(position)
            .and_then(|point| self.collage.piece_at(&self.shapes(), point));
        if let (Drag::Swap { piece }, Some(other)) = (drag, over)
            && other != piece
        {
            self.collage.swap(piece, other);
            self.selected = Some(other);
            self.refresh(window, cx);
        }
    }

    pub(super) fn job(&self) -> Job {
        Job {
            collage: self.collage.clone(),
            photos: self.clips.iter().map(|clip| clip.photo.clone()).collect(),
            shapes: self.shapes(),
        }
    }

    /// Runs something of the app's, once this screen is done with what
    /// it is doing: the app may want to look at the screen.
    fn ask_app(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>) + 'static,
    ) {
        let app = self.app.clone();
        window.defer(cx, move |window, cx| {
            app.update(cx, |app, cx| run(app, window, cx)).ok();
        });
    }

    /// Picasa's Background Options: a colour, or one of the photos.
    fn render_background(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = self.collage.settings;
        let screen = cx.entity();
        let solid = match settings.background {
            Background::Colour(colour) => Some(colour),
            Background::Picture(_) => None,
        };
        let by_colour = screen.clone();
        let can_use_image = self.selected.is_some() || !self.collage.pieces.is_empty();
        v_flex()
            .gap_2()
            .child(heading(tr!("collage.background")))
            .child(
                Radio::new("collage-solid")
                    .label(tr!("collage.solid_colour"))
                    .checked(solid.is_some())
                    .on_click(cx.listener(|screen, _: &bool, window, cx| {
                        screen.change(window, cx, |settings| {
                            if let Background::Picture(_) = settings.background {
                                settings.background = Background::default();
                            }
                        });
                    })),
            )
            .child(swatches(
                "collage-colour",
                solid,
                move |colour, window, cx| {
                    by_colour.update(cx, |screen, cx| {
                        screen.change(window, cx, |settings| {
                            settings.background = Background::Colour(colour);
                        });
                    });
                },
            ))
            .child(
                Radio::new("collage-image")
                    .label(tr!("collage.use_image"))
                    .checked(solid.is_none())
                    .disabled(!can_use_image)
                    .on_click(cx.listener(|screen, _: &bool, window, cx| {
                        // The selected picture, or failing that the first.
                        if screen.selected.is_none() {
                            screen.selected = Some(0);
                        }
                        screen.set_as_background(window, cx);
                    })),
            )
    }

    /// The page: its shape, and which way up.
    fn render_format(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = self.collage.settings;
        let by_format = cx.entity();
        let formats = [
            Format::Display(self.screen.0, self.screen.1),
            Format::Square,
            Format::FourBySix,
            Format::FiveBySeven,
            Format::EightByTen,
            Format::Standard,
            Format::Widescreen,
            Format::Hd,
            Format::A4,
            Format::Letter,
        ];
        let formats = formats.map(|format| (format_name(format), format)).to_vec();
        let orientation = |id: &'static str, label: SharedString, orientation: Orientation| {
            Radio::new(id)
                .label(label)
                .checked(settings.orientation == orientation)
                .on_click(cx.listener(move |screen, _: &bool, window, cx| {
                    screen.change(window, cx, |settings| settings.orientation = orientation);
                }))
        };
        v_flex()
            .gap_2()
            .child(heading(tr!("collage.page_format")))
            .child(choice(
                "collage-format",
                format_name(settings.format),
                formats,
                move |format, window, cx| {
                    by_format.update(cx, |screen, cx| {
                        screen.change(window, cx, |settings| settings.format = format);
                    });
                },
            ))
            .child(
                h_flex()
                    .gap_4()
                    .child(orientation(
                        "collage-landscape",
                        tr!("collage.landscape"),
                        Orientation::Landscape,
                    ))
                    .child(orientation(
                        "collage-portrait",
                        tr!("collage.portrait"),
                        Orientation::Portrait,
                    )),
            )
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = self.collage.settings;
        let (background, page) = (self.render_background(cx), self.render_format(cx));
        let screen = cx.entity();
        let styles = Style::ALL.map(|style| (style_name(style), style)).to_vec();
        let by_style = screen;
        let border = |id: &'static str, label: SharedString, border: Border| {
            Button::new(id)
                .small()
                .label(label)
                .when(settings.border == border, ButtonVariants::primary)
                .selected(settings.border == border)
                .on_click(cx.listener(move |screen, _: &ClickEvent, window, cx| {
                    screen.change(window, cx, |settings| settings.border = border);
                }))
        };
        v_flex()
            .gap_2()
            .child(choice(
                "collage-style",
                style_name(settings.style),
                styles,
                move |style, window, cx| {
                    by_style.update(cx, |screen, cx| screen.set_style(style, window, cx));
                },
            ))
            .when(settings.style.has_spacing(), |this| {
                this.child(heading(tr!("collage.grid_spacing")))
                    .child(Slider::new(&self.spacing))
            })
            .when(settings.style.has_borders(), |this| {
                this.child(heading(tr!("collage.borders"))).child(
                    h_flex()
                        .gap_1()
                        .child(border(
                            "collage-border-none",
                            tr!("collage.border_none"),
                            Border::None,
                        ))
                        .child(border(
                            "collage-border-white",
                            tr!("collage.border_white"),
                            Border::White,
                        ))
                        .child(border(
                            "collage-border-polaroid",
                            tr!("collage.border_polaroid"),
                            Border::Polaroid,
                        )),
                )
            })
            .child(background)
            .child(page)
            .child(
                Checkbox::new("collage-shadows")
                    .label(tr!("collage.shadows"))
                    .checked(settings.shadows)
                    .disabled(settings.style == Style::MultipleExposure)
                    .on_click(cx.listener(|screen, checked: &bool, window, cx| {
                        let shadows = *checked;
                        screen.change(window, cx, |settings| settings.shadows = shadows);
                    })),
            )
            .when(settings.style == Style::PicturePile, |this| {
                this.child(
                    Checkbox::new("collage-captions")
                        .label(tr!("collage.captions"))
                        .checked(settings.captions)
                        .on_click(cx.listener(|screen, checked: &bool, window, cx| {
                            let captions = *checked;
                            screen.change(window, cx, |settings| settings.captions = captions);
                        })),
                )
            })
            .into_any_element()
    }

    fn render_clips(&self, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("clips-add")
                            .small()
                            .icon(Glyph::Plus)
                            .tooltip(tr!("create.clips_add"))
                            .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                                screen.add_picked(window, cx);
                            })),
                    )
                    .child(
                        Button::new("clips-remove")
                            .small()
                            .icon(Glyph::Close)
                            .tooltip(tr!("create.clips_remove"))
                            .disabled(self.picked.is_empty())
                            .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                                screen.drop_picked(window, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("clips-more")
                            .small()
                            .label(tr!("create.get_more"))
                            .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                                screen.ask_app(window, cx, MosaicApp::get_more);
                            })),
                    ),
            )
            .child(clip_grid(
                &self.clips,
                &self.picked,
                &(0..self.clips.len())
                    .map(|clip| self.on_collage(clip))
                    .collect::<Vec<_>>(),
                cx,
                Self::toggle_clip,
            ))
            .into_any_element()
    }

    fn render_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = self.tab;
        let tab_button = |id: &'static str, label: SharedString, this: Tab| {
            Button::new(id)
                .small()
                .label(label)
                .when(tab == this, ButtonVariants::primary)
                .selected(tab == this)
                .on_click(cx.listener(move |screen, _: &ClickEvent, _, cx| {
                    screen.tab = this;
                    cx.notify();
                }))
        };
        let empty = self.collage.pieces.is_empty();
        v_flex()
            .w(px(create::PANEL_WIDTH))
            .flex_shrink_0()
            .p_2()
            .gap_2()
            .bg(color(PANEL))
            .border_r_1()
            .border_color(color(BORDER))
            .child(
                h_flex()
                    .gap_1()
                    .child(tab_button(
                        "collage-tab-settings",
                        tr!("collage.settings"),
                        Tab::Settings,
                    ))
                    .child(tab_button(
                        "collage-tab-clips",
                        tr!("create.clips"),
                        Tab::Clips,
                    )),
            )
            .child(match tab {
                Tab::Settings => self.render_settings(cx),
                Tab::Clips => self.render_clips(cx),
            })
            .child(div().flex_1())
            .child(
                Button::new("collage-create")
                    .primary()
                    .label(tr!("collage.create"))
                    .disabled(empty)
                    .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                        let job = screen.job();
                        screen.ask_app(window, cx, move |app, window, cx| {
                            app.create_collage(job, false, window, cx);
                        });
                    })),
            )
            .child(
                Button::new("collage-desktop")
                    .label(tr!("collage.desktop"))
                    .disabled(empty)
                    .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                        let job = screen.job();
                        screen.ask_app(window, cx, move |app, window, cx| {
                            app.create_collage(job, true, window, cx);
                        });
                    })),
            )
            .child(
                Button::new("collage-close")
                    .label(tr!("dialog.close"))
                    .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                        screen.ask_app(window, cx, MosaicApp::leave_screen);
                    })),
            )
    }

    /// The buttons above the collage: for all of it, then for the
    /// picture that is selected.
    fn render_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let style = self.collage.settings.style;
        let none = self.selected.is_none();
        let button = |id: &'static str,
                      label: SharedString,
                      run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            Button::new(id).small().label(label).on_click(
                cx.listener(move |screen, _: &ClickEvent, window, cx| run(screen, window, cx)),
            )
        };
        h_flex()
            .h(px(BAR_HEIGHT))
            .px_2()
            .gap_1()
            .flex_shrink_0()
            .child(button(
                "collage-shuffle",
                tr!("collage.shuffle"),
                Self::shuffle,
            ))
            .when(style.is_free(), |this| {
                this.child(button(
                    "collage-scramble",
                    tr!("collage.scramble"),
                    Self::scramble,
                ))
            })
            .child(div().flex_1())
            .when(style.is_free(), |this| {
                this.child(
                    button(
                        "collage-top",
                        tr!("collage.bring_to_top"),
                        Self::bring_to_top,
                    )
                    .disabled(none),
                )
                .child(
                    button(
                        "collage-bottom",
                        tr!("collage.send_to_bottom"),
                        Self::send_to_bottom,
                    )
                    .disabled(none),
                )
            })
            .when(style == Style::FrameMosaic, |this| {
                this.child(
                    button(
                        "collage-centre",
                        tr!("collage.frame_centre"),
                        Self::set_frame_centre,
                    )
                    .disabled(none),
                )
            })
            .child(
                button(
                    "collage-background",
                    tr!("collage.set_background"),
                    Self::set_as_background,
                )
                .disabled(none),
            )
            .child(
                button(
                    "collage-remove",
                    tr!("collage.remove"),
                    Self::remove_selected,
                )
                .disabled(none),
            )
    }

    fn render_page(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        // As large as the window has room for, in the page's shape.
        let viewport = window.viewport_size();
        let room_width = f32::from(viewport.width) - create::PANEL_WIDTH - 2. * MARGIN;
        let room_height = f32::from(viewport.height) - BAR_HEIGHT - STATUS_HEIGHT - 2. * MARGIN;
        let page = self.collage.page();
        let height = room_height.min(room_width / page).max(40.);
        let width = height * page;
        let bounds = self.bounds.clone();
        div()
            .id("collage")
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .bg(color(PANEL))
            .border_1()
            .border_color(color(BORDER))
            .children(self.preview.clone().map(|preview| {
                img(ImageSource::Render(preview))
                    .size_full()
                    .object_fit(ObjectFit::Fill)
            }))
            .child(
                canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|screen, event: &MouseDownEvent, window, cx| {
                    screen.mouse_down(event.position, window, cx);
                }),
            )
            .test_support()
    }
}

impl Render for CollageScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .id("collage-screen")
            .flex_1()
            .min_h_0()
            .items_stretch()
            // The mouse may leave the page while it holds a picture.
            .on_mouse_move(cx.listener(|screen, event: &MouseMoveEvent, window, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    screen.mouse_move(event.position, window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|screen, event: &MouseUpEvent, window, cx| {
                    screen.mouse_up(event.position, window, cx);
                }),
            )
            .child(self.render_panel(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .bg(color(VIEWER))
                    .child(self.render_bar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.render_page(window, cx)),
                    ),
            )
    }
}

impl MosaicApp {
    /// The screen's size in pixels, for a collage that is to be its
    /// background.
    fn screen_pixels(window: &Window, cx: &App) -> (u32, u32) {
        let scale = window.scale_factor();
        let size = window.display(cx).map(|display| display.bounds().size);
        size.map(|size| {
            (
                (f32::from(size.width) * scale).round() as u32,
                (f32::from(size.height) * scale).round() as u32,
            )
        })
        .filter(|(width, height)| *width > 0 && *height > 0)
        .unwrap_or(USUAL_SCREEN)
    }

    /// Picasa's Picture Collage, of the selected photos or the open one.
    pub(super) fn collage_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.ordered_targets();
        if targets.is_empty() || self.busy || self.creating() {
            return;
        }
        let (photos, held_back) = self.drawable(&targets);
        self.close_viewer(window, cx);
        self.error = held_back.into_iter().next();
        let settings = self.settings.create.collage;
        let screen = Self::screen_pixels(window, cx);
        let app = cx.entity().downgrade();
        let made = cx.new(|cx| CollageScreen::new(app, photos, settings, screen, window, cx));
        self.create.screen = Some(create::Screen::Collage(made));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Writes the collage off the UI thread, then shows it in the
    /// library; with `desktop`, as the desktop's background too.
    pub(super) fn create_collage(
        &mut self,
        job: Job,
        desktop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dir) = self.project_dir(COLLAGES).filter(|_| !self.busy) else {
            return;
        };
        let mut remembered = job.collage.settings;
        if let Background::Picture(_) = remembered.background {
            remembered.background = Background::default();
        }
        self.settings.create.collage = remembered;
        self.save_settings();
        self.busy = true;
        self.busy_with = MAKING;
        self.error = None;
        cx.notify();
        let (outside, kept) = (self.outside.clone(), self.create.desktop_dir.clone());
        cx.spawn_in(window, async move |view, cx| {
            let folder = dir.clone();
            let made = cx
                .background_spawn(async move {
                    let Job {
                        collage,
                        photos,
                        shapes,
                    } = job;
                    let written = collage::create(&collage, &photos, &shapes, &folder, LONGEST)?;
                    // The collage is the desktop's picture where it
                    // is; the one kept for a photo set before goes
                    // once the desktop has taken this one.
                    let set = desktop.then(|| {
                        desktop::tell(&written, &kept, |picture| outside.set_desktop(picture))
                    });
                    std::io::Result::Ok((written, set))
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.end_busy(window, cx);
                match made {
                    Ok((written, set)) => {
                        view.close_screen(window, cx);
                        view.show_made(&written, window, cx);
                        if let Some(set) = set {
                            view.report_desktop(Ok((set, written)), window, cx);
                        }
                    }
                    Err(e) => view.error = Some(organise::file_error(&dir, &e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
