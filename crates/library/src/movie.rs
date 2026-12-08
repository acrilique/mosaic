//! Picasa's Movie Maker: photos shown one after another, with text and a
//! transition between them, written as a video.
//!
//! Every frame is drawn here, the same for the preview and for the file.
//! Turning frames into a video file is left to an [`Encoder`]: the one
//! there is drives the `ffmpeg` program, if the computer has it. Nothing
//! that encodes video is built into this crate.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "frame sizes and times, small and never negative where they are cast"
)]

use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

use image::{Rgb, RgbImage, imageops};
use picasa_format::text::Align;
use picasa_format::{TextBlock, TextStyle};

use crate::export::create_new;
use crate::print::{Photo, proof};

/// The frame sizes Picasa's Dimensions list had.
pub const DIMENSIONS: [(u32, u32); 5] = [
    (320, 240),
    (640, 480),
    (1024, 768),
    (1280, 720),
    (1920, 1080),
];
/// Frames to a second of the written movie.
pub const FPS: u32 = 30;
/// The ends of the Slide Duration slider, in seconds.
pub const SECONDS: std::ops::RangeInclusive<f32> = 1.0..=10.0;
/// How much of a slide's time a transition may take.
const MOST_OVERLAP: f32 = 0.9;
/// How much larger a photo gets while Pan and Zoom shows it.
const ZOOM: f32 = 0.12;
/// A caption's height, as a part of the frame's.
const CAPTION: f32 = 0.05;
/// What is left clear of text along every edge, as a part of the
/// frame's width at the sides and of its height above and below.
const MARGIN: f32 = 0.06;
/// How much of the frame's height a photo's caption may take.
const CAPTION_ROOM: f32 = 0.3;
/// How much smaller text is tried each time it has no room.
const SMALLER: f32 = 0.92;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transition {
    Cut,
    Dissolve,
    #[default]
    PanAndZoom,
    Wipe,
    Circle,
    Rectangle,
}

impl Transition {
    pub const ALL: [Transition; 6] = [
        Transition::Cut,
        Transition::Dissolve,
        Transition::PanAndZoom,
        Transition::Wipe,
        Transition::Circle,
        Transition::Rectangle,
    ];
}

/// Picasa's three ways to line the photos up with the audio track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sync {
    /// The music is cut off where the movie ends.
    #[default]
    TruncateAudio,
    /// Every photo is shown for as long as makes them fill the music.
    FitPhotos,
    /// The photos are shown again from the first until the music ends.
    LoopPhotos,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub transition: Transition,
    /// How long each slide is shown, in seconds.
    pub seconds: f32,
    /// How much of that time the slide shares with the next, 0 to 1.
    pub overlap: f32,
    pub size: (u32, u32),
    /// Whether the photos' captions are written at their foot.
    pub captions: bool,
    /// Whether photos fill the frame, losing their edges, or are shown
    /// whole with black beside them.
    pub full_frame: bool,
    pub audio: Option<PathBuf>,
    pub sync: Sync,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            transition: Transition::default(),
            seconds: 4.0,
            overlap: 0.5,
            size: DIMENSIONS[1],
            captions: false,
            full_frame: false,
            audio: None,
            sync: Sync::default(),
        }
    }
}

/// Where a slide's text goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Template {
    #[default]
    Centered,
    Top,
    Bottom,
    LowerLeft,
}

impl Template {
    pub const ALL: [Template; 4] = [
        Template::Centered,
        Template::Top,
        Template::Bottom,
        Template::LowerLeft,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub text: String,
    pub font: String,
    /// The height of a line, as a part of the frame's.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub colour: [u8; 3],
    /// What a slide without a photo is filled with.
    pub background: [u8; 3],
    pub template: Template,
}

impl Default for Text {
    fn default() -> Self {
        Text {
            text: String::new(),
            font: crate::text::default_family(),
            size: 0.1,
            bold: false,
            italic: false,
            colour: [255; 3],
            background: [0; 3],
            template: Template::default(),
        }
    }
}

/// A slide: a photo, by its number, or none for a slide of text alone.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Slide {
    pub photo: Option<usize>,
    pub text: Text,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Movie {
    pub settings: Settings,
    pub slides: Vec<Slide>,
}

/// When each slide is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timing {
    /// How long a slide is shown.
    pub seconds: f32,
    /// How long two slides are shown together.
    pub overlap: f32,
    /// How many slides are shown, counting those shown again.
    pub shown: usize,
    pub total: f32,
}

/// What is on the screen at one time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    /// Which of the slides shown, and how far through its time it is.
    pub slide: usize,
    pub through: f32,
    /// The slide coming in over it, how far in it is, and how far
    /// through its own time.
    pub next: Option<(usize, f32, f32)>,
}

impl Timing {
    fn step(&self) -> f32 {
        self.seconds - self.overlap
    }

    /// When the slide shown `index`th comes on.
    #[must_use]
    pub fn start(&self, index: usize) -> f32 {
        index as f32 * self.step()
    }

    #[must_use]
    pub fn at(&self, time: f32) -> Moment {
        let last = self.shown.saturating_sub(1);
        let time = time.clamp(0.0, self.total);
        let slide = ((time / self.step()) as usize).min(last);
        let since = time - self.start(slide);
        let through = |slide: usize| ((time - self.start(slide)) / self.seconds).clamp(0.0, 1.0);
        if slide > 0 && since < self.overlap {
            Moment {
                slide: slide - 1,
                through: through(slide - 1),
                next: Some((slide, since / self.overlap, through(slide))),
            }
        } else {
            Moment {
                slide,
                through: through(slide),
                next: None,
            }
        }
    }
}

