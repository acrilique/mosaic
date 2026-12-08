//! What Picasa's edit panel does: every change is appended to the photo's
//! edit list in the folder's ini at once, Undo takes the last one off again,
//! and the file itself is only touched by Save.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{Bounds, Focusable as _, Pixels, Point};
use mosaic_library::{Edits, Working, save};
use picasa_format::filters::{color, number};
use picasa_format::{Filter, Rect64, TextBlock, TextStyle};

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Basic,
    Tuning,
    Effects,
}

/// The sliders of the edit panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Knob {
    Fill,
    TuneFill,
    Highlights,
    Shadows,
    Temperature,
    Straighten,
    ParamA,
    ParamB,
    TextSize,
    TextAngle,
    TextOpacity,
}

impl Knob {
    pub const ALL: [Knob; 11] = [
        Knob::Fill,
        Knob::TuneFill,
        Knob::Highlights,
        Knob::Shadows,
        Knob::Temperature,
        Knob::Straighten,
        Knob::ParamA,
        Knob::ParamB,
        Knob::TextSize,
        Knob::TextAngle,
        Knob::TextOpacity,
    ];

    /// The ends of the slider. For the tuning sliders these are the ranges
    /// Picasa's own sliders have.
    pub fn range(self) -> (f32, f32) {
        match self {
            Knob::Fill | Knob::TuneFill | Knob::ParamA | Knob::ParamB => (0., 1.),
            Knob::Highlights | Knob::Shadows => (0., 0.48),
            Knob::Temperature | Knob::Straighten => (-1., 1.),
            Knob::TextSize => (0.02, 0.4),
            Knob::TextAngle => (-180., 180.),
            Knob::TextOpacity => (0.1, 1.),
        }
    }
}

/// One slider of an effect: its label and the range of the stored value.
pub(super) struct Setting {
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    /// Picasa's Glow radius: equal steps of the slider multiply the value.
    pub log: bool,
}

impl Setting {
    const fn new(label: &'static str, min: f32, max: f32, default: f32) -> Self {
        Setting {
            label,
            min,
            max,
            default,
            log: false,
        }
    }

    /// The value for a slider position from 0 to 1.
    pub fn value(&self, position: f32) -> f32 {
        if self.log {
            self.min * (self.max / self.min).powf(position)
        } else {
            self.min + position * (self.max - self.min)
        }
    }

    pub fn position(&self, value: f32) -> f32 {
        if self.log {
            (value / self.min).ln() / (self.max / self.min).ln()
        } else {
            (value - self.min) / (self.max - self.min)
        }
    }
}

/// Picasa's first Effects tab, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    Sharpen,
    Sepia,
    BlackAndWhite,
    Warmify,
    FilmGrain,
    Tint,
    Saturation,
    SoftFocus,
    Glow,
    FilteredBlackAndWhite,
    FocalBlackAndWhite,
    GraduatedTint,
}

impl Effect {
    pub const ALL: [Effect; 12] = [
        Effect::Sharpen,
        Effect::Sepia,
        Effect::BlackAndWhite,
        Effect::Warmify,
        Effect::FilmGrain,
        Effect::Tint,
        Effect::Saturation,
        Effect::SoftFocus,
        Effect::Glow,
        Effect::FilteredBlackAndWhite,
        Effect::FocalBlackAndWhite,
        Effect::GraduatedTint,
    ];

    /// The name Picasa stores the effect under.
    pub fn filter(self) -> &'static str {
        match self {
            Effect::Sharpen => "unsharp2",
            Effect::Sepia => "sepia",
            Effect::BlackAndWhite => "bw",
            Effect::Warmify => "warm",
            Effect::FilmGrain => "grain2",
            Effect::Tint => "tint",
            Effect::Saturation => "sat",
            Effect::SoftFocus => "radblur",
            Effect::Glow => "glow2",
            Effect::FilteredBlackAndWhite => "ansel",
            Effect::FocalBlackAndWhite => "radsat",
            Effect::GraduatedTint => "dir_tint",
        }
    }

    /// The defaults are where Picasa's sliders start.
    pub fn settings(self) -> &'static [Setting] {
        const AMOUNT: &str = "effect.amount";
        const SIZE: &str = "effect.size";
        const SHARPEN: [Setting; 1] = [Setting::new(AMOUNT, 0., 3., 0.6)];
        const TINT: [Setting; 1] = [Setting::new("effect.preservation", 0., 255., 255.)];
        const SATURATION: [Setting; 1] = [Setting::new(AMOUNT, -1., 1., 0.1618)];
        const SOFT_FOCUS: [Setting; 2] = [
            Setting::new(SIZE, -1., 1., 0.),
            Setting::new(AMOUNT, -1., 1., 0.),
        ];
        const GLOW: [Setting; 2] = [
            Setting::new("effect.intensity", 0., 1., 0.65),
            Setting {
                label: "effect.radius",
                min: 1.,
                max: 250.,
                default: 3.,
                log: true,
            },
        ];
        const FOCAL: [Setting; 2] = [
            Setting::new(SIZE, -1., 1., 0.),
            Setting::new("effect.sharpness", 0., 1., 0.3),
        ];
        const GRADUATED: [Setting; 2] = [
            Setting::new("effect.feather", 0., 1., 0.25),
            Setting::new("effect.shade", 0., 1., 0.25),
        ];
        match self {
            Effect::Sharpen => &SHARPEN,
            Effect::Tint => &TINT,
            Effect::Saturation => &SATURATION,
            Effect::SoftFocus => &SOFT_FOCUS,
            Effect::Glow => &GLOW,
            Effect::FocalBlackAndWhite => &FOCAL,
            Effect::GraduatedTint => &GRADUATED,
            _ => &[],
        }
    }

    pub fn has_colour(self) -> bool {
        matches!(
            self,
            Effect::Tint | Effect::FilteredBlackAndWhite | Effect::GraduatedTint
        )
    }

    /// Whether the effect is placed by clicking on the picture.
    pub fn has_point(self) -> bool {
        matches!(
            self,
            Effect::SoftFocus | Effect::FocalBlackAndWhite | Effect::GraduatedTint
        )
    }

    /// Applied by one click, with nothing to set.
    pub fn immediate(self) -> bool {
        self.settings().is_empty() && !self.has_colour()
    }

    /// `point` is where on the stored (unturned) picture the effect sits,
    /// except for the graduated tint, which follows the picture as shown.
    pub fn build(self, values: [f32; 2], colour: [u8; 3], point: (f32, f32)) -> Filter {
        let [a, b] = values.map(number);
        let (x, y) = (number(point.0), number(point.1));
        let args = match self {
            Effect::Sharpen | Effect::Saturation => vec![a],
            Effect::Tint => vec![a, color(colour)],
            Effect::SoftFocus | Effect::FocalBlackAndWhite => vec![x, y, a, b],
            Effect::Glow => vec![a, b],
            Effect::FilteredBlackAndWhite => vec![color(colour)],
            Effect::GraduatedTint => vec![x, y, a, b, color(colour)],
            _ => Vec::new(),
        };
        Filter::with_args(self.filter(), args)
    }

    fn defaults(self) -> [f32; 2] {
        let settings = self.settings();
        [0, 1].map(|i| settings.get(i).map_or(0., |s| s.default))
    }
}

