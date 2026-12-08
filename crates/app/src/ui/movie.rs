//! Picasa's Movie Maker: the settings, the slide's text and the photos to
//! choose from on the left, the slide on the right with the film strip
//! under it.
//!
//! The frames are drawn by the library, small for this screen as they
//! are large for the file. The file itself needs an encoder, which is a
//! program the computer may not have: see [`Outside::movie_encoder`].

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, FontWeight, ImageSource,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, TestSupportExt as _,
    WeakEntity, Window, div, img, px,
};
use image::RgbImage;
use mosaic_library::movie::{self, Encoder, Movie, Slide, Sync, Template, Text, Transition};
use mosaic_library::print;

use super::create::{CLIP_SIZE, Clip, MOVIES, choice, clip_grid, swatches};
use super::dialogs::note;
use super::*;

pub(super) const MAKING: &str = "status.movie";
/// The slide is drawn no larger than this for the screen.
const PREVIEW: (f32, f32) = (640., 420.);
/// How often the preview is drawn again while it plays.
const TICK: Duration = Duration::from_millis(80);
const STRIP_HEIGHT: f32 = 84.;
const BAR_HEIGHT: f32 = 40.;
/// The text sizes offered, as Picasa numbered its own; this many to the
/// frame's height is one.
const TEXT_SIZES: [u32; 7] = [24, 36, 48, 60, 72, 96, 120];
const TEXT_SCALE: f32 = 600.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Movie,
    Slide,
    Clips,
}

/// A slide of the film strip being dragged to another place in it.
#[derive(Clone)]
struct DraggedSlide(usize);

struct SlideGhost;

impl Render for SlideGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(CLIP_SIZE))
            .h(px(CLIP_SIZE * 0.75))
            .rounded(px(3.))
            .bg(color(ACCENT))
            .opacity(0.6)
    }
}

/// A movie as it was left: what Create Movie is given.
pub(super) struct Job {
    pub movie: Movie,
    pub photos: Vec<print::Photo>,
    pub title: String,
    pub encoder: Arc<dyn Encoder>,
}

/// How far a movie being written is, and the way to stop it.
#[derive(Default)]
pub(super) struct Progress {
    pub percent: AtomicU32,
    pub stop: AtomicBool,
}

/// What can write the movie as a file.
pub(super) enum Found {
    /// Not known yet: the computer is being asked.
    Looking,
    /// Nothing can.
    Nothing,
    Encoder(Arc<dyn Encoder>),
}

pub(super) struct MovieScreen {
    app: WeakEntity<MosaicApp>,
    /// Every photo that can be used; the slides go by their places here.
    pub(super) clips: Vec<Clip>,
    pub(super) movie: Movie,
    /// The movie and the photos offered for it as the screen opened
    /// with them: leaving asks first when they are no longer so.
    opened: (Movie, Vec<PathBuf>),
    /// The slide shown, and worked on in the Slide tab.
    pub(super) current: usize,
    pub(super) picked: Vec<usize>,
    pub(super) tab: Tab,
    pub(super) title: String,
    seconds: Entity<SliderState>,
    overlap: Entity<SliderState>,
    pub(super) text: Entity<InputState>,
    pub(super) preview: Option<Arc<RenderImage>>,
    preview_task: Option<Task<()>>,
    load_task: Option<Task<()>>,
    pub(super) playing: bool,
    play_task: Option<Task<()>>,
    /// Where the preview is in the movie, in seconds, while it plays.
    pub(super) time: f32,
    pub(super) encoder: Found,
    /// How long the audio track is, once measured.
    pub(super) audio_seconds: Option<f32>,
    /// Held so that leaving the screen stops them.
    tasks: Vec<Task<()>>,
    _subscriptions: [Subscription; 3],
}

fn transition_name(transition: Transition) -> SharedString {
    match transition {
        Transition::Cut => tr!("movie.cut"),
        Transition::Dissolve => tr!("movie.dissolve"),
        Transition::PanAndZoom => tr!("movie.pan_and_zoom"),
        Transition::Wipe => tr!("movie.wipe"),
        Transition::Circle => tr!("movie.circle"),
        Transition::Rectangle => tr!("movie.rectangle"),
    }
}

fn sync_name(sync: Sync) -> SharedString {
    match sync {
        Sync::TruncateAudio => tr!("movie.truncate_audio"),
        Sync::FitPhotos => tr!("movie.fit_photos"),
        Sync::LoopPhotos => tr!("movie.loop_photos"),
    }
}

