//! Looking closer at the open photo, and showing it with nothing around
//! it: full screen, and the slideshow that runs there.

use std::time::Duration;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, ClickEvent, Context, ImageSource,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, ParentElement as _, Pixels, Point, ScrollEvent, SharedString,
    Styled as _, StyledImage as _, TestSupportExt as _, Window, div, img, px,
};

use super::viewer::Room;
use super::*;

/// How far the picture can be enlarged, in screen pixels for each of its own.
const MAX_ZOOM: f32 = 4.;
const WHEEL_STEP: f32 = 1.25;
pub(super) const KEY_STEP: f32 = 1.5;
const FADE: Duration = Duration::from_millis(600);
/// How long the buttons stay after the pointer last moved.
const CONTROLS_STAY: Duration = Duration::from_secs(3);
/// How often the slideshow looks whether a photo slow to open is there yet.
const PATIENCE: Duration = Duration::from_millis(50);

/// The photo alone on the screen.
#[expect(
    clippy::struct_excessive_bools,
    reason = "four things that are so or not, none of which rules out another"
)]
pub(super) struct Show {
    /// It was started from the thumbnails, where leaving goes back to.
    from_library: bool,
    /// The window was made full screen for it, and is put back after.
    restore_window: bool,
    pub(super) playing: bool,
    /// Held so that dropping it stops the photos from following each other.
    timer: Option<Task<()>>,
    pub(super) controls: bool,
    hide_controls: Option<Task<()>>,
    /// The photo before, and its size, for the next to dissolve in over.
    fading: Option<(Arc<RenderImage>, (u32, u32))>,
    /// Counts the photos shown, so that each dissolves in once.
    shown: usize,
    /// How far the dissolve was when last drawn, from 0 to 1.
    pub(super) dissolved: Rc<std::cell::Cell<f32>>,
}

impl Viewer {
    /// Takes up a tool that works with places on the picture. Those are
    /// dragged about, as a zoomed picture is, so it is shown whole again.
    pub(super) fn use_tool(&mut self, tool: edit::Tool) {
        self.tool = Some(tool);
        self.fit_to_view();
    }

    pub(super) fn fit_to_view(&mut self) {
        self.zoom = None;
        self.pan = (0., 0.);
        self.pan_from = None;
    }

    /// Screen pixels per pixel of the photo when it is shown whole.
    fn fit_zoom(&self, room: &Room, scale_factor: f32) -> Option<f32> {
        let pixels = self.pixels?;
        Some(room.fit(pixels).0 * scale_factor / pixels.0 as f32)
    }

    /// The size the picture is drawn at, in the window's own units.
    pub(super) fn shown_size(&self, room: &Room, scale_factor: f32) -> Option<(f32, f32)> {
        let pixels = self.pixels?;
        Some(match self.zoom {
            Some(zoom) => {
                let side = |pixels: u32| (pixels as f32 * zoom / scale_factor).round().max(1.);
                (side(pixels.0), side(pixels.1))
            }
            None => room.fit(pixels),
        })
    }

    /// Whether the picture is shown larger than `working` has pixels for.
    pub(super) fn wants_full(&self) -> bool {
        match (&self.working, self.zoom) {
            (Some(working), Some(zoom)) => working.scale < 1. && zoom > working.scale,
            _ => false,
        }
    }

    /// Keeps the picture from being pushed further than its own edge.
    fn limit_pan(&mut self, room: &Room, shown: (f32, f32)) {
        let limit = |shown: f32, room: f32| ((shown - room) / 2.).max(0.);
        let (x, y) = (limit(shown.0, room.width), limit(shown.1, room.height));
        self.pan = (self.pan.0.clamp(-x, x), self.pan.1.clamp(-y, y));
    }
}

impl MosaicApp {
    /// Screen pixels per pixel of the photo, as it is shown now.
    pub(super) fn zoom(&self, window: &Window) -> Option<f32> {
        let viewer = self.viewer.as_ref()?;
        viewer
            .zoom
            .or_else(|| viewer.fit_zoom(&self.picture_room(window), window.scale_factor()))
    }

    /// The zoom that shows the picture whole, and the ends of the zoom
    /// slider. Those are the whole picture and as close as it gets, but
    /// for a small picture on a dense screen, which is shown whole larger
    /// than its own pixels: there the slider starts at those.
    fn zoom_range(&self, window: &Window) -> Option<(f32, [f32; 2])> {
        let viewer = self.viewer.as_ref()?;
        let fit = viewer.fit_zoom(&self.picture_room(window), window.scale_factor())?;
        Some((fit, [fit.min(1.), MAX_ZOOM.max(fit)]))
    }