/// The crop shapes Picasa offers: a label and width to height. `(0, 0)` is
/// any shape, `(-1, -1)` the shape the picture has now.
pub(super) const CROP_SHAPES: [(&str, f32, f32); 9] = [
    ("crop.manual", 0., 0.),
    ("crop.current", -1., -1.),
    ("crop.square", 1., 1.),
    ("crop.4x6", 3., 2.),
    ("crop.5x7", 7., 5.),
    ("crop.8x10", 5., 4.),
    ("crop.4x3", 4., 3.),
    ("crop.16x10", 16., 10.),
    ("crop.16x9", 16., 9.),
];

/// Colours offered for tints, filters and captions.
pub(super) const PALETTE: [[u8; 3]; 14] = [
    [255, 255, 255],
    [0, 0, 0],
    [128, 128, 128],
    [220, 40, 40],
    [240, 130, 30],
    [250, 210, 40],
    [140, 200, 60],
    [40, 150, 70],
    [60, 190, 200],
    [50, 120, 220],
    [40, 60, 150],
    [140, 80, 200],
    [230, 100, 170],
    [130, 85, 50],
];

pub(super) enum CropDrag {
    /// Stretching the rectangle from a fixed corner.
    Draw { anchor: (f32, f32) },
    /// Moving it, held this far from its top left corner.
    Move { grab: (f32, f32) },
}

/// What replaces the tabs while something is being set up. Positions are
/// fractions of the picture as shown (turned), from its top left corner.
pub(super) enum Tool {
    Crop {
        /// Left, top, right, bottom.
        rect: Option<[f32; 4]>,
        shape: usize,
        /// Whether a shape wider than tall is used standing up.
        turned: bool,
        drag: Option<CropDrag>,
    },
    Straighten {
        amount: f32,
    },
    Text {
        block: TextBlock,
        /// The picture's other captions, which this tool leaves alone.
        others: Vec<TextBlock>,
        grab: Option<(f32, f32)>,
    },
    Effect {
        effect: Effect,
        values: [f32; 2],
        colour: [u8; 3],
        point: (f32, f32),
    },
    PickNeutral,
    /// Picasa's "Add a person manually": a box around a face.
    Face {
        rect: Option<[f32; 4]>,
        /// The corner the box is being stretched from.
        anchor: Option<(f32, f32)>,
    },
}

/// Where a point of the stored picture is once the picture is turned.
fn to_view(quarter_turns: u8, (u, v): (f32, f32)) -> (f32, f32) {
    match quarter_turns % 4 {
        0 => (u, v),
        1 => (1. - v, u),
        2 => (1. - u, 1. - v),
        _ => (v, 1. - u),
    }
}

fn from_view(quarter_turns: u8, (x, y): (f32, f32)) -> (f32, f32) {
    match quarter_turns % 4 {
        0 => (x, y),
        1 => (y, 1. - x),
        2 => (1. - x, 1. - y),
        _ => (1. - y, x),
    }
}

