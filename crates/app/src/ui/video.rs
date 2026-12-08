//! Videos among the photos: playing them, and taking a picture or a
//! clip out of one, as Picasa did.
//!
//! A video is played by the system's own player, which has its sound:
//! a double click in the library hands it over, and so does Play beside
//! the one open in the viewer. What the viewer shows of it is one
//! picture at a time, from the moment the bar under it is at, for Take
//! Snapshot and for the ends of a clip. Those pictures come from
//! `ffmpeg` through [`Outside::video`]; without it a video is still
//! listed, starred, captioned, moved, deleted and played.

use std::path::Path;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{Disableable as _, Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, px,
};
use image::DynamicImage;
use mosaic_library::video::{self, Facts, Probe};

use super::dialogs::note;
use super::*;

/// The height of the bar under a video: Play, the moment shown, the
/// time, and the ends of a clip.
pub(super) const BAR_HEIGHT: f32 = 40.;
/// The longer side of the pictures asked of ffmpeg for the screen. More
/// would be longer to fetch while the bar is dragged than it is worth:
/// a snapshot is taken whole whatever is shown.
const STILL_PIXELS: u32 = 1920;
/// Where Picasa kept the pictures taken out of videos, and the clips.
const SNAPSHOTS: &str = "Captured Videos";
const CLIPS: &str = "Exported Videos";
const CUTTING: &str = "status.cutting";

/// The video open in the viewer, of which one picture is shown.
#[derive(Default)]
pub(super) struct Still {
    /// What the file says of itself, known on any computer.
    pub(super) facts: Facts,
    /// What ffmpeg says of it; `None` until it has, or without ffmpeg.
    pub(super) probe: Option<Probe>,
    /// The moment the bar is at, in seconds: the picture shown is from
    /// there, or on its way.
    pub(super) position: f32,
    /// Picasa's Start and End: the part Export Clip writes.
    pub(super) start: Option<f32>,
    pub(super) end: Option<f32>,
    /// There is no ffmpeg on this computer.
    pub(super) unavailable: bool,
    /// The moment to fetch the picture of next. Only the last one the
    /// bar was moved to is kept: ffmpeg takes up to half a second for
    /// one, and a drag asks for hundreds.
    wanted: Option<f32>,
    /// Fetches them one at a time, so that none comes after a later
    /// one; `None` when there is nothing left to fetch. Dropped with
    /// the video, it puts no picture of it over another photo.
    fetching: Option<Task<()>>,
}

impl Still {
    pub(super) fn seconds(&self) -> f32 {
        self.probe
            .map(|probe| probe.seconds)
            .filter(|seconds| *seconds > 0.)
            .or(self.facts.seconds)
            .unwrap_or(0.)
    }

    /// The moments a clip of it would be cut between.
    fn clip(&self) -> (f32, f32) {
        let seconds = self.seconds();
        (
            self.start.unwrap_or(0.).min(seconds),
            self.end.unwrap_or(seconds).min(seconds),
        )
    }
}