impl Movie {
    /// When the slides are shown; `audio` is how long the audio track
    /// is, if there is one and it was measured.
    #[must_use]
    pub fn timing(&self, audio: Option<f32>) -> Timing {
        let settings = &self.settings;
        let count = self.slides.len();
        let share = if settings.transition == Transition::Cut {
            0.0
        } else {
            settings.overlap.clamp(0.0, MOST_OVERLAP)
        };
        let total = |seconds: f32, shown: usize| {
            let shown = shown as f32;
            shown * seconds - (shown - 1.0).max(0.0) * seconds * share
        };
        let mut seconds = settings.seconds.clamp(*SECONDS.start(), *SECONDS.end());
        let mut shown = count;
        match (audio.filter(|length| *length > 0.0), settings.sync) {
            (Some(length), Sync::FitPhotos) if count > 0 => {
                seconds = length / total(1.0, count);
            }
            (Some(length), Sync::LoopPhotos) if count > 0 => {
                // The first slide's whole time, and a step for each more.
                let step = seconds * (1.0 - share);
                shown = (((length - seconds) / step).ceil().max(0.0) as usize + 1).max(count);
            }
            _ => {}
        }
        let whole = total(seconds, shown);
        Timing {
            seconds,
            overlap: seconds * share,
            shown,
            total: match (audio, settings.sync) {
                (Some(length), Sync::LoopPhotos) if count > 0 && length > 0.0 => length.min(whole),
                _ => whole,
            },
        }
    }

    fn block(&self, slide: &Slide) -> Option<TextBlock> {
        let text = &slide.text;
        if text.text.trim().is_empty() {
            return None;
        }
        let mut style = TextStyle::default();
        style.set_bold(text.bold);
        style.set_italic(text.italic);
        let [red, green, blue] = text.colour.map(u32::from);
        style.fill = 0xff00_0000 | red << 16 | green << 8 | blue;
        // An outline in the colour furthest from the text's, thin: the
        // text has to show on any photo.
        let light = red + green + blue > 382;
        style.outline = if light { 0xff00_0000 } else { 0xffff_ffff };
        style.outline_width = 0.25;
        style.set_align(if text.template == Template::LowerLeft {
            Align::Left
        } else {
            Align::Center
        });
        let mut block = TextBlock {
            text: text.text.trim().to_owned(),
            font: text.font.clone(),
            x: 0.0,
            y: 0.0,
            size: text.size.clamp(0.02, 0.5),
            rotation: 0.0,
            style,
        };
        let room = (1.0 - 2.0 * MARGIN, 1.0 - 2.0 * MARGIN);
        let (text_width, text_height) = fit(&mut block, self.settings.size, room)?;
        let centred = (1.0 - text_width) / 2.0;
        (block.x, block.y) = match text.template {
            Template::Centered => (centred, (1.0 - text_height) / 2.0),
            Template::Top => (centred, MARGIN),
            Template::Bottom => (centred, 1.0 - MARGIN - text_height),
            Template::LowerLeft => (MARGIN, 1.0 - MARGIN - text_height),
        };
        Some(block)
    }

    /// Draws a slide as it is when it stands still: `picture` is its
    /// photo, as read, and `caption` the photo's caption.
    #[must_use]
    pub fn draw(&self, slide: usize, picture: Option<&RgbImage>, caption: Option<&str>) -> Drawn {
        let (width, height) = self.settings.size;
        let Some(slide) = self.slides.get(slide) else {
            return Drawn {
                frame: RgbImage::new(width, height),
                texts: Vec::new(),
            };
        };
        let ground = if slide.photo.is_some() {
            [0; 3]
        } else {
            slide.text.background
        };
        let mut frame = RgbImage::from_pixel(width, height, Rgb(ground));
        if let Some(picture) = picture.filter(|p| p.width() > 0 && p.height() > 0) {
            let across = width as f32 / picture.width() as f32;
            let down = height as f32 / picture.height() as f32;
            let scale = if self.settings.full_frame {
                across.max(down)
            } else {
                across.min(down)
            };
            let fitted = imageops::resize(
                picture,
                ((picture.width() as f32 * scale).round() as u32).max(1),
                ((picture.height() as f32 * scale).round() as u32).max(1),
                imageops::FilterType::Triangle,
            );
            let left = (i64::from(width) - i64::from(fitted.width())) / 2;
            let top = (i64::from(height) - i64::from(fitted.height())) / 2;
            imageops::replace(&mut frame, &fitted, left, top);
        }
        let mut texts: Vec<TextBlock> = self.block(slide).into_iter().collect();
        let caption = caption.map(str::trim).filter(|text| !text.is_empty());
        if self.settings.captions
            && slide.photo.is_some()
            && let Some(caption) = caption
        {
            let mut block = TextBlock {
                text: caption.replace('\n', " "),
                font: crate::text::default_family(),
                x: 0.0,
                y: 0.0,
                size: CAPTION,
                rotation: 0.0,
                style: TextStyle {
                    outline_width: 0.25,
                    ..TextStyle::default()
                },
            };
            let room = (1.0 - 2.0 * MARGIN, CAPTION_ROOM);
            if let Some((text_width, text_height)) = fit(&mut block, self.settings.size, room) {
                block.x = (1.0 - text_width) / 2.0;
                block.y = 1.0 - 0.6 * CAPTION - text_height;
                texts.push(block);
            }
        }
        Drawn { frame, texts }
    }
}