fn template_name(template: Template) -> SharedString {
    match template {
        Template::Centered => tr!("movie.template_centered"),
        Template::Top => tr!("movie.template_top"),
        Template::Bottom => tr!("movie.template_bottom"),
        Template::LowerLeft => tr!("movie.template_lower_left"),
    }
}

fn dimensions_name((width, height): (u32, u32)) -> SharedString {
    let name = match height {
        720 => " (720p)",
        1080 => " (1080p)",
        _ => "",
    };
    format!("{width} × {height}{name}").into()
}

/// Minutes and seconds, as a player shows them.
fn clock(seconds: f32) -> String {
    let whole = seconds.max(0.).round() as u32;
    format!("{}:{:02}", whole / 60, whole % 60)
}

fn heading(text: SharedString) -> impl IntoElement {
    div()
        .mt_1()
        .font_weight(FontWeight::BOLD)
        .text_color(color(MUTED))
        .child(text)
}

impl MovieScreen {
    #[expect(
        clippy::too_many_arguments,
        reason = "what the app knows, handed over once"
    )]
    fn new(
        app: WeakEntity<MosaicApp>,
        photos: Vec<print::Photo>,
        settings: movie::Settings,
        title: String,
        cover: String,
        outside: Arc<dyn Outside>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let knob = |cx: &mut Context<Self>, min: f32, max: f32, step: f32, value: f32| {
            cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(value)
            })
        };
        let (shortest, longest) = (*movie::SECONDS.start(), *movie::SECONDS.end());
        let seconds = knob(cx, shortest, longest, 0.5, settings.seconds);
        let overlap = knob(cx, 0., 0.9, 0.05, settings.overlap);
        let text = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("movie.text_hint")));
        let subscriptions = [
            cx.subscribe_in(
                &seconds,
                window,
                |screen, _, event: &SliderEvent, window, cx| {
                    let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                    screen.movie.settings.seconds = value.end();
                    screen.refresh(window, cx);
                },
            ),
            cx.subscribe_in(
                &overlap,
                window,
                |screen, _, event: &SliderEvent, window, cx| {
                    let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
                    screen.movie.settings.overlap = value.end();
                    screen.refresh(window, cx);
                },
            ),
            cx.subscribe_in(
                &text,
                window,
                |screen, text, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let typed = text.read(cx).value().to_string();
                        screen.change_text(window, cx, |text| text.text = typed);
                    }
                },
            ),
        ];
        cx.on_release(|screen, cx| {
            let thumbs = screen.clips.drain(..).filter_map(|clip| clip.thumb);
            for image in thumbs.chain(screen.preview.take()) {
                cx.drop_image(image, None);
            }
        })
        .detach();
        // Finding the encoder runs a program: not while the window waits.
        let found = cx.spawn(async move |screen, cx| {
            let encoder = cx
                .background_spawn(async move { outside.movie_encoder() })
                .await;
            screen
                .update(cx, |screen, cx| {
                    screen.encoder = encoder.map_or(Found::Nothing, Found::Encoder);
                    cx.notify();
                })
                .ok();
        });
        // As Picasa's movies began: a slide with what they are of.
        let mut slides = vec![Slide {
            photo: None,
            text: Text {
                text: cover,
                ..Text::default()
            },
        }];
        slides.extend((0..photos.len()).map(|photo| Slide {
            photo: Some(photo),
            text: Text::default(),
        }));
        let movie = Movie { settings, slides };
        let offered = photos.iter().map(|photo| photo.path.clone()).collect();
        let mut screen = MovieScreen {
            app,
            opened: (movie.clone(), offered),
            clips: photos.into_iter().map(Clip::new).collect(),
            movie,
            current: 0,
            picked: Vec::new(),
            tab: Tab::Movie,
            title,
            seconds,
            overlap,
            text,
            preview: None,
            preview_task: None,
            load_task: None,
            playing: false,
            play_task: None,
            time: 0.,
            encoder: Found::Looking,
            audio_seconds: None,
            tasks: vec![found],
            _subscriptions: subscriptions,
        };
        screen.show_slide(0, window, cx);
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
    /// when the screen opened: the slides, their order and their text,
    /// the settings, the audio track, the photos to choose from. What
    /// is only looked at (the tab, the slide shown, playing) does not
    /// count, nor does a change that was taken back.
    pub(super) fn changed(&self) -> bool {
        let (movie, offered) = &self.opened;
        let clips = self.clips.iter().map(|clip| &clip.photo.path);
        self.movie != *movie || !clips.eq(offered)
    }

    pub(super) fn timing(&self) -> movie::Timing {
        self.movie.timing(self.audio_seconds)
    }

    /// The movie at the size the screen shows it, which is drawn the
    /// same and far sooner.
    fn small(&self) -> Movie {
        let mut movie = self.movie.clone();
        let (width, height) = (movie.settings.size.0 as f32, movie.settings.size.1 as f32);
        let scale = (PREVIEW.0 / width).min(PREVIEW.1 / height).min(1.);
        movie.settings.size = (
            ((width * scale).round() as u32).max(2),
            ((height * scale).round() as u32).max(2),
        );
        movie
    }

    /// What drawing a frame needs of the clips: the pictures and the
    /// captions, by the photos' numbers.
    fn pictures(&self) -> Vec<(Option<Arc<RgbImage>>, Option<String>)> {
        let clips = self.clips.iter();
        clips
            .map(|clip| (clip.proof.clone(), clip.photo.caption.clone()))
            .collect()
    }

    /// Draws the frame at `time`, or the current slide standing still,
    /// behind the window.
    fn draw(&mut self, time: Option<f32>, window: &mut Window, cx: &mut Context<Self>) {
        let (movie, pictures, current) = (self.small(), self.pictures(), self.current);
        let timing = self.timing();
        cx.notify();
        self.preview_task = Some(cx.spawn_in(window, async move |screen, cx| {
            let drawn = cx
                .background_spawn(async move {
                    let slide = |slide: usize| {
                        let photo = movie.slides.get(slide).and_then(|slide| slide.photo);
                        let (picture, caption) = photo
                            .and_then(|photo| pictures.get(photo))
                            .map_or((None, None), |(picture, caption)| {
                                (picture.as_deref(), caption.as_deref())
                            });
                        movie.draw(slide, picture, caption)
                    };
                    let frame = match time {
                        Some(time) => {
                            movie::frame(&movie, &timing, time, |index| Arc::new(slide(index)))
                        }
                        None => slide(current).at(0., None),
                    };
                    images::to_render_image(frame.into())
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

    /// Shows the current slide as it is now.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.playing {
            self.draw(None, window, cx);
        }
    }

    /// Goes to a slide, with its text in the Slide tab's field.
    pub(super) fn show_slide(&mut self, slide: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.pause(window, cx);
        self.current = slide.min(self.movie.slides.len().saturating_sub(1));
        let text = self.movie.slides.get(self.current);
        let text = text.map_or_default(|slide| slide.text.text.clone());
        if self.text.read(cx).value() != text {
            self.text
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
        self.refresh(window, cx);
    }

    /// Changes the text of the current slide, or how it looks.
    pub(super) fn change_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Text),
    ) {
        let Some(slide) = self.movie.slides.get_mut(self.current) else {
            return;
        };
        let before = slide.text.clone();
        change(&mut slide.text);
        if slide.text != before {
            self.refresh(window, cx);
        }
    }

    /// Changes a setting of the movie.
    pub(super) fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut movie::Settings),
    ) {
        change(&mut self.movie.settings);
        self.refresh(window, cx);
    }

    pub(super) fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.movie.slides.is_empty() || self.playing {
            return;
        }
        let timing = self.timing();
        // From the slide being looked at, once the one before has gone.
        self.time = if self.current == 0 {
            0.
        } else {
            timing.start(self.current) + timing.overlap
        };
        if self.time >= timing.total - 0.05 {
            self.time = 0.;
        }
        self.playing = true;
        self.play_task = Some(cx.spawn_in(window, async move |screen, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let more = screen.update_in(cx, Self::advance);
                if !more.unwrap_or(false) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    /// Moves the preview on by a tick; `false` at the movie's end.
    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.playing {
            return false;
        }
        let timing = self.timing();
        self.time += TICK.as_secs_f32();
        if self.time >= timing.total {
            self.playing = false;
            self.draw(None, window, cx);
            return false;
        }
        let moment = timing.at(self.time);
        // The slide coming in is the one to be at when it stops.
        let shown = moment.next.map_or(moment.slide, |(next, _, _)| next);
        self.current = shown % self.movie.slides.len().max(1);
        self.draw(Some(self.time), window, cx);
        true
    }

    pub(super) fn pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.playing {
            self.playing = false;
            self.play_task = None;
            self.draw(None, window, cx);
        }
    }

    /// Picasa's "Add a new text slide": one after the slide shown.
    pub(super) fn add_text_slide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = (self.current + 1).min(self.movie.slides.len());
        self.movie.slides.insert(at, Slide::default());
        self.tab = Tab::Slide;
        self.show_slide(at, window, cx);
    }

    /// Takes the slide shown out of the movie. Its photo stays among the
    /// clips.
    pub(super) fn remove_slide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current < self.movie.slides.len() {
            self.movie.slides.remove(self.current);
            self.show_slide(self.current, window, cx);
        }
    }

    /// Puts a slide where another is, which moves on with those after.
    pub(super) fn move_slide(
        &mut self,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.movie.slides.len();
        if from >= count || to >= count || from == to {
            return;
        }
        let slide = self.movie.slides.remove(from);
        self.movie.slides.insert(to, slide);
        self.show_slide(to, window, cx);
    }

    fn toggle_clip(&mut self, clip: usize, cx: &mut Context<Self>) {
        match self.picked.iter().position(|&picked| picked == clip) {
            Some(at) => drop(self.picked.remove(at)),
            None => self.picked.push(clip),
        }
        cx.notify();
    }

    fn in_movie(&self, clip: usize) -> bool {
        self.movie
            .slides
            .iter()
            .any(|slide| slide.photo == Some(clip))
    }

    /// The Clips tab's plus: a slide for each picked clip, after the
    /// last; for every clip without one when none is picked.
    pub(super) fn add_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut wanted = std::mem::take(&mut self.picked);
        if wanted.is_empty() {
            wanted = (0..self.clips.len())
                .filter(|&clip| !self.in_movie(clip))
                .collect();
        }
        wanted.sort_unstable();
        self.movie
            .slides
            .extend(wanted.into_iter().map(|clip| Slide {
                photo: Some(clip),
                text: Text::default(),
            }));
        self.refresh(window, cx);
    }

    /// The Clips tab's minus: the picked clips are no longer offered,
    /// nor in the movie.
    pub(super) fn drop_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut gone = std::mem::take(&mut self.picked);
        gone.sort_unstable();
        for clip in gone.into_iter().rev() {
            if clip >= self.clips.len() {
                continue;
            }
            if let Some(thumb) = self.clips.remove(clip).thumb {
                cx.drop_image(thumb, Some(window));
            }
            // The slides go by the clips' places, which have shifted.
            self.movie.slides.retain(|slide| slide.photo != Some(clip));
            for slide in &mut self.movie.slides {
                if let Some(photo) = &mut slide.photo
                    && *photo > clip
                {
                    *photo -= 1;
                }
            }
        }
        self.show_slide(self.current, window, cx);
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

    /// Takes a file as the audio track, or none, and has it measured:
    /// two of the ways to line the photos up with it go by its length.
    pub(super) fn set_audio(
        &mut self,
        audio: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.audio_seconds = None;
        self.movie.settings.audio.clone_from(&audio);
        self.refresh(window, cx);
        let (Some(audio), Found::Encoder(encoder)) = (audio, &self.encoder) else {
            return;
        };
        let encoder = encoder.clone();
        let measuring = cx.spawn_in(window, async move |screen, cx| {
            let track = audio.clone();
            let measured = cx
                .background_spawn(async move { encoder.audio_seconds(&track) })
                .await;
            screen
                .update_in(cx, |screen, window, cx| {
                    if screen.movie.settings.audio.as_ref() == Some(&audio) {
                        screen.audio_seconds = measured.ok();
                        screen.refresh(window, cx);
                    }
                })
                .ok();
        });
        self.tasks.push(measuring);
    }

    fn load_audio(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("movie.load")),
        });
        cx.spawn_in(window, async move |screen, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(audio) = paths.into_iter().next() else {
                return;
            };
            screen
                .update_in(cx, |screen, window, cx| {
                    screen.set_audio(Some(audio), window, cx);
                })
                .ok();
        })
        .detach();
    }

    pub(super) fn job(&self) -> Option<Job> {
        let Found::Encoder(encoder) = &self.encoder else {
            return None;
        };
        let encoder = encoder.clone();
        (!self.movie.slides.is_empty()).then(|| Job {
            movie: self.movie.clone(),
            photos: self.clips.iter().map(|clip| clip.photo.clone()).collect(),
            title: self.title.clone(),
            encoder,
        })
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

    /// The audio track: what it is, and how the photos go with it.
    fn render_audio(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = &self.movie.settings;
        let audio = settings.audio.as_deref().and_then(Path::file_name);
        let audio = audio.map_or_else(
            || tr!("movie.no_audio"),
            |name| SharedString::from(name.to_string_lossy().into_owned()),
        );
        let syncs = [Sync::TruncateAudio, Sync::FitPhotos, Sync::LoopPhotos];
        let syncs = syncs.map(|sync| (sync_name(sync), sync)).to_vec();
        let by_sync = cx.entity();
        v_flex()
            .gap_2()
            .child(heading(tr!("movie.audio")))
            .child(
                h_flex()
                    .gap_1()
                    .child(div().flex_1().min_w_0().truncate().child(audio))
                    .child(
                        Button::new("movie-load")
                            .small()
                            .label(tr!("movie.load"))
                            .on_click(cx.listener(|_, _: &ClickEvent, window, cx| {
                                Self::load_audio(window, cx);
                            })),
                    )
                    .child(
                        Button::new("movie-clear")
                            .small()
                            .label(tr!("movie.clear"))
                            .disabled(settings.audio.is_none())
                            .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                                screen.set_audio(None, window, cx);
                            })),
                    ),
            )
            .when(settings.audio.is_some(), |this| {
                this.child(choice(
                    "movie-sync",
                    sync_name(settings.sync),
                    syncs,
                    move |sync, window, cx| {
                        by_sync.update(cx, |screen, cx| {
                            screen.change(window, cx, |settings| settings.sync = sync);
                        });
                    },
                ))
            })
    }

    fn render_movie_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = &self.movie.settings;
        let screen = cx.entity();
        let transitions = Transition::ALL.map(|t| (transition_name(t), t)).to_vec();
        let sizes = movie::DIMENSIONS
            .map(|size| (dimensions_name(size), size))
            .to_vec();
        let (by_transition, by_size) = (screen.clone(), screen);
        let timing = self.timing();
        // Fitted to the audio, the photos' time is not the slider's.
        let fitted = settings.sync == Sync::FitPhotos && self.audio_seconds.is_some();
        let cut = settings.transition == Transition::Cut;
        v_flex()
            .gap_2()
            .child(self.render_audio(cx))
            .child(heading(tr!("movie.transition")))
            .child(choice(
                "movie-transition",
                transition_name(settings.transition),
                transitions,
                move |transition, window, cx| {
                    by_transition.update(cx, |screen, cx| {
                        screen.change(window, cx, |settings| settings.transition = transition);
                    });
                },
            ))
            .child(heading(tr!("movie.duration")))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(Slider::new(&self.seconds).disabled(fitted)),
                    )
                    .child(SharedString::from(format!("{:.1} s", timing.seconds))),
            )
            .child(heading(tr!("movie.overlap")))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(Slider::new(&self.overlap).disabled(cut)),
                    )
                    .child(SharedString::from(format!(
                        "{:.0}%",
                        if cut { 0. } else { settings.overlap * 100. }
                    ))),
            )
            .child(heading(tr!("movie.dimensions")))
            .child(choice(
                "movie-dimensions",
                dimensions_name(settings.size),
                sizes,
                move |size, window, cx| {
                    by_size.update(cx, |screen, cx| {
                        screen.change(window, cx, |settings| settings.size = size);
                    });
                },
            ))
            .child(
                Checkbox::new("movie-captions")
                    .label(tr!("collage.captions"))
                    .checked(settings.captions)
                    .on_click(cx.listener(|screen, checked: &bool, window, cx| {
                        let captions = *checked;
                        screen.change(window, cx, |settings| settings.captions = captions);
                    })),
            )
            .child(
                Checkbox::new("movie-full-frame")
                    .label(tr!("movie.full_frame"))
                    .checked(settings.full_frame)
                    .on_click(cx.listener(|screen, checked: &bool, window, cx| {
                        let full_frame = *checked;
                        screen.change(window, cx, |settings| settings.full_frame = full_frame);
                    })),
            )
            .into_any_element()
    }

    fn render_slide_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(slide) = self.movie.slides.get(self.current) else {
            return note(tr!("movie.no_slide"));
        };
        let text = &slide.text;
        let screen = cx.entity();
        let fonts = mosaic_library::text::families();
        let fonts = fonts
            .into_iter()
            .map(|family| (SharedString::from(family.clone()), family))
            .collect();
        let size = (text.size * TEXT_SCALE).round() as u32;
        let sizes = TEXT_SIZES
            .map(|size| (SharedString::from(size.to_string()), size))
            .to_vec();
        let templates = Template::ALL.map(|t| (template_name(t), t)).to_vec();
        let (by_font, by_size, by_template) = (screen.clone(), screen.clone(), screen.clone());
        let (by_colour, by_background) = (screen.clone(), screen);
        let style = |id: &'static str, label: &'static str, on: bool, flip: fn(&mut Text)| {
            Button::new(id)
                .small()
                .label(label)
                .when(on, ButtonVariants::primary)
                .selected(on)
                .on_click(cx.listener(move |screen, _: &ClickEvent, window, cx| {
                    screen.change_text(window, cx, flip);
                }))
        };
        v_flex()
            .gap_2()
            .child(Input::new(&self.text))
            .child(heading(tr!("movie.font")))
            .child(choice(
                "movie-font",
                text.font.clone().into(),
                fonts,
                move |font: String, window, cx| {
                    by_font.update(cx, |screen, cx| {
                        screen.change_text(window, cx, |text| text.font = font);
                    });
                },
            ))
            .child(
                h_flex()
                    .gap_1()
                    .child(choice(
                        "movie-text-size",
                        size.to_string().into(),
                        sizes,
                        move |size, window, cx| {
                            by_size.update(cx, |screen, cx| {
                                screen.change_text(window, cx, |text| {
                                    text.size = size as f32 / TEXT_SCALE;
                                });
                            });
                        },
                    ))
                    .child(style("movie-bold", "B", text.bold, |text| {
                        text.bold = !text.bold;
                    }))
                    .child(style("movie-italic", "I", text.italic, |text| {
                        text.italic = !text.italic;
                    })),
            )
            .child(heading(tr!("text.fill")))
            .child(swatches(
                "movie-colour",
                Some(text.colour),
                move |colour, window, cx| {
                    by_colour.update(cx, |screen, cx| {
                        screen.change_text(window, cx, |text| text.colour = colour);
                    });
                },
            ))
            // A photo is its slide's background.
            .when(slide.photo.is_none(), |this| {
                this.child(heading(tr!("movie.background"))).child(swatches(
                    "movie-background",
                    Some(text.background),
                    move |colour, window, cx| {
                        by_background.update(cx, |screen, cx| {
                            screen.change_text(window, cx, |text| text.background = colour);
                        });
                    },
                ))
            })
            .child(heading(tr!("movie.template")))
            .child(choice(
                "movie-template",
                template_name(text.template),
                templates,
                move |template, window, cx| {
                    by_template.update(cx, |screen, cx| {
                        screen.change_text(window, cx, |text| text.template = template);
                    });
                },
            ))
            .into_any_element()
    }

    fn render_clips_tab(&self, cx: &mut Context<Self>) -> AnyElement {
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
                            .icon(Glyph::Minus)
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
                                screen.pause(window, cx);
                                screen.ask_app(window, cx, MosaicApp::get_more);
                            })),
                    ),
            )
            .child(clip_grid(
                &self.clips,
                &self.picked,
                &(0..self.clips.len())
                    .map(|clip| self.in_movie(clip))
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
        let no_encoder = matches!(self.encoder, Found::Nothing);
        let ready = self.job().is_some();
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
                        "movie-tab-movie",
                        tr!("movie.tab_movie"),
                        Tab::Movie,
                    ))
                    .child(tab_button(
                        "movie-tab-slide",
                        tr!("movie.tab_slide"),
                        Tab::Slide,
                    ))
                    .child(tab_button(
                        "movie-tab-clips",
                        tr!("create.clips"),
                        Tab::Clips,
                    )),
            )
            .child(match tab {
                Tab::Movie => self.render_movie_tab(cx),
                Tab::Slide => self.render_slide_tab(cx),
                Tab::Clips => self.render_clips_tab(cx),
            })
            .child(div().flex_1())
            .when(no_encoder, |this| this.child(note(tr!("movie.no_encoder"))))
            .child(
                Button::new("movie-create")
                    .primary()
                    .label(tr!("movie.create"))
                    .disabled(!ready)
                    .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                        screen.pause(window, cx);
                        if let Some(job) = screen.job() {
                            screen.ask_app(window, cx, move |app, window, cx| {
                                app.create_movie(job, window, cx);
                            });
                        }
                    })),
            )
            .child(
                Button::new("movie-close")
                    .label(tr!("dialog.close"))
                    .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                        screen.ask_app(window, cx, MosaicApp::leave_screen);
                    })),
            )
    }

    /// The buttons between the slide and the film strip.
    fn render_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (glyph, hint) = if self.playing {
            (Glyph::Pause, tr!("show.pause"))
        } else {
            (Glyph::Play, tr!("show.play"))
        };
        let timing = self.timing();
        let at = if self.playing {
            self.time
        } else {
            timing.start(self.current)
        };
        let none = self.movie.slides.is_empty();
        h_flex()
            .h(px(BAR_HEIGHT))
            .px_2()
            .gap_1()
            .flex_shrink_0()
            .child(
                Button::new("movie-play")
                    .small()
                    .icon(glyph)
                    .tooltip(hint)
                    .disabled(none)
                    .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                        if screen.playing {
                            screen.pause(window, cx);
                        } else {
                            screen.play(window, cx);
                        }
                    })),
            )
            .child(
                Button::new("movie-add-text")
                    .small()
                    .icon(Glyph::Plus)
                    .tooltip(tr!("movie.add_text_slide"))
                    .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                        screen.add_text_slide(window, cx);
                    })),
            )
            .child(
                Button::new("movie-remove")
                    .small()
                    .icon(Glyph::Close)
                    .tooltip(tr!("movie.remove_slide"))
                    .disabled(none)
                    .on_click(cx.listener(|screen, _: &ClickEvent, window, cx| {
                        screen.remove_slide(window, cx);
                    })),
            )
            .child(div().flex_1())
            .child(div().text_size(px(12.)).child(SharedString::from(format!(
                "{} / {}",
                clock(at),
                clock(timing.total)
            ))))
    }

    fn render_strip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let cells = self.movie.slides.iter().enumerate().map(|(index, slide)| {
            let ring = if index == self.current {
                ACCENT
            } else {
                CHROME_DARK
            };
            let clip = slide.photo.and_then(|photo| self.clips.get(photo));
            let picture = if let Some(clip) = clip {
                clip.picture(CLIP_SIZE)
            } else {
                let [red, green, blue] = slide.text.background.map(u32::from);
                let [r, g, b] = slide.text.colour.map(u32::from);
                div()
                    .w(px(CLIP_SIZE))
                    .h(px(CLIP_SIZE * 0.75))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui_kit::rgb(red << 16 | green << 8 | blue))
                    .text_color(gpui_kit::rgb(r << 16 | g << 8 | b))
                    .font_weight(FontWeight::BOLD)
                    .child("T")
                    .into_any_element()
            };
            div()
                .id(("slide", index))
                .flex_none()
                .p(px(2.))
                .border_2()
                .border_color(color(ring))
                .rounded(px(3.))
                .cursor_pointer()
                .child(picture)
                .on_click(cx.listener(move |screen, _: &ClickEvent, window, cx| {
                    screen.show_slide(index, window, cx);
                }))
                .on_drag(DraggedSlide(index), |_, _, _, cx| cx.new(|_| SlideGhost))
                .drag_over::<DraggedSlide>(|style, _, _, _| style.border_color(color(STAR)))
                .on_drop(
                    cx.listener(move |screen, dragged: &DraggedSlide, window, cx| {
                        screen.move_slide(dragged.0, index, window, cx);
                    }),
                )
                .test_support()
        });
        h_flex()
            .id("movie-strip")
            .h(px(STRIP_HEIGHT))
            .px_2()
            .gap_1()
            .flex_shrink_0()
            .items_center()
            .overflow_x_scroll()
            .bg(color(CHROME_DARK))
            .border_t_1()
            .border_color(color(BORDER))
            .children(cells.collect::<Vec<_>>())
    }

    fn render_slide(&self, window: &Window) -> impl IntoElement + use<> {
        let viewport = window.viewport_size();
        let room_width = f32::from(viewport.width) - create::PANEL_WIDTH - 32.;
        let room_height =
            f32::from(viewport.height) - BAR_HEIGHT - STRIP_HEIGHT - STATUS_HEIGHT - 32.;
        let (width, height) = self.movie.settings.size;
        let shape = width as f32 / height.max(1) as f32;
        let shown_height = room_height.min(room_width / shape).max(40.);
        div()
            .id("movie-slide")
            .flex_none()
            .w(px(shown_height * shape))
            .h(px(shown_height))
            .bg(gpui_kit::rgb(0x000000))
            .children(self.preview.clone().map(|preview| {
                img(ImageSource::Render(preview))
                    .size_full()
                    .object_fit(ObjectFit::Fill)
            }))
            .test_support()
    }
}