fn ordered(a: (f32, f32), b: (f32, f32)) -> [f32; 4] {
    [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
}

/// A rectangle from `anchor` towards `to`, inside the picture, and of the
/// given shape if there is one. `shape` is width over height, both as
/// fractions of the picture.
fn stretch(anchor: (f32, f32), to: (f32, f32), shape: Option<f32>) -> [f32; 4] {
    let to = (to.0.clamp(0., 1.), to.1.clamp(0., 1.));
    let Some(shape) = shape else {
        return ordered(anchor, to);
    };
    let (right, down) = (to.0 >= anchor.0, to.1 >= anchor.1);
    let (mut width, mut height) = ((to.0 - anchor.0).abs(), (to.1 - anchor.1).abs());
    if width / shape > height {
        height = width / shape;
    } else {
        width = height * shape;
    }
    let room_x = if right { 1. - anchor.0 } else { anchor.0 };
    let room_y = if down { 1. - anchor.1 } else { anchor.1 };
    let fit = (room_x / width.max(1e-6))
        .min(room_y / height.max(1e-6))
        .min(1.);
    let (width, height) = (width * fit, height * fit);
    let corner = (
        anchor.0 + if right { width } else { -width },
        anchor.1 + if down { height } else { -height },
    );
    ordered(anchor, corner)
}

/// The largest rectangle of a shape that fits in the picture, centred.
fn largest(shape: f32) -> [f32; 4] {
    let (width, height) = if shape > 1. {
        (1., 1. / shape)
    } else {
        (shape, 1.)
    };
    // A little in from the edge, so the handles are easy to grab.
    let (width, height) = (width * 0.9, height * 0.9);
    [
        (1. - width) / 2.,
        (1. - height) / 2.,
        f32::midpoint(1., width),
        f32::midpoint(1., height),
    ]
}

fn is_crop(filter: &Filter) -> bool {
    matches!(filter.name.as_str(), "crop64" | "crop")
}

impl Viewer {
    pub(super) fn new(key: Key, id: PhotoId) -> Self {
        Viewer {
            key,
            id,
            image: None,
            pixels: None,
            failed: false,
            task: None,
            working: None,
            render_task: None,
            tab: Tab::Basic,
            tool: None,
            pending: None,
            session: None,
            neutral: None,
            previews: Vec::new(),
            previews_for: None,
            previews_task: None,
            bounds: Rc::new(Cell::new(Bounds::default())),
            zoom: None,
            pan: (0., 0.),
            pan_from: None,
            full: None,
            full_task: None,
            sharp: false,
            room: Rc::new(Cell::new(Bounds::default())),
            faces: Vec::new(),
            ignored: Vec::new(),
            video: None,
            histogram: None,
        }
    }

    /// The position of a point of the window on the picture, as fractions.
    fn fraction(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = self.bounds.get();
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if width < 1. || height < 1. {
            return None;
        }
        Some((
            f32::from(position.x - bounds.origin.x) / width,
            f32::from(position.y - bounds.origin.y) / height,
        ))
    }

    /// Width over height of the picture as it is drawn.
    fn shown_shape(&self) -> f32 {
        let bounds = self.bounds.get();
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if height < 1. { 1. } else { width / height }
    }
}

impl MosaicApp {
    pub(super) fn knob(&self, knob: Knob) -> &Entity<SliderState> {
        &self.knobs[Knob::ALL.iter().position(|k| *k == knob).unwrap_or(0)]
    }

    fn knob_value(&self, knob: Knob, cx: &App) -> f32 {
        self.knob(knob).read(cx).value().end()
    }

    fn set_knob(&self, knob: Knob, value: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.knob(knob)
            .update(cx, |slider, cx| slider.set_value(value, window, cx));
    }

    /// The edit list of the photo in the viewer, as saved in the ini.
    fn chain(&self) -> Vec<Filter> {
        self.viewer
            .as_ref()
            .map_or_default(|v| self.library.info(v.id).edits.filters.clone())
    }

    /// Whether the last edit of the list is the one the sliders of this
    /// visit to the tab made, which further slider moves then adjust.
    fn in_session(&self, name: &str) -> bool {
        let chain = self.chain();
        self.viewer.as_ref().is_some_and(|v| {
            v.session == Some((filter_name(name), chain.len()))
                && chain.last().is_some_and(|f| f.name == name)
        })
    }

    /// What the picture is drawn with: the saved edits, changed by whatever
    /// is being set up but not yet applied.
    pub(super) fn preview_edits(&self) -> Option<Edits> {
        let viewer = self.viewer.as_ref()?;
        let mut edits = self.library.info(viewer.id).edits.clone();
        if let Some(pending) = &viewer.pending {
            if self.in_session(&pending.name) {
                edits.filters.pop();
            }
            if !is_neutral(pending) {
                edits.filters.push(pending.clone());
            }
        }
        match &viewer.tool {
            Some(Tool::Crop { .. }) => edits = edits.uncropped(),
            Some(Tool::Straighten { amount }) => set_tilt(&mut edits.filters, *amount),
            Some(Tool::Text { block, others, .. }) => {
                edits.text.clone_from(others);
                if !block.text.trim().is_empty() {
                    edits.text.push(block.clone());
                }
            }
            Some(Tool::Effect {
                effect,
                values,
                colour,
                point,
            }) => {
                let point = if *effect == Effect::GraduatedTint {
                    *point
                } else {
                    from_view(edits.rotation, *point)
                };
                edits.filters.push(effect.build(*values, *colour, point));
            }
            Some(Tool::PickNeutral | Tool::Face { .. }) | None => {}
        }
        Some(edits)
    }

    /// Draws the picture again, off the UI thread. A newer call abandons
    /// one still running, which is what keeps a dragged slider fluid.
    pub(super) fn refresh_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edits) = self.preview_edits() else {
            return;
        };
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        // A slider being dragged is followed on the smaller picture even
        // when zoomed in: the full one takes too long to keep up with it.
        let full = viewer.full.clone().filter(|_| viewer.wants_full());
        let full = full.filter(|_| viewer.pending.is_none());
        let sharp = full.is_some();
        let Some(working) = full.or_else(|| viewer.working.clone()) else {
            return;
        };
        let id = viewer.id;
        let pixels = edits.output_size(working.full_size.0, working.full_size.1);
        let counted = self.settings.histogram;
        viewer.render_task = Some(cx.spawn_in(window, async move |view, cx| {
            let (image, plot) = cx
                .background_spawn(async move {
                    let picture = working.render(&edits);
                    // Of the picture as it is drawn, so that the
                    // histogram is of what is seen, edits and all.
                    let plot = counted.then(|| properties::plot(&picture));
                    (images::to_render_image(picture), plot)
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                let shown = view.settings.histogram;
                let mut stale = Vec::new();
                match &mut view.viewer {
                    Some(viewer) if viewer.id == id => {
                        stale.extend(viewer.image.replace(image));
                        viewer.pixels = Some(pixels);
                        viewer.sharp = sharp;
                        // Hidden while it was counted, it is not wanted.
                        match plot {
                            Some(plot) if shown => stale.extend(viewer.histogram.replace(plot)),
                            plot => stale.extend(plot),
                        }
                    }
                    _ => {
                        stale.push(image);
                        stale.extend(plot);
                    }
                }
                for image in stale {
                    cx.drop_image(image, Some(window));
                }
                cx.notify();
            })
            .ok();
        }));
        self.refresh_previews(window, cx);
    }

    /// The small pictures on the effect buttons, showing each effect on
    /// this photo as it is now.
    fn refresh_previews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const PREVIEW_PIXELS: u32 = 96;
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        if viewer.tab != Tab::Effects || viewer.tool.is_some() {
            return;
        }
        let Some(working) = viewer.working.clone() else {
            return;
        };
        let id = viewer.id;
        let edits = self.library.info(id).edits.clone();
        let wanted = (id, format!("{edits:?}"));
        if viewer.previews_for.as_ref() == Some(&wanted) {
            return;
        }
        viewer.previews_for = Some(wanted.clone());
        viewer.previews_task = Some(cx.spawn_in(window, async move |view, cx| {
            let images = cx
                .background_spawn(async move {
                    let small = Working::new(working.image.clone(), PREVIEW_PIXELS);
                    let small = Working {
                        scale: small.scale * working.scale,
                        ..small
                    };
                    Effect::ALL.map(|effect| {
                        let mut edits = edits.clone();
                        let filter = effect.build(effect.defaults(), [255; 3], (0.5, 0.5));
                        edits.filters.push(filter);
                        images::render_working(&small, &edits)
                    })
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                let stale = match &mut view.viewer {
                    Some(viewer) if viewer.previews_for.as_ref() == Some(&wanted) => {
                        std::mem::replace(&mut viewer.previews, images.to_vec())
                    }
                    _ => images.to_vec(),
                };
                for image in stale {
                    cx.drop_image(image, Some(window));
                }
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn set_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.end_session(window, cx);
        if let Some(viewer) = &mut self.viewer {
            viewer.tab = tab;
            viewer.tool = None;
        }
        self.refresh_picture(window, cx);
        cx.notify();
    }

    /// The sliders go back to their start: the next move begins a new edit
    /// instead of adjusting the last one.
    pub(super) fn end_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(viewer) = &mut self.viewer {
            viewer.session = None;
            viewer.pending = None;
            viewer.neutral = None;
        }
        for knob in [
            Knob::Fill,
            Knob::TuneFill,
            Knob::Highlights,
            Knob::Shadows,
            Knob::Temperature,
        ] {
            self.set_knob(knob, 0., window, cx);
        }
    }

    fn tuning_filter(&self, knob: Knob, cx: &App) -> Filter {
        if knob == Knob::Fill {
            return Filter::with_args("fill", [number(self.knob_value(Knob::Fill, cx))]);
        }
        let neutral = self.viewer.as_ref().and_then(|v| v.neutral);
        Filter::with_args(
            "finetune2",
            [
                number(self.knob_value(Knob::TuneFill, cx)),
                number(self.knob_value(Knob::Highlights, cx)),
                number(self.knob_value(Knob::Shadows, cx)),
                neutral.map_or_else(|| "00000000".to_owned(), color),
                number(self.knob_value(Knob::Temperature, cx)),
            ],
        )
    }

    /// Saves the edit the tuning sliders describe: in place of the one this
    /// visit already made, or as a new one.
    fn commit_tuning(&mut self, filter: &Filter, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.viewer.as_ref().map(|v| v.id) else {
            return;
        };
        if self.busy {
            return;
        }
        let mut chain = self.chain();
        if self.in_session(&filter.name) {
            chain.pop();
        }
        let session = if is_neutral(filter) {
            None
        } else {
            chain.push(filter.clone());
            Some((filter_name(&filter.name), chain.len()))
        };
        self.write_chains(&[id], cx, |filters, redo| {
            filters.clone_from(&chain);
            redo.clear();
        });
        if let Some(viewer) = &mut self.viewer {
            viewer.pending = None;
            viewer.session = session;
        }
        self.refresh_picture(window, cx);
    }

    pub(super) fn on_knob(
        &mut self,
        knob: Knob,
        value: f32,
        released: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        match (knob, &mut viewer.tool) {
            (
                Knob::Fill | Knob::TuneFill | Knob::Highlights | Knob::Shadows | Knob::Temperature,
                None,
            ) => {
                let filter = self.tuning_filter(knob, cx);
                if released {
                    self.commit_tuning(&filter, window, cx);
                    return;
                }
                if let Some(viewer) = &mut self.viewer {
                    viewer.pending = Some(filter);
                }
            }
            (Knob::Straighten, Some(Tool::Straighten { amount })) => *amount = value,
            (Knob::ParamA | Knob::ParamB, Some(Tool::Effect { effect, values, .. })) => {
                let index = usize::from(knob == Knob::ParamB);
                if let Some(setting) = effect.settings().get(index) {
                    values[index] = setting.value(value);
                }
            }
            (Knob::TextSize, Some(Tool::Text { block, .. })) => block.size = value,
            (Knob::TextAngle, Some(Tool::Text { block, .. })) => {
                block.rotation = value.to_radians();
            }
            (Knob::TextOpacity, Some(Tool::Text { block, .. })) => block.style.opacity = value,
            _ => return,
        }
        self.refresh_picture(window, cx);
        cx.notify();
    }

    /// Changes the edit list (and the list of undone edits) of each photo.
    fn write_chains(
        &mut self,
        targets: &[PhotoId],
        cx: &mut Context<Self>,
        change: impl Fn(&mut Vec<Filter>, &mut Vec<Filter>),
    ) {
        // A save in progress writes the same ini when it ends.
        if targets.is_empty() || self.busy {
            return;
        }
        self.library_will_change();
        self.error = None;
        for &id in targets {
            let info = self.library.info(id);
            // No edit is for a video, whatever else is selected with it.
            if info.video {
                continue;
            }
            let (mut filters, mut redo) = (info.edits.filters.clone(), info.redo.clone());
            change(&mut filters, &mut redo);
            // Undo with nothing to undo must not rewrite the ini.
            if filters == info.edits.filters && redo == info.redo {
                continue;
            }
            if let Err(e) = self.library.update_meta(id, |meta, name| {
                meta.set_filters(name, &filters);
                meta.set_redo(name, &redo);
            }) {
                let folder = self.library.folders[id.folder].path.display();
                self.error = Some(t!("error.save_change", folder = folder, error = e).into_owned());
                break;
            }
        }
        self.library_changed(cx);
    }

    /// Adds an edit to every photo the buttons act on.
    pub(super) fn append_edit(
        &mut self,
        filter: &Filter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_session(window, cx);
        let targets = self.targets();
        self.write_chains(&targets, cx, |filters, redo| {
            filters.push(filter.clone());
            redo.clear();
        });
        self.refresh_picture(window, cx);
    }

    /// One of the edits of Picasa's Batch Edit menu, on every chosen photo.
    pub(super) fn batch_edit(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let filter = match name {
            // Sharpening has a strength; this is where Picasa's slider starts.
            "unsharp2" => Filter::with_args(name, [number(0.6)]),
            _ => Filter::flag(name),
        };
        self.append_edit(&filter, window, cx);
    }

    /// The name of the edit Undo would take back, if there is one.
    pub(super) fn undo_name(&self) -> Option<String> {
        let targets = self.targets();
        let last = self.library.info(*targets.first()?).edits.filters.last()?;
        Some(edit_name(&last.name))
    }

    pub(super) fn redo_name(&self) -> Option<String> {
        let targets = self.targets();
        let next = self.library.info(*targets.first()?).redo.last()?;
        Some(edit_name(&next.name))
    }

    pub(super) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_tool(window, cx);
        self.end_session(window, cx);
        let targets = self.targets();
        self.write_chains(&targets, cx, |filters, redo| {
            if let Some(last) = filters.pop() {
                redo.push(last);
            }
        });
        self.refresh_picture(window, cx);
    }

    pub(super) fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_tool(window, cx);
        self.end_session(window, cx);
        let targets = self.targets();
        self.write_chains(&targets, cx, |filters, redo| {
            if let Some(next) = redo.pop() {
                filters.push(next);
            }
        });
        self.refresh_picture(window, cx);
    }

    /// Picasa's Copy All Effects: everything but the edits that only make
    /// sense on the photo they were made on.
    pub(super) fn copy_effects(&mut self, cx: &mut Context<Self>) {
        // Of the photo selected here, if there is one: what is held from
        // elsewhere comes before it in the tray.
        let from = self.selection().first().copied();
        let Some(id) = from.or_else(|| self.targets().first().copied()) else {
            return;
        };
        self.copied = self
            .library
            .info(id)
            .edits
            .filters
            .iter()
            .filter(|f| !is_crop(f) && !matches!(f.name.as_str(), "redeye" | "retouch"))
            .cloned()
            .collect();
        cx.notify();
    }

    pub(super) fn paste_effects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.copied.is_empty() {
            return;
        }
        self.end_session(window, cx);
        let copied = self.copied.clone();
        let targets = self.targets();
        self.write_chains(&targets, cx, |filters, redo| {
            filters.extend(copied.iter().cloned());
            redo.clear();
        });
        self.refresh_picture(window, cx);
    }

    pub(super) fn has_unsaved(&self, targets: &[PhotoId]) -> bool {
        targets
            .iter()
            .any(|&id| !self.library.info(id).edits.is_identity())
    }

    pub(super) fn has_edits_or_original(&self, targets: &[PhotoId]) -> bool {
        self.has_unsaved(targets) || self.has_original(targets)
    }

    pub(super) fn has_original(&self, targets: &[PhotoId]) -> bool {
        targets
            .iter()
            .any(|&id| self.library.photo(id).original.is_some())
    }

    /// Picasa's Save: writes the edits into the photos, keeping the
    /// originals aside.
    pub(super) fn save_targets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let unsaved: Vec<PhotoId> = self
            .targets()
            .into_iter()
            .filter(|&id| !self.library.info(id).edits.is_identity())
            .collect();
        // A photo with an edit that is not drawn here is left as it is:
        // saving it would drop that edit from the picture.
        let (targets, held_back): (Vec<PhotoId>, Vec<PhotoId>) = unsaved
            .into_iter()
            .partition(|&id| self.library.info(id).edits.unsupported.is_empty());
        let raw = targets
            .iter()
            .filter(|&&id| mosaic_library::raw::is_raw(&self.library.photo(id).path));
        let raw = raw.count() as u64;
        self.rewrite_files(&targets, window, cx, |dir, name| {
            save::save(dir, name).map(|_| ()).map_err(|e| e.to_string())
        });
        // Shown once the saving is over, unless it failed.
        self.notice = (raw > 0).then(|| i18n::plural("raw.saved_beside", raw));
        if let Some(&id) = held_back.first() {
            let edits: Vec<String> = self
                .library
                .info(id)
                .edits
                .unsupported
                .iter()
                .map(|name| edit_name(name))
                .collect();
            let file = &self.library.photo(id).file_name;
            self.error = Some(
                t!(
                    "error.save_unsupported",
                    file = file,
                    edits = edits.join(", ")
                )
                .into_owned(),
            );
            cx.notify();
        }
    }

    /// Picasa's Revert, or with `keep_edits` its Undo Save.
    pub(super) fn revert_targets(
        &mut self,
        keep_edits: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let targets = self.targets();
        self.rewrite_files(&targets, window, cx, move |dir, name| {
            save::revert(dir, name, keep_edits).map_err(|e| e.to_string())
        });
    }

    /// Runs `work` for each photo off the UI thread, then reads the changed
    /// folders again.
    fn rewrite_files(
        &mut self,
        targets: &[PhotoId],
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl Fn(&std::path::Path, &str) -> Result<(), String> + Send + 'static,
    ) {
        if targets.is_empty() || self.busy {
            return;
        }
        self.cancel_tool(window, cx);
        self.end_session(window, cx);
        // Saving a RAW file writes a new file beside it, which only
        // looking through the folder again finds.
        let mut grown: Vec<PathBuf> = targets
            .iter()
            .filter(|&&id| mosaic_library::raw::is_raw(&self.library.photo(id).path))
            .map(|&id| self.library.folders[id.folder].path.clone())
            .collect();
        grown.dedup();
        let jobs: Vec<(PathBuf, String)> = targets
            .iter()
            .map(|&id| {
                let folder = &self.library.folders[id.folder];
                (
                    folder.path.clone(),
                    folder.photos[id.photo].file_name.clone(),
                )
            })
            .collect();
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |view, cx| {
            let (folders, failure) = cx
                .background_spawn(async move {
                    let mut folders: Vec<PathBuf> = Vec::new();
                    let mut failure = None;
                    for (dir, name) in jobs {
                        let result = work(&dir, &name);
                        if !folders.contains(&dir) {
                            folders.push(dir);
                        }
                        if let Err(e) = result {
                            failure = Some((name, e));
                            break;
                        }
                    }
                    (folders, failure)
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.library_will_change();
                // By path: the library may have been read again meanwhile,
                // which moves the folders about.
                for path in folders {
                    let found = view.library.folders.iter().position(|f| f.path == path);
                    if let Some(folder) = found {
                        let _ = view.library.refresh_folder(folder);
                    }
                }
                if let Some((file, error)) = failure {
                    view.error =
                        Some(t!("error.save_photo", file = file, error = error).into_owned());
                }
                view.library_changed(cx);
                if !grown.is_empty() {
                    view.rescan_now(&grown, window, cx);
                }
                // The file under the viewer may be a different one now.
                if view.viewer.is_some() {
                    view.load_viewer_image(window, cx);
                }
                view.end_busy(window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn start_crop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_session(window, cx);
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let edits = &self.library.info(viewer.id).edits;
        let rect = match edits.crop() {
            Some(mosaic_library::render::Crop::Fractions(rect)) => {
                let (left, top, right, bottom) = rect.to_fractions();
                let a = to_view(edits.rotation, (left, top));
                let b = to_view(edits.rotation, (right, bottom));
                Some(ordered(a, b))
            }
            _ => None,
        };
        viewer.use_tool(Tool::Crop {
            rect,
            shape: 0,
            turned: false,
            drag: None,
        });
        self.refresh_picture(window, cx);
        cx.notify();
    }

    /// Width over height of crop shape `index`, as fractions of the
    /// picture shown, or `None` for a free shape.
    fn crop_shape(&self, index: usize, turned: bool) -> Option<f32> {
        let (_, width, height) = CROP_SHAPES[index];
        if width == 0. {
            return None;
        }
        if width < 0. {
            return Some(1.);
        }
        let picture = self.viewer.as_ref()?.shown_shape();
        // A shape lies the way the picture does unless it was turned.
        let lying = (picture >= 1.) != turned;
        let shape = if lying {
            width / height
        } else {
            height / width
        };
        Some(shape / picture)
    }

    pub(super) fn set_crop_shape(&mut self, index: usize, turn: bool, cx: &mut Context<Self>) {
        let Some(Tool::Crop { turned, .. }) = self.viewer.as_ref().and_then(|v| v.tool.as_ref())
        else {
            return;
        };
        let turned = *turned != turn;
        let wanted = self.crop_shape(index, turned);
        if let Some(Tool::Crop {
            rect,
            shape,
            turned: now,
            ..
        }) = self.viewer.as_mut().and_then(|v| v.tool.as_mut())
        {
            *shape = index;
            *now = turned;
            if let Some(wanted) = wanted {
                *rect = Some(largest(wanted));
            }
        }
        cx.notify();
    }

    pub(super) fn start_straighten(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_session(window, cx);
        let amount = self
            .chain()
            .iter()
            .find(|f| f.name == "tilt")
            .and_then(|f| f.arg_f32(1))
            .unwrap_or(0.);
        self.set_knob(Knob::Straighten, amount, window, cx);
        if let Some(viewer) = &mut self.viewer {
            viewer.use_tool(Tool::Straighten { amount });
        }
        cx.notify();
    }

    pub(super) fn start_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_session(window, cx);
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let mut others = self.library.info(viewer.id).edits.text.clone();
        // The last caption is the one worked on; the tool makes a first one.
        let block = others.pop().unwrap_or_else(|| TextBlock {
            text: String::new(),
            font: mosaic_library::text::default_family(),
            x: 0.1,
            y: 0.42,
            size: 0.1,
            rotation: 0.,
            style: TextStyle::default(),
        });
        let (size, angle, opacity) = (block.size, block.rotation, block.style.opacity);
        let text = block.text.replace('\n', " ");
        viewer.use_tool(Tool::Text {
            block,
            others,
            grab: None,
        });
        self.set_knob(Knob::TextSize, size, window, cx);
        self.set_knob(Knob::TextAngle, angle.to_degrees(), window, cx);
        self.set_knob(Knob::TextOpacity, opacity, window, cx);
        self.caption
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.caption.read(cx).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub(super) fn start_effect(
        &mut self,
        effect: Effect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if effect.immediate() {
            self.append_edit(&Filter::flag(effect.filter()), window, cx);
            return;
        }
        self.end_session(window, cx);
        let values = effect.defaults();
        for (knob, (setting, value)) in [Knob::ParamA, Knob::ParamB]
            .into_iter()
            .zip(effect.settings().iter().zip(values))
        {
            self.set_knob(knob, setting.position(value), window, cx);
        }
        if let Some(viewer) = &mut self.viewer {
            viewer.use_tool(Tool::Effect {
                effect,
                values,
                colour: [255; 3],
                point: (0.5, 0.5),
            });
        }
        self.refresh_picture(window, cx);
        cx.notify();
    }

    pub(super) fn start_neutral_pick(&mut self, cx: &mut Context<Self>) {
        if let Some(viewer) = &mut self.viewer {
            viewer.use_tool(Tool::PickNeutral);
        }
        cx.notify();
    }

    pub(super) fn cancel_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        if viewer.tool.take().is_some() {
            self.focus.focus(window, cx);
            self.refresh_picture(window, cx);
            cx.notify();
        }
    }

    pub(super) fn apply_tool(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The tool stays open, to be applied once the save is over.
        if self.busy {
            return;
        }
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        let id = viewer.id;
        let rotation = self.library.info(id).edits.rotation;
        match viewer.tool.take() {
            Some(Tool::Crop {
                rect: Some(rect), ..
            }) => {
                let a = from_view(rotation, (rect[0], rect[1]));
                let b = from_view(rotation, (rect[2], rect[3]));
                let [left, top, right, bottom] = ordered(a, b);
                let crop = Filter::crop64(Rect64::from_fractions(left, top, right, bottom));
                self.write_chains(&[id], cx, |filters, redo| {
                    // As Picasa does: cropping again right after a crop
                    // replaces it, otherwise the new crop joins the list.
                    match filters.last_mut() {
                        Some(last) if last.name == "crop64" => *last = crop.clone(),
                        _ => filters.push(crop.clone()),
                    }
                    redo.clear();
                });
            }
            Some(Tool::Straighten { amount }) => {
                self.write_chains(&[id], cx, |filters, redo| {
                    set_tilt(filters, amount);
                    redo.clear();
                });
            }
            Some(Tool::Text {
                block, mut others, ..
            }) => {
                if !block.text.trim().is_empty() {
                    others.push(block);
                }
                self.write_text(id, &others, cx);
            }
            Some(Tool::Effect {
                effect,
                values,
                colour,
                point,
            }) => {
                let point = if effect == Effect::GraduatedTint {
                    point
                } else {
                    from_view(rotation, point)
                };
                let filter = effect.build(values, colour, point);
                self.write_chains(&[id], cx, |filters, redo| {
                    filters.push(filter.clone());
                    redo.clear();
                });
            }
            // A face is named, in the People panel, not applied.
            Some(face @ Tool::Face { .. }) => {
                viewer.tool = Some(face);
                return;
            }
            Some(Tool::Crop { rect: None, .. } | Tool::PickNeutral) | None => {}
        }
        self.focus.focus(window, cx);
        self.refresh_picture(window, cx);
        cx.notify();
    }

    fn write_text(&mut self, id: PhotoId, blocks: &[TextBlock], cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.library_will_change();
        self.error = None;
        if let Err(e) = self
            .library
            .update_meta(id, |meta, name| meta.set_text(name, blocks))
        {
            let folder = self.library.folders[id.folder].path.display();
            self.error = Some(t!("error.save_change", folder = folder, error = e).into_owned());
        }
        self.library_changed(cx);
    }

    /// Picasa's Clear All in the Text tool.
    pub(super) fn clear_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        viewer.tool = None;
        let id = viewer.id;
        self.write_text(id, &[], cx);
        self.focus.focus(window, cx);
        self.refresh_picture(window, cx);
    }

    /// Changes the caption or effect being set up, and shows the result.
    pub(super) fn change_tool(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Tool),
    ) {
        if let Some(tool) = self.viewer.as_mut().and_then(|v| v.tool.as_mut()) {
            change(tool);
            self.refresh_picture(window, cx);
            cx.notify();
        }
    }

    pub(super) fn picture_down(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = &self.viewer else {
            return;
        };
        let Some(at) = viewer.fraction(position) else {
            return;
        };
        let bounds = viewer.bounds.get();
        let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if matches!(viewer.tool, Some(Tool::PickNeutral)) {
            self.pick_neutral(at, window, cx);
            return;
        }
        let Some(tool) = self.viewer.as_mut().and_then(|v| v.tool.as_mut()) else {
            return;
        };
        match tool {
            Tool::Crop { rect, drag, .. } => {
                const HANDLE: f32 = 14.;
                let near = |corner: (f32, f32)| {
                    ((corner.0 - at.0) * size.0).abs() < HANDLE
                        && ((corner.1 - at.1) * size.1).abs() < HANDLE
                };
                *drag = Some(match *rect {
                    Some([l, t, r, b]) => {
                        // Grabbing a corner stretches from the opposite one.
                        let corners = [
                            ((l, t), (r, b)),
                            ((r, t), (l, b)),
                            ((l, b), (r, t)),
                            ((r, b), (l, t)),
                        ];
                        if let Some((_, opposite)) = corners.into_iter().find(|(c, _)| near(*c)) {
                            CropDrag::Draw { anchor: opposite }
                        } else if (l..=r).contains(&at.0) && (t..=b).contains(&at.1) {
                            CropDrag::Move {
                                grab: (at.0 - l, at.1 - t),
                            }
                        } else {
                            CropDrag::Draw { anchor: at }
                        }
                    }
                    None => CropDrag::Draw { anchor: at },
                });
            }
            Tool::Text { block, grab, .. } => *grab = Some((at.0 - block.x, at.1 - block.y)),
            Tool::Face { anchor, .. } => *anchor = Some((at.0.clamp(0., 1.), at.1.clamp(0., 1.))),
            Tool::Effect { effect, point, .. } if effect.has_point() => {
                *point = (at.0.clamp(0., 1.), at.1.clamp(0., 1.));
                self.refresh_picture(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    pub(super) fn picture_move(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = &self.viewer else {
            return;
        };
        let Some(at) = viewer.fraction(position) else {
            return;
        };
        let wanted = match &viewer.tool {
            Some(Tool::Crop { shape, turned, .. }) => self.crop_shape(*shape, *turned),
            _ => None,
        };
        let Some(tool) = self.viewer.as_mut().and_then(|v| v.tool.as_mut()) else {
            return;
        };
        match tool {
            Tool::Crop {
                rect,
                drag: Some(drag),
                ..
            } => {
                match drag {
                    CropDrag::Draw { anchor } => *rect = Some(stretch(*anchor, at, wanted)),
                    CropDrag::Move { grab } => {
                        if let Some([l, t, r, b]) = *rect {
                            let (width, height) = (r - l, b - t);
                            let left = (at.0 - grab.0).clamp(0., 1. - width);
                            let top = (at.1 - grab.1).clamp(0., 1. - height);
                            *rect = Some([left, top, left + width, top + height]);
                        }
                    }
                }
                cx.notify();
            }
            Tool::Text {
                block,
                grab: Some(grab),
                ..
            } => {
                block.x = (at.0 - grab.0).clamp(-0.5, 1.);
                block.y = (at.1 - grab.1).clamp(-0.5, 1.);
                self.refresh_picture(window, cx);
            }
            Tool::Face {
                rect,
                anchor: Some(anchor),
            } => {
                *rect = Some(stretch(*anchor, at, None));
                cx.notify();
            }
            _ => {}
        }
    }

    pub(super) fn picture_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.viewer.as_mut().and_then(|v| v.tool.as_mut()) {
            Some(Tool::Face { rect, anchor }) => {
                let dragged = anchor.take().is_some();
                let small = people::SMALLEST_FACE;
                if rect.is_some_and(|[l, t, r, b]| r - l < small || b - t < small) {
                    *rect = None;
                }
                if dragged && rect.is_some() {
                    self.face_drawn(window, cx);
                }
                cx.notify();
            }
            Some(Tool::Crop { rect, drag, .. }) => {
                *drag = None;
                // A click without a drag leaves no rectangle to speak of.
                if rect.is_some_and(|[l, t, r, b]| r - l < 0.01 || b - t < 0.01) {
                    *rect = None;
                }
                cx.notify();
            }
            Some(Tool::Text { grab, .. }) => *grab = None,
            _ => {}
        }
    }

    /// Picasa's Neutral Color Picker: the colour clicked on becomes grey.
    fn pick_neutral(&mut self, at: (f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else {
            return;
        };
        viewer.tool = None;
        let Some(working) = viewer.working.clone() else {
            return;
        };
        // The colour is taken as it is before this visit's white balance,
        // which is the stage the pick is applied at.
        let mut edits = self.library.info(viewer.id).edits.clone();
        if self.in_session("finetune2") {
            edits.filters.pop();
        }
        edits.filters.push(Filter::with_args(
            "finetune2",
            [
                number(self.knob_value(Knob::TuneFill, cx)),
                number(self.knob_value(Knob::Highlights, cx)),
                number(self.knob_value(Knob::Shadows, cx)),
                "00000000".to_owned(),
                number(0.),
            ],
        ));
        edits.text.clear();
        let shown = working.render(&edits).into_rgb8();
        let (width, height) = shown.dimensions();
        let x = ((at.0 * width as f32) as u32).min(width.saturating_sub(1));
        let y = ((at.1 * height as f32) as u32).min(height.saturating_sub(1));
        // A few pixels around the click, so noise does not decide.
        let mut sum = [0u32; 3];
        let mut count = 0;
        for py in y.saturating_sub(2)..(y + 3).min(height) {
            for px in x.saturating_sub(2)..(x + 3).min(width) {
                for (total, value) in sum.iter_mut().zip(shown.get_pixel(px, py).0) {
                    *total += u32::from(value);
                }
                count += 1;
            }
        }
        let picked = sum.map(|total| (total / count.max(1)).max(1) as u8);
        if let Some(viewer) = &mut self.viewer {
            viewer.neutral = Some(picked);
        }
        let filter = self.tuning_filter(Knob::TuneFill, cx);
        self.commit_tuning(&filter, window, cx);
        cx.notify();
    }
}

/// The static name of a tuning filter, to remember which one a session made.
fn filter_name(name: &str) -> &'static str {
    if name == "fill" { "fill" } else { "finetune2" }
}

/// Whether a tuning edit changes nothing, and so need not be recorded.
fn is_neutral(filter: &Filter) -> bool {
    match filter.name.as_str() {
        "fill" => filter.arg_f32(1).unwrap_or(0.) == 0.,
        "finetune2" => {
            [1, 2, 3, 5]
                .iter()
                .all(|&i| filter.arg_f32(i).unwrap_or(0.) == 0.)
                && filter.arg_color(4).is_none_or(|c| c == [0; 3])
        }
        _ => false,
    }
}

/// A picture has one straightening: a new angle replaces it where it is.
fn set_tilt(filters: &mut Vec<Filter>, amount: f32) {
    let tilt = Filter::with_args("tilt", [number(amount), number(0.)]);
    let at = filters.iter().position(|f| f.name == "tilt");
    match (at, amount == 0.) {
        (Some(at), true) => drop(filters.remove(at)),
        (Some(at), false) => filters[at] = tilt,
        (None, true) => {}
        (None, false) => filters.push(tilt),
    }
}

/// What Picasa calls the edit stored under `filter`.
pub(super) fn edit_name(filter: &str) -> String {
    i18n::lookup(&format!("edit.{filter}")).unwrap_or_else(|| filter.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_positions_follow_the_turn() {
        for turns in 0..4 {
            let p = (0.2, 0.7);
            let there = to_view(turns, p);
            let back = from_view(turns, there);
            assert!((back.0 - p.0).abs() < 1e-6 && (back.1 - p.1).abs() < 1e-6);
        }
        // Turned clockwise, the stored top left corner is at the top right.
        assert_eq!(to_view(1, (0., 0.)), (1., 0.));
    }

    #[test]
    fn crop_rectangles_keep_their_shape_inside_the_picture() {
        assert_eq!(stretch((0.2, 0.2), (0.6, 0.9), None), [0.2, 0.2, 0.6, 0.9]);
        let [l, t, r, b] = stretch((0.5, 0.5), (0.9, 0.6), Some(1.));
        assert!((r - l - 0.4).abs() < 1e-6 && (b - t - 0.4).abs() < 1e-6);
        assert_eq!((l, t), (0.5, 0.5));
        // Dragged up and left past the edge: held inside, shape kept.
        let [l, t, r, b] = stretch((0.3, 0.2), (-1., -1.), Some(2.));
        assert!(l >= 0. && t >= 0. && ((r - l) / (b - t) - 2.).abs() < 1e-4);
        assert_eq!((r, b), (0.3, 0.2));
        let [l, t, r, b] = largest(2.);
        assert!(((r - l) / (b - t) - 2.).abs() < 1e-4 && l > 0. && t > 0.);
    }

    #[test]
    fn tuning_edits_that_change_nothing_are_not_kept() {
        let none = Filter::with_args(
            "finetune2",
            ["0.000000", "0.000000", "0.000000", "00000000", "0.000000"].map(str::to_owned),
        );
        assert!(is_neutral(&none));
        let mut picked = none.clone();
        picked.args[4] = "00808070".into();
        assert!(!is_neutral(&picked));
        assert!(!is_neutral(&Filter::flag("sepia")));

        let mut chain = vec![Filter::flag("bw")];
        set_tilt(&mut chain, 0.5);
        set_tilt(&mut chain, -0.25);
        assert_eq!(
            picasa_format::filters::format(&chain),
            "bw=1;tilt=1,-0.250000,0.000000;"
        );
        set_tilt(&mut chain, 0.);
        assert_eq!(chain.len(), 1);
    }
}