/// Makes text fit a part of the frame: `room` is how much of the
/// frame's width and height it may take. The text is broken into lines
/// between its words; if the lines are then too many, or a word alone is
/// too long, it is made smaller and broken again, until all of it has
/// room. Gives how much of the frame's width and height it takes.
///
/// Everything is worked out in lines' heights and parts of the frame,
/// never in pixels: the same text is broken at the same words whatever
/// size the frame is drawn at, small for the screen or large for the
/// file.
fn fit(block: &mut TextBlock, frame: (u32, u32), room: (f32, f32)) -> Option<(f32, f32)> {
    let paragraphs: Vec<Vec<&str>> = block
        .text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|words| !words.is_empty())
        .collect();
    let words: Vec<&str> = paragraphs.iter().flatten().copied().collect();
    let setting = crate::text::setting(block, &words)?;
    // The frame's width in frame heights: a line's height is a part of
    // the frame's height.
    let shape = frame.0.max(1) as f32 / frame.1.max(1) as f32;
    let mut size = block.size;
    // Far more tries than any text needs: each makes it a twelfth
    // smaller at least.
    for _ in 0..200 {
        // In lines' heights, less the outline on both sides.
        let across = room.0 * shape / size - 2.0 * setting.outline;
        let down = room.1 / size - 2.0 * setting.outline;
        let mut lines: Vec<(usize, usize, f32)> = Vec::new();
        let mut first = 0;
        for paragraph in &paragraphs {
            let mut line = (first, first, 0.0f32);
            for word in first..first + paragraph.len() {
                let longer = line.2 + setting.space + setting.widths[word];
                if line.1 > line.0 && longer <= across {
                    line = (line.0, word + 1, longer);
                } else {
                    if line.1 > line.0 {
                        lines.push(line);
                    }
                    line = (word, word + 1, setting.widths[word]);
                }
            }
            lines.push(line);
            first += paragraph.len();
        }
        let widest = lines.iter().map(|line| line.2).fold(0.0, f32::max);
        let tall = 1.0 + (lines.len() - 1) as f32 * setting.advance;
        if widest <= across && tall <= down {
            let broken: Vec<String> = lines
                .iter()
                .map(|&(from, to, _)| words[from..to].join(" "))
                .collect();
            block.text = broken.join("\n");
            block.size = size;
            return Some((widest * size / shape, tall * size));
        }
        // A word that has no room on a line of its own never will at
        // this size: straight to the size at which it has.
        let for_widest = if widest > across && across > 0.0 {
            across / widest
        } else {
            1.0
        };
        size *= for_widest.min(SMALLER);
    }
    None
}

/// A slide drawn: its picture in the frame, and the text over it. They
/// are kept apart because Pan and Zoom moves the picture under the text.
#[derive(Debug, Clone)]
pub struct Drawn {
    frame: RgbImage,
    texts: Vec<TextBlock>,
}

impl Drawn {
    /// The slide `through` its time (0 to 1). `moving` is which way Pan
    /// and Zoom takes it, by the slide's number; `None` holds it still.
    #[must_use]
    pub fn at(&self, through: f32, moving: Option<usize>) -> RgbImage {
        let mut frame = match moving {
            Some(number) => pan_and_zoom(&self.frame, through, number),
            None => self.frame.clone(),
        };
        crate::text::draw(&mut frame, &self.texts);
        frame
    }
}

/// The picture a little larger and a little aside, more so the further
/// `through`: every other slide closes in, the others draw back.
fn pan_and_zoom(picture: &RgbImage, through: f32, number: usize) -> RgbImage {
    let through = through.clamp(0.0, 1.0);
    let amount = if number.is_multiple_of(2) {
        through
    } else {
        1.0 - through
    };
    let zoom = 1.0 + ZOOM * amount;
    let (width, height) = (picture.width() as f32, picture.height() as f32);
    let (shown_width, shown_height) = (width / zoom, height / zoom);
    // Towards one of the four corners, in turn.
    let aside = |way: bool| if way { 0.8 } else { 0.2 };
    let left = (width - shown_width) * aside(number % 4 < 2);
    let top = (height - shown_height) * aside(number % 4 == 1 || number % 4 == 2);
    let source = picture.as_raw();
    let stride = picture.width() as usize * 3;
    let (last_x, last_y) = (picture.width() - 1, picture.height() - 1);
    RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        // Between pixels, or the picture would move in jerks.
        let sx = (left + (x as f32 + 0.5) / zoom - 0.5).clamp(0.0, last_x as f32);
        let sy = (top + (y as f32 + 0.5) / zoom - 0.5).clamp(0.0, last_y as f32);
        let (x0, y0) = (sx as u32, sy as u32);
        let (x1, y1) = ((x0 + 1).min(last_x), (y0 + 1).min(last_y));
        let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
        let pixel = |x: u32, y: u32| {
            let at = y as usize * stride + x as usize * 3;
            [source[at], source[at + 1], source[at + 2]].map(f32::from)
        };
        let (a, b, c, d) = (pixel(x0, y0), pixel(x1, y0), pixel(x0, y1), pixel(x1, y1));
        Rgb(std::array::from_fn(|channel| {
            let upper = a[channel] + (b[channel] - a[channel]) * fx;
            let lower = c[channel] + (d[channel] - c[channel]) * fx;
            (upper + (lower - upper) * fy).round() as u8
        }))
    })
}

/// One slide giving way to the next: `progress` runs from 0, all `from`,
/// to 1, all `to`. Both must be of one size.
#[must_use]
pub fn blend(from: &RgbImage, to: &RgbImage, transition: Transition, progress: f32) -> RgbImage {
    let progress = progress.clamp(0.0, 1.0);
    let (width, height) = (from.width() as f32, from.height() as f32);
    let (dx, dy) = (width / 2.0, height / 2.0);
    let covered = |x: u32, y: u32| {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        match transition {
            Transition::Cut => progress >= 0.5,
            Transition::Wipe => x < progress * width,
            Transition::Circle => (x - dx).hypot(y - dy) < progress * dx.hypot(dy),
            Transition::Rectangle => {
                (x - dx).abs() < progress * dx && (y - dy).abs() < progress * dy
            }
            Transition::Dissolve | Transition::PanAndZoom => false,
        }
    };
    let mixed = matches!(transition, Transition::Dissolve | Transition::PanAndZoom);
    let weight = (progress * 256.0).round() as u32;
    RgbImage::from_fn(from.width(), from.height(), |x, y| {
        let (old, new) = (from.get_pixel(x, y), to.get_pixel(x, y));
        if mixed {
            Rgb(std::array::from_fn(|channel| {
                let (old, new) = (u32::from(old[channel]), u32::from(new[channel]));
                ((old * (256 - weight) + new * weight) >> 8) as u8
            }))
        } else if covered(x, y) {
            *new
        } else {
            *old
        }
    })
}

/// Draws the frame at `time`. `drawn` gives the slide with a number, as
/// [`Movie::draw`] made it.
pub fn frame(
    movie: &Movie,
    timing: &Timing,
    time: f32,
    mut drawn: impl FnMut(usize) -> Arc<Drawn>,
) -> RgbImage {
    let count = movie.slides.len().max(1);
    let moment = timing.at(time);
    let moving = |shown: usize| {
        (movie.settings.transition == Transition::PanAndZoom
            && movie
                .slides
                .get(shown % count)
                .is_some_and(|slide| slide.photo.is_some()))
        .then_some(shown)
    };
    let current = drawn(moment.slide % count).at(moment.through, moving(moment.slide));
    match moment.next {
        Some((next, progress, through)) => {
            let coming = drawn(next % count).at(through, moving(next));
            blend(&current, &coming, movie.settings.transition, progress)
        }
        None => current,
    }
}