/// "1:05", or "1:02:05" for what lasts an hour.
pub(super) fn clock(seconds: f32) -> String {
    let whole = seconds.max(0.).round() as u64;
    let (hours, minutes, seconds) = (whole / 3600, whole / 60 % 60, whole % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

impl MosaicApp {
    pub(super) fn is_video(&self, id: PhotoId) -> bool {
        self.library.info(id).video
    }

    /// Whether the open one is a video.
    pub(super) fn viewing_video(&self) -> bool {
        self.viewer.as_ref().is_some_and(|v| v.video.is_some())
    }

    fn still(&mut self) -> Option<&mut Still> {
        self.viewer.as_mut()?.video.as_mut()
    }

    /// The photos among `targets`, and what to say of the videos left
    /// out: for what draws pictures, which a video is not.
    pub(super) fn without_videos(&self, targets: &[PhotoId]) -> (Vec<PhotoId>, Vec<String>) {
        let (videos, photos): (Vec<PhotoId>, Vec<PhotoId>) =
            targets.iter().partition(|&&id| self.is_video(id));
        let left_out = videos
            .iter()
            .map(|&id| {
                let file = &self.library.photo(id).file_name;
                t!("video.left_out", file = file).into_owned()
            })
            .collect();
        (photos, left_out)
    }

    /// Says, the first time there is a video to show and nothing to show
    /// it with, why videos look as they do here.
    pub(super) fn tell_of_ffmpeg(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.video.is_some() || self.settings.told_of_ffmpeg {
            return;
        }
        let videos = self.library.folders.iter().flat_map(|f| &f.photos);
        if !videos.into_iter().any(|photo| video::is_video(&photo.path)) {
            return;
        }
        self.settings.told_of_ffmpeg = true;
        self.save_settings();
        let lines = vec![t!("video.no_ffmpeg").into_owned()];
        self.report_dialog(tr!("video.title"), lines, None, window, cx);
    }

    /// Reads what there is to know of the video being opened, and its
    /// first picture.
    pub(super) fn load_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tools = self.video.clone();
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let id = viewer.id;
        let path = self.library.photo(id).path.clone();
        viewer.failed = false;
        viewer.working = None;
        viewer.full = None;
        viewer.full_task = None;
        viewer.fit_to_view();
        viewer.video = Some(Still {
            unavailable: tools.is_none(),
            ..Still::default()
        });
        viewer.task = Some(cx.spawn_in(window, async move |view, cx| {
            let (facts, meta, shown) = cx
                .background_spawn(async move {
                    let facts = video::facts(&path).unwrap_or_default();
                    let meta = mosaic_library::metadata::read(&path).unwrap_or_default();
                    let shown = tools.map(|tools| {
                        let probe = tools.probe(&path)?;
                        let first = tools.frame(&path, 0., STILL_PIXELS)?;
                        let first = images::to_render_image(DynamicImage::ImageRgb8(first));
                        Ok::<_, std::io::Error>((probe, first))
                    });
                    (facts, meta, shown)
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                let viewer = view.viewer.as_mut().filter(|viewer| viewer.id == id);
                let Some(viewer) = viewer else {
                    return;
                };
                let Some(still) = &mut viewer.video else {
                    return;
                };
                viewer.meta = meta;
                still.facts = facts;
                match shown {
                    Some(Ok((probe, first))) => {
                        still.probe = Some(probe);
                        viewer.pixels = Some(probe.size);
                        if let Some(old) = viewer.image.replace(first) {
                            cx.drop_image(old, Some(window));
                        }
                    }
                    Some(Err(_)) => viewer.failed = true,
                    None => {}
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The bar under an open video: where it is moved to is the moment
    /// shown.
    pub(super) fn video_bar(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<SliderState>, Subscription) {
        let bar = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
        let moved = cx.subscribe_in(&bar, window, |view, _, event: &SliderEvent, window, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            view.video_bar_moved(value.end(), window, cx);
        });
        (bar, moved)
    }

    /// The space bar: the slideshow's while a photo has the screen, and
    /// otherwise Play for the open video.
    pub(super) fn play_or_pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show.is_some() {
            self.toggle_play(window, cx);
        } else if let Some(viewer) = self.viewer.as_ref().filter(|v| v.video.is_some()) {
            self.play_video(viewer.id, cx);
        }
    }

    /// Hands the video to whatever the system plays videos with, which
    /// has the sound.
    pub(super) fn play_video(&mut self, id: PhotoId, cx: &mut Context<Self>) {
        let photo = self.library.photo(id);
        // Said at once: a player can take a while to come up.
        self.notice = Some(t!("video.handed_over", file = photo.file_name).into_owned());
        self.error = None;
        let path = photo.path.clone();
        self.open_outside(&path, cx);
        cx.notify();
    }

    /// Opens what was double-clicked in the library, or chosen there
    /// with Enter: a photo here, a video in the system's player.
    pub(super) fn open_photo(
        &mut self,
        key: Key,
        id: PhotoId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_video(id) {
            self.play_video(id, cx);
        } else {
            self.open_viewer(key, id, window, cx);
        }
    }

    /// The bar under the video was moved, to `part` of the way through.
    pub(super) fn video_bar_moved(
        &mut self,
        part: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((seconds, position)) = self.still().map(|still| (still.seconds(), still.position))
        else {
            return;
        };
        let to = part.clamp(0., 1.) * seconds;
        // Let go of where it already was, the bar says so once more.
        if (to - position).abs() > 0.0005 {
            self.seek_video(to, window, cx);
        }
    }

    /// Shows the picture at `to` seconds.
    pub(super) fn seek_video(&mut self, to: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = self.video.clone() else {
            return;
        };
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let path = self.library.photo(viewer.id).path.clone();
        let Some(still) = &mut viewer.video else {
            return;
        };
        still.position = to.clamp(0., still.seconds());
        still.wanted = Some(still.position);
        cx.notify();
        if still.fetching.is_some() {
            return;
        }
        still.fetching = Some(cx.spawn_in(window, async move |view, cx| {
            loop {
                let next = view.update(cx, |view, _| {
                    let still = view.still()?;
                    let next = still.wanted.take();
                    if next.is_none() {
                        still.fetching = None;
                    }
                    next
                });
                let Ok(Some(at)) = next else {
                    return;
                };
                let (tools, path) = (tools.clone(), path.clone());
                let image = cx
                    .background_spawn(async move {
                        let frame = tools.frame(&path, at, STILL_PIXELS).ok()?;
                        Some(images::to_render_image(DynamicImage::ImageRgb8(frame)))
                    })
                    .await;
                // A moment past the last picture has none: the one
                // before stays.
                let Some(image) = image else {
                    continue;
                };
                let shown = view.update_in(cx, |view, window, cx| {
                    if let Some(viewer) = &mut view.viewer
                        && let Some(old) = viewer.image.replace(image)
                    {
                        cx.drop_image(old, Some(window));
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        }));
    }

    /// Picasa's Start and End: the clip begins, or ends, at the picture
    /// shown.
    pub(super) fn mark_clip(&mut self, end: bool, cx: &mut Context<Self>) {
        let Some(still) = self.still() else {
            return;
        };
        let at = still.position;
        if end {
            still.end = Some(at);
            if still.start.is_some_and(|start| start >= at) {
                still.start = None;
            }
        } else {
            still.start = Some(at);
            if still.end.is_some_and(|end| end <= at) {
                still.end = None;
            }
        }
        cx.notify();
    }

    pub(super) fn reset_clip(&mut self, cx: &mut Context<Self>) {
        if let Some(still) = self.still() {
            still.start = None;
            still.end = None;
            cx.notify();
        }
    }

    /// Has a folder Mosaic keeps things in shown in the library.
    fn show_folder(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if !self.in_library(folder) {
            let mut roots = self.roots.clone();
            state::set_mode(&mut roots, folder, Some(Mode::Always));
            self.set_roots(roots, window, cx);
        }
        self.rescan_now(&[folder.to_owned()], window, cx);
    }

    /// Picasa's Take Snapshot: the picture shown becomes a photo.
    pub(super) fn take_snapshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(tools), Some(dir)) = (self.video.clone(), self.project_dir(SNAPSHOTS)) else {
            return;
        };
        let Some(viewer) = &self.viewer else {
            return;
        };
        let Some(at) = viewer.video.as_ref().map(|still| still.position) else {
            return;
        };
        let path = self.library.photo(viewer.id).path.clone();
        self.error = None;
        cx.spawn_in(window, async move |view, cx| {
            let folder = dir.clone();
            let taken = cx
                .background_spawn(async move { video::snapshot(&*tools, &path, at, &folder) })
                .await;
            view.update_in(cx, |view, window, cx| {
                match taken {
                    Ok(picture) => {
                        view.show_folder(&dir, window, cx);
                        let file = picture.display();
                        view.notice = Some(t!("video.snapshot_taken", file = file).into_owned());
                    }
                    Err(e) => view.error = Some(organise::file_error(&dir, &e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Picasa's Export Clip: the part between Start and End, as a video
    /// of its own.
    pub(super) fn export_clip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(tools), Some(dir)) = (self.video.clone(), self.project_dir(CLIPS)) else {
            return;
        };
        if self.busy {
            return;
        }
        let Some(viewer) = &self.viewer else {
            return;
        };
        let Some((from, to)) = viewer.video.as_ref().map(Still::clip) else {
            return;
        };
        if to <= from {
            return;
        }
        let path = self.library.photo(viewer.id).path.clone();
        self.busy = true;
        self.busy_with = CUTTING;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let folder = dir.clone();
            let cut = cx
                .background_spawn(
                    async move { video::export_clip(&*tools, &path, from, to, &folder) },
                )
                .await;
            view.update_in(cx, |view, window, cx| {
                view.end_busy(window, cx);
                match cut {
                    Ok(clip) => {
                        view.show_folder(&dir, window, cx);
                        let file = clip.display();
                        view.notice = Some(t!("video.clip_exported", file = file).into_owned());
                    }
                    Err(e) => view.error = Some(organise::file_error(&dir, &e)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Play, for the open video.
    fn play_button(id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .primary()
            .small()
            .icon(Glyph::Play)
            .label(tr!("video.play"))
            .tooltip(tr!("video.play_hint"))
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                if let Some(id) = view.viewer.as_ref().map(|viewer| viewer.id) {
                    view.play_video(id, cx);
                }
            }))
    }

    /// What stands where the picture would be on a computer that has
    /// nothing to read it with.
    pub(super) fn render_no_picture(cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .id("video-unavailable")
            .max_w(px(420.))
            .items_center()
            .gap_3()
            .child(Icon::new(Glyph::Film).large())
            .child(div().text_center().child(tr!("video.needs_ffmpeg")))
            .child(Self::play_button("video-play-instead", cx))
            .test_support()
            .into_any_element()
    }

    /// The panel beside a video, where a photo has its edits: Picasa
    /// had none for a video.
    pub(super) fn render_video_panel(
        &mut self,
        id: PhotoId,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let busy = self.busy;
        let (shown, marked, has_clip) = self
            .viewer
            .as_ref()
            .and_then(|viewer| viewer.video.as_ref())
            .map_or((false, false, false), |still| {
                let (from, to) = still.clip();
                let marked = still.start.is_some() || still.end.is_some();
                (still.probe.is_some(), marked, marked && to > from)
            });
        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .p_2()
            .gap_1()
            .bg(color(PANEL))
            .border_r_1()
            .border_color(color(BORDER))
            .child(
                Button::new("back")
                    .icon(IconName::ArrowLeft)
                    .label(tr!("viewer.back"))
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.close_viewer(window, cx);
                    })),
            )
            .child(
                Button::new("video-snapshot")
                    .small()
                    .icon(Glyph::Camera)
                    .label(tr!("video.snapshot"))
                    .disabled(!shown)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.take_snapshot(window, cx);
                    })),
            )
            .child(
                Button::new("video-export-clip")
                    .small()
                    .icon(Glyph::Scissors)
                    .label(tr!("video.export_clip"))
                    .disabled(!has_clip || busy)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.export_clip(window, cx);
                    })),
            )
            .child(
                Button::new("video-reset-clip")
                    .small()
                    .label(tr!("video.reset_clip"))
                    .disabled(!marked)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.reset_clip(cx))),
            )
            .child(note(tr!("video.no_edits")))
            .child(
                div()
                    .id("panel-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.render_details(id)),
            )
    }

    /// The bar under a video: Play, the moment shown, how long it is,
    /// and Picasa's Start and End at the right.
    pub(super) fn render_video_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let still = self.viewer.as_ref()?.video.as_ref()?;
        let (seconds, position) = (still.seconds(), still.position);
        let shown = still.probe.is_some();
        let clip = (still.start.is_some() || still.end.is_some()).then(|| still.clip());
        let part = if seconds > 0. { position / seconds } else { 0. };
        // Another video, or the same one opened again, begins at its start.
        if (self.video_slider.read(cx).value().end() - part).abs() > 0.0005 {
            self.video_slider
                .update(cx, |slider, cx| slider.set_value(part, window, cx));
        }
        let time = format!("{} / {}", clock(position), clock(seconds));
        let play = Self::play_button("video-play", cx);
        let mark = |id: &'static str, label: SharedString, tip: SharedString, end: bool| {
            Button::new(id)
                .small()
                .label(label)
                .tooltip(tip)
                .disabled(!shown)
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.mark_clip(end, cx);
                }))
        };
        Some(
            h_flex()
                .id("video-bar")
                .h(px(BAR_HEIGHT))
                .flex_shrink_0()
                .px_3()
                .gap_2()
                .bg(color(CHROME_DARK))
                .border_t_1()
                .border_color(color(BORDER))
                .child(play)
                .child(
                    div()
                        .id("video-seek")
                        .flex_1()
                        .min_w_0()
                        .px_2()
                        .child(Slider::new(&self.video_slider).disabled(!shown)),
                )
                .child(
                    div()
                        .min_w(px(84.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(SharedString::from(time)),
                )
                .when_some(clip, |this, (from, to)| {
                    this.child(div().text_size(px(12.)).text_color(color(MUTED)).child(
                        SharedString::from(t!("video.clip", from = clock(from), to = clock(to))),
                    ))
                })
                .child(mark(
                    "video-start",
                    tr!("video.start"),
                    tr!("video.start_hint"),
                    false,
                ))
                .child(mark(
                    "video-end",
                    tr!("video.end"),
                    tr!("video.end_hint"),
                    true,
                ))
                .test_support()
                .into_any_element(),
        )
    }
}