impl Render for MovieScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .id("movie-screen")
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(self.render_panel(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .bg(color(VIEWER))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.render_slide(window)),
                    )
                    .child(self.render_bar(cx))
                    .child(self.render_strip(cx)),
            )
    }
}

/// A name a movie's file can have on any system.
fn file_name(title: &str) -> String {
    let name = export::folder_name(title);
    if name.is_empty() {
        "Movie".to_owned()
    } else {
        name
    }
}

impl MosaicApp {
    /// Picasa's Create > Movie > From Selection.
    pub(super) fn movie_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.ordered_targets();
        if targets.is_empty() || self.busy || self.creating() {
            return;
        }
        let (photos, held_back) = self.drawable(&targets);
        let title = self.selection_title().unwrap_or_default();
        // What the photos are of, and from when: the first one's day.
        let day = model::format_date(self.library.info(targets[0]).date.date());
        let cover = if title.is_empty() {
            day
        } else {
            format!("{title}, {day}")
        };
        self.close_viewer(window, cx);
        self.error = held_back.into_iter().next();
        let settings = self.settings.create.movie.clone();
        let (app, outside) = (cx.entity().downgrade(), self.outside.clone());
        let made =
            cx.new(|cx| MovieScreen::new(app, photos, settings, title, cover, outside, window, cx));
        self.create.screen = Some(create::Screen::Movie(made));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Writes the movie off the UI thread, then says where it is.
    pub(super) fn create_movie(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.project_dir(MOVIES).filter(|_| !self.busy) else {
            return;
        };
        let mut remembered = job.movie.settings.clone();
        remembered.audio = None;
        self.settings.create.movie = remembered;
        self.save_settings();
        self.busy = true;
        self.busy_with = MAKING;
        self.error = None;
        let progress = Arc::new(Progress::default());
        self.create.movie_progress = Some(progress.clone());
        cx.notify();
        // The status bar says how far it is.
        let watching = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                if view.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        cx.spawn_in(window, async move |view, cx| {
            let folder = dir.clone();
            let written = cx
                .background_spawn(async move {
                    let name = file_name(&job.title);
                    let told = |done: usize, of: usize| {
                        let percent = (done * 100 / of.max(1)) as u32;
                        progress.percent.store(percent, Ordering::Relaxed);
                        !progress.stop.load(Ordering::Relaxed)
                    };
                    let (movie, photos, encoder) = (&job.movie, &job.photos, &*job.encoder);
                    movie::write(movie, photos, encoder, &folder, &name, movie::FPS, told)
                })
                .await;
            drop(watching);
            view.update_in(cx, |view, window, cx| {
                view.create.movie_progress = None;
                view.end_busy(window, cx);
                match written {
                    Ok(report) => {
                        view.close_screen(window, cx);
                        view.report_movie(&report, window, cx);
                    }
                    // Stopped by the user: nothing to tell them.
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => view.error = Some(t!("error.movie", error = e).into_owned()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn report_movie(
        &mut self,
        report: &movie::Report,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = report.path.display();
        let length = clock(report.seconds);
        let mut lines = vec![t!("movie.done", file = file, length = length).into_owned()];
        for (path, error) in &report.failed {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            lines.push(t!("error.file", file = file, error = error).into_owned());
        }
        let shown = Some((tr!("movie.play"), report.path.clone()));
        // Among the photos like any other video, as Picasa's were.
        self.show_made(&report.path, window, cx);
        self.report_dialog(tr!("movie.title"), lines, shown, window, cx);
    }

    /// The button that gives up on a movie being written, for the
    /// status bar.
    pub(super) fn render_movie_stop(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let progress = self.create.movie_progress.clone()?;
        Some(
            Button::new("movie-stop")
                .xsmall()
                .label(tr!("movie.stop"))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, _| {
                    progress.stop.store(true, Ordering::Relaxed);
                }))
                .into_any_element(),
        )
    }
}