/// What a movie is to be written as.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub size: (u32, u32),
    pub fps: u32,
    pub seconds: f32,
    pub audio: Option<PathBuf>,
}

/// Turns frames into a video file.
pub trait Encoder: Send + std::marker::Sync {
    /// What the files it writes end in, without the dot.
    fn extension(&self) -> &'static str;
    /// How long an audio file plays, in seconds.
    fn audio_seconds(&self, audio: &Path) -> io::Result<f32>;
    /// Begins a video in the file `to`, which is there already, empty.
    fn start(&self, spec: &Spec, to: &Path) -> io::Result<Box<dyn Sink>>;
}

/// A video being written: takes its frames in order, each as rows of
/// red, green and blue bytes.
pub trait Sink {
    fn frame(&mut self, pixels: &[u8]) -> io::Result<()>;
    fn finish(self: Box<Self>) -> io::Result<()>;
}

/// The `ffmpeg` program, which this crate does not come with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ffmpeg {
    program: PathBuf,
    /// The H.264 encoder this build of it has, or failing that MPEG-4.
    codec: String,
}

/// The video encoders to look for, the best first. Builds of ffmpeg
/// differ in which they have, for reasons of licence.
const CODECS: [&str; 4] = ["libx264", "libopenh264", "h264_videotoolbox", "mpeg4"];

fn pick_codec(encoders: &str) -> Option<&'static str> {
    let listed: Vec<&str> = encoders
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect();
    CODECS.into_iter().find(|codec| listed.contains(codec))
}

/// Reads "Duration: 00:03:25.48" out of what ffmpeg says of a file.
pub(crate) fn parse_duration(said: &str) -> Option<f32> {
    let (_, rest) = said.split_once("Duration: ")?;
    let clock = rest.split([',', ' ', '\n']).next()?;
    let mut parts = clock.split(':');
    let hours: f32 = parts.next()?.parse().ok()?;
    let minutes: f32 = parts.next()?.parse().ok()?;
    let seconds: f32 = parts.next()?.parse().ok()?;
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

impl Ffmpeg {
    /// The ffmpeg found by the name `program` (looked for on the PATH)
    /// or at that path, if it runs and can encode video.
    #[must_use]
    pub fn find(program: &Path) -> Option<Self> {
        let output = Command::new(program)
            .args(["-hide_banner", "-encoders"])
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        let codec = pick_codec(&String::from_utf8_lossy(&output.stdout))?;
        Some(Ffmpeg {
            program: program.to_owned(),
            codec: codec.to_owned(),
        })
    }

    fn arguments(&self, spec: &Spec, to: &Path) -> Vec<std::ffi::OsString> {
        let mut arguments: Vec<std::ffi::OsString> = Vec::new();
        let mut add = |values: &[&str]| arguments.extend(values.iter().map(Into::into));
        let size = format!("{}x{}", spec.size.0, spec.size.1);
        add(&["-hide_banner", "-loglevel", "error", "-y"]);
        add(&["-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &size]);
        add(&["-r", &spec.fps.to_string(), "-i", "-"]);
        if let Some(audio) = &spec.audio {
            arguments.extend(["-i".into(), audio.as_os_str().to_owned()]);
        }
        let mut add = |values: &[&str]| arguments.extend(values.iter().map(Into::into));
        add(&["-map", "0:v:0"]);
        if spec.audio.is_some() {
            add(&["-map", "1:a:0", "-c:a", "aac", "-b:a", "192k"]);
        }
        add(&["-c:v", &self.codec]);
        match self.codec.as_str() {
            "libx264" => add(&["-preset", "medium", "-crf", "20"]),
            "mpeg4" => add(&["-q:v", "3"]),
            _ => add(&["-b:v", "6M"]),
        }
        // What every player reads; and the index first, for a movie that
        // is played while it is still being copied.
        add(&["-pix_fmt", "yuv420p", "-movflags", "+faststart"]);
        add(&["-t", &format!("{:.3}", spec.seconds), "-f", "mp4"]);
        arguments.push(to.into());
        arguments
    }
}

impl Encoder for Ffmpeg {
    fn extension(&self) -> &'static str {
        "mp4"
    }

    fn audio_seconds(&self, audio: &Path) -> io::Result<f32> {
        // With nothing to write it fails, having said what the file is.
        let output = Command::new(&self.program)
            .arg("-hide_banner")
            .arg("-i")
            .arg(audio)
            .stdin(Stdio::null())
            .output()?;
        parse_duration(&String::from_utf8_lossy(&output.stderr)).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} is not an audio file ffmpeg can read", audio.display()),
            )
        })
    }

    fn start(&self, spec: &Spec, to: &Path) -> io::Result<Box<dyn Sink>> {
        let child = Command::new(&self.program)
            .args(self.arguments(spec, to))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        Ok(Box::new(Running { child }))
    }
}

struct Running {
    child: Child,
}

impl Running {
    /// What ffmpeg said went wrong, once it has ended.
    fn complaint(&mut self) -> io::Error {
        let mut said = String::new();
        if let Some(mut stderr) = self.child.stderr.take() {
            let _ = stderr.read_to_string(&mut said);
        }
        let said = said.trim();
        io::Error::other(if said.is_empty() {
            "ffmpeg stopped".to_owned()
        } else {
            said.lines().last().unwrap_or(said).to_owned()
        })
    }
}

impl Sink for Running {
    fn frame(&mut self, pixels: &[u8]) -> io::Result<()> {
        let written = match &mut self.child.stdin {
            Some(stdin) => stdin.write_all(pixels),
            None => return Err(io::Error::other("ffmpeg stopped")),
        };
        // It closes its end when it gives up: why is in what it said.
        written.map_err(|_| {
            self.child.stdin = None;
            let _ = self.child.wait();
            self.complaint()
        })
    }