    /// Shows the picture at `zoom` (`None`: whole), keeping in place the
    /// point of it that is at `around`, or else the middle of the view.
    pub(super) fn set_zoom(
        &mut self,
        zoom: Option<f32>,
        around: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let room = self.picture_room(window);
        let scale_factor = window.scale_factor();
        let Some((fit, [least, most])) = self.zoom_range(window) else {
            return;
        };
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        // A video is shown whole: its picture is read at one size.
        if viewer.tool.is_some() || viewer.video.is_some() {
            return;
        }
        let Some(before) = viewer.shown_size(&room, scale_factor) else {
            return;
        };
        // Shown whole, the picture follows the view again, as it does
        // when it is opened.
        viewer.zoom = zoom
            .map(|zoom| zoom.clamp(least, most))
            .filter(|zoom| (zoom - fit).abs() > fit * 0.001);
        let Some(after) = viewer.shown_size(&room, scale_factor) else {
            return;
        };
        let middle = viewer.room.get().center();
        let drawn = !viewer.room.get().is_empty();
        // From the middle of the picture to the point that stays put.
        let held = around
            .filter(|_| drawn)
            .map_or((-viewer.pan.0, -viewer.pan.1), |at| {
                (
                    f32::from(at.x - middle.x) - viewer.pan.0,
                    f32::from(at.y - middle.y) - viewer.pan.1,
                )
            });
        let grown = after.0 / before.0;
        viewer.pan = (
            viewer.pan.0 + held.0 * (1. - grown),
            viewer.pan.1 + held.1 * (1. - grown),
        );
        viewer.limit_pan(&room, after);
        if viewer.zoom.is_none() {
            viewer.fit_to_view();
        }
        self.sharpen_picture(window, cx);
        cx.notify();
    }

    pub(super) fn zoom_by(&mut self, factor: f32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(zoom) = self.zoom(window) {
            self.set_zoom(Some(zoom * factor), None, window, cx);
        }
    }

    fn wheel_zoom(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(zoom) = self.zoom(window) else {
            return;
        };
        let line = window.line_height();
        let lines = event.delta.pixel_delta(line).y / line;
        let factor = WHEEL_STEP.powf(lines.clamp(-3., 3.));
        self.set_zoom(Some(zoom * factor), Some(event.position), window, cx);
        self.wake_controls(window, cx);
    }

    /// Where the zoom slider stands for the zoom there is, from 0 to 1.
    /// Equal steps of it enlarge by equal factors.
    pub(super) fn zoom_position(&self, window: &Window) -> f32 {
        match (self.zoom(window), self.zoom_range(window)) {
            (Some(zoom), Some((_, [least, most]))) if most > least => {
                ((zoom / least).ln() / (most / least).ln()).clamp(0., 1.)
            }
            _ => 0.,
        }
    }