    fn finish(mut self: Box<Self>) -> io::Result<()> {
        self.child.stdin = None;
        if self.child.wait()?.success() {
            Ok(())
        } else {
            Err(self.complaint())
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Abandoned half way: not left running behind the app.
        if self.child.stdin.is_some() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// What became of a movie.
#[derive(Debug)]
pub struct Report {
    pub path: PathBuf,
    pub seconds: f32,
    pub frames: usize,
    /// Photos that could not be read, whose slides are black.
    pub failed: Vec<(PathBuf, String)>,
}

/// Writes the movie into `dir`, which is made if it is not there, as
/// `name` with the encoder's ending, or with a number after it if that
/// is taken. The photos go by the numbers the slides have for them, and
/// are shown as they look with their edits. `progress` is told, now and
/// then, how many frames of how many are written, and stops the work by
/// answering `false`: the file is then taken away again, as it is when
/// anything fails.
pub fn write(
    movie: &Movie,
    photos: &[Photo],
    encoder: &dyn Encoder,
    dir: &Path,
    name: &str,
    fps: u32,
    mut progress: impl FnMut(usize, usize) -> bool,
) -> io::Result<Report> {
    if movie.slides.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a movie needs a slide",
        ));
    }
    let audio = movie.settings.audio.as_deref();
    let length = audio
        .map(|audio| encoder.audio_seconds(audio))
        .transpose()?;
    let timing = movie.timing(length);
    let spec = Spec {
        size: movie.settings.size,
        fps: fps.max(1),
        seconds: timing.total,
        audio: movie.settings.audio.clone(),
    };
    std::fs::create_dir_all(dir)?;
    let (file, path) = create_new(dir, &format!("{name}.{}", encoder.extension()))?;
    drop(file);
    let mut failed = Vec::new();
    let frames = ((timing.total * spec.fps as f32).round() as usize).max(1);
    let written = (|| {
        let mut sink = encoder.start(&spec, &path)?;
        // The slide on the screen and the one coming in: no more are
        // kept than those two.
        let mut ready: Vec<(usize, Arc<Drawn>)> = Vec::new();
        let longest = spec.size.0.max(spec.size.1);
        for number in 0..frames {
            let time = number as f32 / spec.fps as f32;
            let picture = frame(movie, &timing, time, |slide| {
                if let Some((_, drawn)) = ready.iter().find(|(known, _)| *known == slide) {
                    return drawn.clone();
                }
                let photo = movie.slides[slide]
                    .photo
                    .and_then(|photo| photos.get(photo));
                let picture = photo.and_then(|photo| match proof(photo, longest) {
                    Ok(picture) => Some(picture),
                    Err(error) => {
                        if !failed.iter().any(|(path, _)| *path == photo.path) {
                            failed.push((photo.path.clone(), error.to_string()));
                        }
                        None
                    }
                });
                let caption = photo.and_then(|photo| photo.caption.as_deref());
                let drawn = Arc::new(movie.draw(slide, picture.as_ref(), caption));
                if ready.len() >= 2 {
                    ready.remove(0);
                }
                ready.push((slide, drawn.clone()));
                drawn
            });
            sink.frame(picture.as_raw())?;
            if number % 10 == 0 && !progress(number, frames) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
            }
        }
        sink.finish()
    })();
    match written {
        Ok(()) => Ok(Report {
            path,
            seconds: timing.total,
            frames,
            failed,
        }),
        Err(error) => {
            let _ = std::fs::remove_file(&path);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::render::Edits;

    fn movie(slides: usize, transition: Transition) -> Movie {
        Movie {
            settings: Settings {
                transition,
                seconds: 4.0,
                overlap: 0.5,
                size: (64, 48),
                ..Settings::default()
            },
            slides: (0..slides)
                .map(|photo| Slide {
                    photo: Some(photo),
                    text: Text::default(),
                })
                .collect(),
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.001
    }

    #[test]
    fn slides_share_the_time_they_overlap() {
        let timing = movie(3, Transition::Dissolve).timing(None);
        assert!(close(timing.seconds, 4.0) && close(timing.overlap, 2.0));
        assert!(close(timing.total, 8.0) && timing.shown == 3);
        // Alone at first; then the second comes in over it.
        let alone = timing.at(1.0);
        assert_eq!((alone.slide, alone.next), (0, None));
        assert!(close(alone.through, 0.25));
        let both = timing.at(2.5);
        assert_eq!(both.slide, 0);
        let (next, progress, through) = both.next.unwrap();
        assert!(next == 1 && close(progress, 0.25) && close(through, 0.125));
        assert_eq!(timing.at(4.5).slide, 1);
        let last = timing.at(8.0);
        assert_eq!((last.slide, last.next), (2, None));
        assert!(close(last.through, 1.0));

        // A cut shares nothing, whatever the slider says.
        let cut = movie(3, Transition::Cut).timing(None);
        assert!(close(cut.total, 12.0) && close(cut.overlap, 0.0));
        assert_eq!(cut.at(4.1).slide, 1);
        // Nothing to show is no time at all.
        assert!(close(
            movie(0, Transition::Dissolve).timing(None).total,
            0.0
        ));
    }

    #[test]
    fn the_audio_track_sets_the_time_as_asked() {
        let mut film = movie(3, Transition::Dissolve);
        film.settings.audio = Some(PathBuf::from("song.mp3"));
        // Cut off: as without it.
        assert!(close(film.timing(Some(60.0)).total, 8.0));
        // The photos made to fill it: three slides, two of them shared
        // by half, are two slides' time.
        film.settings.sync = Sync::FitPhotos;
        let fitted = film.timing(Some(60.0));
        assert!(close(fitted.total, 60.0) && close(fitted.seconds, 30.0));
        assert_eq!(fitted.shown, 3);
        // Shown again until it ends, each for as long as was asked.
        film.settings.sync = Sync::LoopPhotos;
        let looped = film.timing(Some(21.0));
        assert!(close(looped.seconds, 4.0) && close(looped.total, 21.0));
        assert_eq!(looped.shown, 10);
        assert_eq!(looped.at(20.9).slide, 9);
        // Music shorter than the photos does not cut them short.
        assert_eq!(film.timing(Some(3.0)).shown, 3);
        // One that could not be measured counts for nothing.
        assert!(close(film.timing(None).total, 8.0));
    }

    fn plain(colour: [u8; 3]) -> RgbImage {
        RgbImage::from_pixel(64, 48, Rgb(colour))
    }

    #[test]
    fn each_transition_brings_the_next_slide_in_its_own_way() {
        let (red, blue) = (plain([200, 0, 0]), plain([0, 0, 200]));
        let half = |transition| blend(&red, &blue, transition, 0.5);
        assert_eq!(half(Transition::Dissolve).get_pixel(5, 5).0, [100, 0, 100]);
        let wipe = half(Transition::Wipe);
        assert_eq!(wipe.get_pixel(10, 20).0, [0, 0, 200]);
        assert_eq!(wipe.get_pixel(50, 20).0, [200, 0, 0]);
        for inside_first in [Transition::Circle, Transition::Rectangle] {
            let drawn = half(inside_first);
            assert_eq!(drawn.get_pixel(32, 24).0, [0, 0, 200], "{inside_first:?}");
            assert_eq!(drawn.get_pixel(1, 1).0, [200, 0, 0], "{inside_first:?}");
        }
        assert_eq!(blend(&red, &blue, Transition::Cut, 0.4), red);
        for transition in Transition::ALL {
            assert_eq!(blend(&red, &blue, transition, 0.0), red, "{transition:?}");
            assert_eq!(blend(&red, &blue, transition, 1.0), blue, "{transition:?}");
        }
    }

    #[test]
    fn a_slide_fits_its_photo_into_the_frame() {
        let mut film = movie(1, Transition::Dissolve);
        // Standing up in a frame that lies: black at the sides.
        let tall = RgbImage::from_pixel(30, 60, Rgb([0, 200, 0]));
        let drawn = film.draw(0, Some(&tall), None).at(0.0, None);
        assert_eq!(drawn.dimensions(), (64, 48));
        assert_eq!(drawn.get_pixel(32, 24).0, [0, 200, 0]);
        assert_eq!(drawn.get_pixel(3, 24).0, [0, 0, 0]);
        // Cropped to the full frame, it is everywhere.
        film.settings.full_frame = true;
        let drawn = film.draw(0, Some(&tall), None).at(0.0, None);
        assert_eq!(drawn.get_pixel(3, 24).0, [0, 200, 0]);

        // A slide of text alone has its own background, and its text.
        film.slides.push(Slide {
            photo: None,
            text: Text {
                text: "Estiu 2011".to_owned(),
                size: 0.3,
                background: [20, 40, 160],
                ..Text::default()
            },
        });
        let title = film.draw(1, None, None).at(0.0, None);
        assert_eq!(title.get_pixel(1, 1).0, [20, 40, 160]);
        if !crate::text::families().is_empty() {
            let light = |p: &Rgb<u8>| p.0.iter().all(|value| *value > 170);
            let white = title.pixels().filter(|p| light(p)).count();
            assert!(white > 20, "{white}");
            // In the middle, not at the foot.
            let rows: Vec<u32> = title
                .enumerate_pixels()
                .filter(|(_, _, p)| light(p))
                .map(|(_, y, _)| y)
                .collect();
            let middle = rows.iter().sum::<u32>() / rows.len() as u32;
            assert!(middle.abs_diff(24) < 6, "{middle}");
        }
    }

    /// Where the text of a slide of text alone is, on a black ground:
    /// how far its ink is from the left, top, right and bottom edges, as
    /// parts of the frame.
    fn clear_of_edges(frame: &RgbImage) -> Option<[f32; 4]> {
        let inked = frame
            .enumerate_pixels()
            .filter(|(_, _, pixel)| pixel.0.iter().any(|value| *value > 40));
        let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
        for (x, y, _) in inked {
            (left, top) = (left.min(x), top.min(y));
            (right, bottom) = (right.max(x), bottom.max(y));
        }
        let (width, height) = (frame.width() as f32, frame.height() as f32);
        (left != u32::MAX).then(|| {
            [
                left as f32 / width,
                top as f32 / height,
                (frame.width() - 1 - right) as f32 / width,
                (frame.height() - 1 - bottom) as f32 / height,
            ]
        })
    }

    const TEXTS: [&str; 5] = [
        "Fi",
        "Estiu a la Costa Brava, 12 August 2011",
        "Les vacances d'estiu de tota la família a la Costa Brava, amb els avis, els \
         cosins i els amics de Palafrugell, del primer dia fins a l'últim",
        "Supercalifragilisticexpialidociousandthensomemorelettersstillwithoutaspace",
        "Un text tan llarg que no hi cap de cap manera si no es fa petit: paraules i més \
         paraules, una rere l'altra, fins que la diapositiva és plena de dalt a baix i \
         encara en queden per posar, perquè qui l'ha escrit no ha sabut parar a temps i \
         ha continuat escrivint sense mirar què en sortia, línia rere línia rere línia.",
    ];

    #[test]
    fn the_text_of_a_slide_is_always_inside_the_frame() {
        if crate::text::families().is_empty() {
            eprintln!("no fonts on this computer: not tried");
            return;
        }
        let mut film = movie(0, Transition::Cut);
        film.slides.push(Slide::default());
        for size in DIMENSIONS {
            film.settings.size = size;
            for template in Template::ALL {
                for text in TEXTS {
                    // The sizes the Slide tab offers, the usual one
                    // among them.
                    for text_size in [24u16, 60, 120] {
                        for bold in [false, true] {
                            film.slides[0].text = Text {
                                text: text.to_owned(),
                                size: f32::from(text_size) / 600.0,
                                bold,
                                template,
                                ..Text::default()
                            };
                            let what = format!("{size:?} {template:?} {text_size} {text:.20}");
                            let block = film.block(&film.slides[0]).expect(&what);
                            // Every word is still there, in its order.
                            let words = |text: &str| -> Vec<String> {
                                text.split_whitespace().map(str::to_owned).collect()
                            };
                            assert_eq!(words(&block.text), words(text), "{what}");
                            assert!(
                                block.size <= f32::from(text_size) / 600.0 + 0.0001,
                                "{what}"
                            );
                            assert!(block.x >= MARGIN - 0.001 && block.y >= MARGIN - 0.001);
                            // Where the text goes is the same part of
                            // the frame at every size, so the large
                            // frames, slow to draw, are drawn for the
                            // usual text size alone.
                            let usual = text_size == 60 && !bold;
                            if size.0 > 640 && !usual {
                                continue;
                            }
                            let frame = film.draw(0, None, None).at(0.0, None);
                            let Some(clear) = clear_of_edges(&frame) else {
                                // Too small to draw: only what no size
                                // could have shown.
                                assert!(block.size * (size.1 as f32) < 6.0, "{what}");
                                continue;
                            };
                            // Less than the margin by what letters
                            // overhang their own width, and no more.
                            for edge in clear {
                                assert!(edge >= MARGIN - 0.02, "{what}: {clear:?}");
                            }
                            let [left, top, right, bottom] = clear;
                            match template {
                                Template::Centered => {
                                    assert!((left - right).abs() < 0.04, "{what}: {clear:?}");
                                    assert!((top - bottom).abs() < 0.08, "{what}: {clear:?}");
                                }
                                Template::Top => assert!(top < MARGIN + 0.06, "{what}: {top}"),
                                Template::Bottom => {
                                    assert!(bottom < MARGIN + 0.06, "{what}: {bottom}");
                                }
                                Template::LowerLeft => {
                                    assert!(left < MARGIN + 0.03, "{what}: {left}");
                                    assert!(bottom < MARGIN + 0.06, "{what}: {bottom}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn text_is_broken_into_lines_before_it_is_made_smaller() {
        if crate::text::families().is_empty() {
            eprintln!("no fonts on this computer: not tried");
            return;
        }
        let mut film = movie(0, Transition::Cut);
        film.settings.size = (640, 480);
        film.slides.push(Slide::default());
        let block = |text: &str, film: &Movie| {
            let mut slide = film.slides[0].clone();
            slide.text.text = text.to_owned();
            film.block(&slide).unwrap()
        };
        // What has room stays as it was written, at the size asked for.
        let short = block("Estiu 2011", &film);
        assert_eq!((short.text.as_str(), short.size), ("Estiu 2011", 0.1));
        // The slide a movie begins with: two lines of that size, not
        // one from edge to edge.
        let cover = block(TEXTS[1], &film);
        assert_eq!(cover.text.lines().count(), 2, "{}", cover.text);
        assert!((cover.size - 0.1).abs() < 0.0001);
        // A word with nowhere to be broken can only be made smaller.
        let word = block(TEXTS[3], &film);
        assert_eq!(word.text, TEXTS[3]);
        assert!(word.size < 0.05, "{}", word.size);
        // And lines that are too many, too.
        let long = block(TEXTS[4], &film);
        assert!(long.text.lines().count() > 4 && long.size < 0.1);

        // Drawn small for the screen, the text is broken at the same
        // words and is the same part of the frame: one picture, at two
        // sizes.
        for size in DIMENSIONS {
            film.settings.size = size;
            let large = block(TEXTS[2], &film);
            let mut small = film.clone();
            small.settings.size = (size.0 / 2, size.1 / 2);
            let shown = block(TEXTS[2], &small);
            assert_eq!(shown.text, large.text, "{size:?}");
            assert!((shown.size - large.size).abs() < 0.0001, "{size:?}");
            assert!((shown.x - large.x).abs() < 0.0001 && (shown.y - large.y).abs() < 0.0001);
        }

        // A photo's caption is kept inside too, above the foot.
        film.settings.size = (320, 240);
        film.settings.captions = true;
        film.slides[0].photo = Some(0);
        let dark = RgbImage::new(320, 240);
        let drawn = film.draw(0, Some(&dark), Some(TEXTS[2])).at(0.0, None);
        let [left, top, right, bottom] = clear_of_edges(&drawn).unwrap();
        assert!(
            left >= MARGIN - 0.02 && right >= MARGIN - 0.02,
            "{left} {right}"
        );
        assert!(top > 0.5 && bottom > 0.01 && bottom < 0.1, "{top} {bottom}");
    }

    #[test]
    fn pan_and_zoom_moves_the_photo_while_it_is_shown() {
        // A white square in the middle of black.
        let picture = RgbImage::from_fn(64, 48, |x, y| {
            if (24..40).contains(&x) && (16..32).contains(&y) {
                Rgb([255; 3])
            } else {
                Rgb([0; 3])
            }
        });
        let white = |frame: &RgbImage| frame.pixels().filter(|p| p[0] > 127).count();
        let start = pan_and_zoom(&picture, 0.0, 0);
        let end = pan_and_zoom(&picture, 1.0, 0);
        assert_eq!(start, picture);
        // A little larger at the end: 12% each way.
        let grown = white(&end) as f32 / white(&picture) as f32;
        assert!((grown - 1.25).abs() < 0.08, "{grown}");
        // The next slide goes the other way.
        assert_eq!(pan_and_zoom(&picture, 1.0, 1), picture);
        assert_eq!(white(&pan_and_zoom(&picture, 0.0, 1)), white(&end));
    }

    /// Stands in for ffmpeg: keeps what it was asked and given.
    #[derive(Default)]
    struct Recorder {
        specs: Mutex<Vec<Spec>>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    struct Recording(Arc<Mutex<Vec<Vec<u8>>>>, PathBuf);

    impl Encoder for Recorder {
        fn extension(&self) -> &'static str {
            "mp4"
        }

        fn audio_seconds(&self, _: &Path) -> io::Result<f32> {
            Err(io::Error::other("no audio"))
        }

        fn start(&self, spec: &Spec, to: &Path) -> io::Result<Box<dyn Sink>> {
            self.specs.lock().unwrap().push(spec.clone());
            Ok(Box::new(Recording(self.frames.clone(), to.to_owned())))
        }
    }

    impl Sink for Recording {
        fn frame(&mut self, pixels: &[u8]) -> io::Result<()> {
            self.0.lock().unwrap().push(pixels.to_vec());
            Ok(())
        }

        fn finish(self: Box<Self>) -> io::Result<()> {
            std::fs::write(&self.1, b"movie")
        }
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("mosaic-movie-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn photo(&self, name: &str, colour: [u8; 3]) -> Photo {
            let path = self.0.join(name);
            RgbImage::from_pixel(120, 90, Rgb(colour))
                .save(&path)
                .unwrap();
            Photo {
                path,
                edits: Edits::default(),
                caption: None,
            }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_movie_is_written_frame_by_frame() {
        let tmp = TempDir::new("frames");
        let mut photos = vec![
            tmp.photo("a.png", [200, 0, 0]),
            tmp.photo("b.png", [0, 0, 200]),
        ];
        photos[1].edits.filters = picasa_format::filters::parse("bw=1;");
        let mut film = movie(2, Transition::Dissolve);
        film.settings.seconds = 2.0;
        let recorder = Recorder::default();
        let to = tmp.0.join("Movies");
        let mut told = Vec::new();
        let report = write(&film, &photos, &recorder, &to, "Estiu", 5, |done, of| {
            told.push((done, of));
            true
        })
        .unwrap();
        assert_eq!(report.path, to.join("Estiu.mp4"));
        // Two slides of two seconds, one of them shared: three seconds.
        assert!(close(report.seconds, 3.0) && report.frames == 15);
        assert_eq!(told, [(0, 15), (10, 15)]);
        assert_eq!(report.failed.len(), 0);
        assert_eq!(
            *recorder.specs.lock().unwrap(),
            [Spec {
                size: (64, 48),
                fps: 5,
                seconds: 3.0,
                audio: None
            }]
        );
        let frames = recorder.frames.lock().unwrap().clone();
        assert_eq!(frames.len(), 15);
        assert!(frames.iter().all(|frame| frame.len() == 64 * 48 * 3));
        // The first photo, then both, then the second as edited: grey.
        let middle = |frame: &Vec<u8>| -> [u8; 3] {
            let at = (24 * 64 + 32) * 3;
            [frame[at], frame[at + 1], frame[at + 2]]
        };
        assert_eq!(middle(&frames[0]), [200, 0, 0]);
        let both = middle(&frames[7]);
        assert!(both[0] > 60 && both[0] < 180 && both[2] > 5, "{both:?}");
        let last = middle(&frames[14]);
        assert!(last[0] == last[2] && last[0] < 80, "{last:?}");

        // The name is not taken twice, and a movie given up on leaves
        // no file behind.
        let again = write(&film, &photos, &recorder, &to, "Estiu", 5, |_, _| true).unwrap();
        assert_eq!(again.path, to.join("Estiu-1.mp4"));
        let stopped = write(&film, &photos, &recorder, &to, "Estiu", 5, |_, _| false);
        assert_eq!(stopped.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(!to.join("Estiu-2.mp4").exists());

        // A photo that cannot be read is a black slide, and told of.
        photos[0].path = tmp.0.join("gone.png");
        let report = write(&film, &photos, &recorder, &to, "Estiu", 5, |_, _| true).unwrap();
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].0, tmp.0.join("gone.png"));
    }

    #[test]
    fn ffmpeg_is_asked_for_what_the_movie_is() {
        let listed = " V....D libx264              libx264 H.264\n V....D mpeg4                MPEG-4 part 2\n";
        assert_eq!(pick_codec(listed), Some("libx264"));
        assert_eq!(pick_codec(" V....D mpeg4   MPEG-4 part 2\n"), Some("mpeg4"));
        assert_eq!(pick_codec(" A....D aac   AAC\n"), None);
        let said = "Input #0, mp3, from 'song.mp3':\n  Duration: 00:03:25.48, start: 0.025057, bitrate: 192 kb/s\n";
        assert!(close(parse_duration(said).unwrap(), 205.48));
        assert_eq!(parse_duration("song.mp3: Invalid data found"), None);

        let ffmpeg = Ffmpeg {
            program: PathBuf::from("ffmpeg"),
            codec: "libx264".to_owned(),
        };
        let spec = Spec {
            size: (640, 480),
            fps: 30,
            seconds: 12.5,
            audio: Some(PathBuf::from("/music/a song.mp3")),
        };
        let arguments = ffmpeg.arguments(&spec, Path::new("/out/Estiu.mp4"));
        let arguments: Vec<_> = arguments.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            arguments.join(" "),
            "-hide_banner -loglevel error -y -f rawvideo -pix_fmt rgb24 -s 640x480 -r 30 -i - \
             -i /music/a song.mp3 -map 0:v:0 -map 1:a:0 -c:a aac -b:a 192k -c:v libx264 \
             -preset medium -crf 20 -pix_fmt yuv420p -movflags +faststart -t 12.500 -f mp4 \
             /out/Estiu.mp4"
        );
    }

    #[test]
    fn a_real_ffmpeg_writes_a_movie_that_plays() {
        let Some(ffmpeg) = Ffmpeg::find(Path::new("ffmpeg")) else {
            eprintln!("no ffmpeg on this computer: not tried");
            return;
        };
        let tmp = TempDir::new("ffmpeg");
        let photos = vec![
            tmp.photo("a.png", [200, 0, 0]),
            tmp.photo("b.png", [0, 0, 200]),
        ];
        let mut film = movie(2, Transition::Wipe);
        film.settings.seconds = 1.0;
        film.settings.size = (320, 240);
        let report = write(&film, &photos, &ffmpeg, &tmp.0, "prova", 10, |_, _| true).unwrap();
        let bytes = std::fs::read(&report.path).unwrap();
        // An MP4 says what it is in its first box.
        assert!(
            bytes.len() > 500 && &bytes[4..8] == b"ftyp",
            "{}",
            bytes.len()
        );
        // ffmpeg itself reads it back as long as it was made.
        let seconds = ffmpeg.audio_seconds(&report.path).unwrap();
        assert!((seconds - 1.5).abs() < 0.2, "{seconds}");
    }
}