    pub(super) fn zoom_slider_moved(
        &mut self,
        position: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, [least, most])) = self.zoom_range(window) {
            let zoom = least * (most / least).powf(position);
            self.set_zoom(Some(zoom), None, window, cx);
        }
    }

    /// Reads the photo at its full size once it is shown larger than the
    /// picture ordinary viewing works on, and draws it from that.
    fn sharpen_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        if !viewer.wants_full() {
            return;
        }
        if viewer.full.is_some() {
            if !viewer.sharp {
                self.refresh_picture(window, cx);
            }
            return;
        }
        if viewer.full_task.is_some() {
            return;
        }
        let id = viewer.id;
        let path = self.library.photo(id).path.clone();
        viewer.full_task = Some(cx.spawn_in(window, async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    mosaic_library::Working::load(&path, images::FULL_PIXELS)
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                let Some(viewer) = &mut view.viewer else {
                    return;
                };
                if viewer.id != id {
                    return;
                }
                if let Ok(full) = loaded {
                    viewer.full = Some(Arc::new(full));
                    view.refresh_picture(window, cx);
                }
            })
            .ok();
        }));
    }

    fn pan_down(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // A click beside the caption line leaves it, as one on the picture does.
        self.focus.focus(window, cx);
        if let Some(viewer) = &mut self.viewer
            && viewer.zoom.is_some()
            && viewer.tool.is_none()
        {
            viewer.pan_from = Some(position);
        }
    }

    /// A drag with the button held: it moves the zoomed picture, or else
    /// belongs to the tool in use.
    pub(super) fn drag_move(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let room = self.picture_room(window);
        let scale_factor = window.scale_factor();
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let Some(from) = viewer.pan_from else {
            self.picture_move(position, window, cx);
            return;
        };
        viewer.pan_from = Some(position);
        viewer.pan.0 += f32::from(position.x - from.x);
        viewer.pan.1 += f32::from(position.y - from.y);
        if let Some(shown) = viewer.shown_size(&room, scale_factor) {
            viewer.limit_pan(&room, shown);
        }
        cx.notify();
    }

    pub(super) fn drag_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(viewer) = &mut self.viewer {
            viewer.pan_from = None;
        }
        self.picture_up(window, cx);
    }

    /// The part of the window the picture is in, which takes the wheel and
    /// the drags that move a zoomed picture.
    pub(super) fn render_room(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let room = self.picture_room(window);
        let scale_factor = window.scale_factor();
        // The view may have changed size under a picture moved to its edge.
        if let Some(viewer) = &mut self.viewer
            && let Some(shown) = viewer.shown_size(&room, scale_factor)
        {
            viewer.limit_pan(&room, shown);
        }
        let before = self.viewer.as_ref().and_then(|viewer| {
            let show = self.show.as_ref()?;
            let (image, pixels) = show.fading.clone()?;
            let (width, height) = room.fit(pixels);
            let picture = img(ImageSource::Render(image))
                .w(px(width))
                .h(px(height))
                .object_fit(ObjectFit::Fill);
            let layer = div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(picture);
            // Until the next photo is there, the one before stays.
            Some(if viewer.image.is_some() {
                layer
                    .with_animation(
                        ("fade-out", show.shown),
                        Animation::new(FADE),
                        |layer, t| layer.opacity(1. - t),
                    )
                    .into_any_element()
            } else {
                layer.into_any_element()
            })
        });
        let waiting = before.is_some()
            && self
                .viewer
                .as_ref()
                .is_some_and(|v| v.image.is_none() && !v.failed);
        // An animation runs from when it is first drawn, so the dissolve is
        // only put in once there is a photo to dissolve to.
        let fade_in = self
            .show
            .as_ref()
            .filter(|show| show.fading.is_some() && !waiting)
            .map(|show| (show.shown, show.dissolved.clone()));
        let picture = if waiting {
            div().into_any_element()
        } else {
            self.render_picture(&room, window, cx)
        };
        let picture = match fade_in {
            Some((shown, dissolved)) => div()
                .flex_none()
                .child(picture)
                .with_animation(("fade-in", shown), Animation::new(FADE), move |layer, t| {
                    dissolved.set(t);
                    layer.opacity(t)
                })
                .into_any_element(),
            None => picture,
        };
        let bounds = self.viewer.as_ref().map(|viewer| viewer.room.clone());

        div()
            .id("room")
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            // Remembers where the middle is, to zoom around the pointer.
            .when_some(bounds, |this, bounds| {
                this.child(
                    gpui_kit::canvas(move |at, _, _| bounds.set(at), |_, (), _, _| {})
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
            })
            .children(before)
            .child(picture)
            .on_scroll(cx.listener(Self::wheel_zoom))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.pan_down(event.position, window, cx);
                }),
            )
    }

    /// The photo to begin with when none is open: the one selected, or
    /// else the first of the collection being looked at.
    fn show_start(&self) -> Option<(Key, PhotoId)> {
        let photos = |key: &Key| {
            let collection = self.library.position(key)?;
            Some(&self.library.collections[collection].photos)
        };
        let picked = self.range_start.as_ref().and_then(|(key, index)| {
            let id = *photos(key)?.get(*index)?;
            self.selected.contains(&id).then(|| (key.clone(), id))
        });
        picked.or_else(|| {
            let key = self.current.clone()?;
            let id = *photos(&key)?.first()?;
            Some((key, id))
        })
    }

    /// The photo a show that would begin at `id` begins with. A video
    /// is not shown alone on the screen, where it would not play: a
    /// slideshow begins with the first photo after it, and there is no
    /// full screen of it.
    fn first_for_show(&self, key: &Key, id: PhotoId, play: bool) -> Option<PhotoId> {
        if !self.is_video(id) {
            return Some(id);
        }
        let photos = &self.library.collections[self.library.position(key)?].photos;
        let after = photos.iter().skip_while(|&&photo| photo != id);
        after.copied().find(|&photo| play && !self.is_video(photo))
    }

    /// Shows the open or selected photo alone on the screen, and with
    /// `play` the ones after it too, each for a while.
    pub(super) fn enter_show(&mut self, play: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.show.is_none() {
            let from_library = self.viewer.is_none();
            let open = self.viewer.as_ref().map(|v| (v.key.clone(), v.id));
            let Some((key, id)) = open.or_else(|| self.show_start()) else {
                return;
            };
            let Some(first) = self.first_for_show(&key, id, play) else {
                self.error = Some(t!("video.not_alone").into_owned());
                cx.notify();
                return;
            };
            if from_library {
                self.open_viewer(key, first, window, cx);
            } else {
                if first != id {
                    self.show_in_viewer(first, window, cx);
                }
                self.commit_caption(window, cx);
                self.end_session(window, cx);
                if let Some(viewer) = &mut self.viewer {
                    let had_tool = viewer.tool.take().is_some();
                    viewer.fit_to_view();
                    if had_tool {
                        self.refresh_picture(window, cx);
                    }
                }
            }
            let restore_window = !window.is_fullscreen();
            if restore_window {
                window.toggle_fullscreen();
            }
            self.focus.focus(window, cx);
            self.show = Some(Show {
                from_library,
                restore_window,
                playing: false,
                timer: None,
                controls: false,
                hide_controls: None,
                fading: None,
                shown: 0,
                dissolved: Rc::default(),
            });
            self.wake_controls(window, cx);
        }
        if play {
            self.play(window, cx);
        }
        cx.notify();
    }

    /// Gives the screen back, with the photo still open.
    pub(super) fn end_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(show) = self.show.take() else {
            return;
        };
        if let Some((image, _)) = show.fading {
            cx.drop_image(image, Some(window));
        }
        if show.restore_window && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        if let Some(viewer) = &mut self.viewer {
            viewer.fit_to_view();
        }
        cx.notify();
    }

    pub(super) fn leave_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let from_library = self.show.as_ref().is_some_and(|show| show.from_library);
        self.end_show(window, cx);
        if from_library {
            self.close_viewer(window, cx);
        }
    }

    pub(super) fn toggle_full_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.show.is_some() {
            self.leave_show(window, cx);
        } else {
            self.enter_show(false, window, cx);
        }
    }

    /// Keeps the photo that is being left, for the next to dissolve in
    /// over; without a show it is let go of.
    pub(super) fn retire_picture(
        &mut self,
        image: Arc<RenderImage>,
        pixels: Option<(u32, u32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stale = match (&mut self.show, pixels) {
            (Some(show), Some(pixels)) => {
                show.shown += 1;
                show.fading.replace((image, pixels)).map(|(old, _)| old)
            }
            _ => Some(image),
        };
        if let Some(stale) = stale {
            cx.drop_image(stale, Some(window));
        }
    }

    fn is_playing(&self) -> bool {
        self.show.as_ref().is_some_and(|show| show.playing)
    }

    /// Starts the photos following each other; also starts the wait for
    /// the photo on screen over again.
    pub(super) fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stay = Duration::from_secs(self.settings.slideshow_seconds.into());
        let Some(show) = &mut self.show else {
            return;
        };
        show.playing = true;
        show.timer = Some(cx.spawn_in(window, async move |view, cx| {
            loop {
                // A photo slow to open still gets its time on the screen.
                loop {
                    let there = view.read_with(cx, |view, _| {
                        let viewer = view.viewer.as_ref();
                        viewer.is_none_or(|viewer| viewer.image.is_some() || viewer.failed)
                    });
                    match there {
                        Ok(true) => break,
                        Ok(false) => cx.background_executor().timer(PATIENCE).await,
                        Err(_) => return,
                    }
                }
                cx.background_executor().timer(stay).await;
                let more = view.update_in(cx, Self::advance_show);
                if !more.unwrap_or(false) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    pub(super) fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some(show) = &mut self.show {
            show.playing = false;
            show.timer = None;
        }
        cx.notify();
    }

    pub(super) fn toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_playing() {
            self.pause(cx);
        } else {
            self.enter_show(true, window, cx);
        }
    }

    /// The slideshow's own step. After the last photo it stops there.
    fn advance_show(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let next = self.beside(true);
        if let Some(id) = next {
            self.show_in_viewer(id, window, cx);
        } else {
            if let Some(show) = &mut self.show {
                show.playing = false;
            }
            self.wake_controls(window, cx);
        }
        cx.notify();
        next.is_some()
    }

    /// Previous and Next, by hand: a running slideshow goes on from there.
    pub(super) fn step_show(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.step_viewer(forward, window, cx);
        if self.is_playing() {
            self.play(window, cx);
        }
    }

    pub(super) fn change_display_time(
        &mut self,
        longer: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let seconds = self.settings.slideshow_seconds;
        let seconds = if longer { seconds + 1 } else { seconds - 1 };
        if !state::SLIDESHOW_SECONDS.contains(&seconds) {
            return;
        }
        self.settings.slideshow_seconds = seconds;
        self.save_settings();
        if self.is_playing() {
            self.play(window, cx);
        }
        cx.notify();
    }

    /// Shows the buttons, to go away again once the pointer has been still.
    fn wake_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(show) = &mut self.show else {
            return;
        };
        if !show.controls {
            show.controls = true;
            cx.notify();
        }
        show.hide_controls = Some(cx.spawn_in(window, async move |view, cx| {
            cx.background_executor().timer(CONTROLS_STAY).await;
            view.update(cx, |view, cx| {
                if let Some(show) = &mut view.show {
                    show.controls = false;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    pub(super) fn render_show(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let controls = self.show.as_ref().is_some_and(|show| show.controls);
        div()
            .id("show")
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, window, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    view.drag_move(event.position, window, cx);
                }
                view.wake_controls(window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _: &MouseUpEvent, window, cx| view.drag_up(window, cx)),
            )
            .child(self.render_room(window, cx))
            .when(controls, |this| this.child(self.render_show_controls(cx)))
    }

    fn render_show_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let (glyph, hint) = if self.is_playing() {
            (Glyph::Pause, tr!("show.pause"))
        } else {
            (Glyph::Play, tr!("show.play"))
        };
        let at = self.viewer_position();
        let first = at.is_none_or(|(_, index)| index == 0);
        let last =
            at.is_none_or(|(c, index)| index + 1 >= self.library.collections[c].photos.len());
        let seconds = self.settings.slideshow_seconds;
        let divider = || div().w(px(1.)).h(px(22.)).mx_1().bg(color(BORDER));
        let bar = h_flex()
            .id("show-controls")
            .gap_1()
            .px_2()
            .py_1()
            .rounded(px(4.))
            .bg(color(CHROME))
            .border_1()
            .border_color(color(BORDER))
            // The bar is over the picture, which a press would take hold of.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Button::new("show-previous")
                    .ghost()
                    .icon(IconName::ChevronLeft)
                    .tooltip(tr!("viewer.previous"))
                    .disabled(first)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.step_show(false, window, cx);
                    })),
            )
            .child(
                Button::new("show-play")
                    .ghost()
                    .icon(glyph)
                    .tooltip(hint)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.toggle_play(window, cx);
                    })),
            )
            .child(
                Button::new("show-next")
                    .ghost()
                    .icon(IconName::ChevronRight)
                    .tooltip(tr!("viewer.next"))
                    .disabled(last)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.step_show(true, window, cx);
                    })),
            )
            .child(divider())
            .child(
                Button::new("show-shorter")
                    .ghost()
                    .icon(Glyph::Minus)
                    .tooltip(tr!("show.shorter"))
                    .disabled(seconds <= *state::SLIDESHOW_SECONDS.start())
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.change_display_time(false, window, cx);
                    })),
            )
            .child(
                div()
                    .min_w(px(72.))
                    .text_center()
                    .child(SharedString::from(i18n::plural(
                        "count.seconds",
                        seconds.into(),
                    ))),
            )
            .child(
                Button::new("show-longer")
                    .ghost()
                    .icon(Glyph::Plus)
                    .tooltip(tr!("show.longer"))
                    .disabled(seconds >= *state::SLIDESHOW_SECONDS.end())
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.change_display_time(true, window, cx);
                    })),
            )
            .child(divider())
            .child(
                Button::new("show-exit")
                    .ghost()
                    .icon(Glyph::Minimize)
                    .tooltip(tr!("show.exit"))
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.leave_show(window, cx);
                    })),
            )
            .test_support();
        div()
            .absolute()
            .bottom(px(28.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(bar)
            .into_any_element()
    }
}
