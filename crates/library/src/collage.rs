//! Picasa's Picture Collage: several photos put together on one page, in
//! one of its six ways, and written as a new picture.
//!
//! A collage is measured in pages: the page is 1 tall and as wide as its
//! shape says. Where each photo goes is worked out by [`Collage::placed`],
//! which the drawing and the screen that lets photos be dragged both use.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places on a page, small and never negative where they are cast"
)]

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::codecs::jpeg::JpegEncoder;
use image::{RgbImage, imageops};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, Rect, SpreadMode, Stroke,
    Transform,
};

use crate::export::write_new;
use crate::print::{Photo, fitted, proof};
use crate::save::JPEG_QUALITY;

/// How far past its picture the handle that turns and sizes it is.
const HANDLE_REACH: f32 = 0.06;
/// The handle's radius.
pub const HANDLE_SIZE: f32 = 0.02;
/// The widest gap the Grid Spacing slider gives.
const WIDEST_GAP: f32 = 0.06;
/// How thick the ring of small pictures of a frame mosaic is.
const FRAME: f32 = 0.22;
/// What is drawn around a selected picture, on the screen only.
const SELECTION: [u8; 3] = [242, 140, 30];
/// The shape a photo is taken to have until it has been read.
pub const USUAL_SHAPE: f32 = 1.5;
/// How far a picture of a pile is turned at most when it is scattered,
/// in radians.
const MOST_TURNED: f32 = 0.3;
/// The longer side of the largest picture a pile starts with, as a part
/// of the page's shorter side: turned as far as it goes, a square one
/// still has all four corners on the page.
const MOST_OF_PAGE: f32 = 0.78;
/// A picture's longer side as a part of its place's shorter side, in a
/// pile of one and in a pile of very many.
const FEW: f32 = 0.8;
const MANY: f32 = 1.2;
/// No picture of a pile starts smaller than this, however many there
/// are: it could not be taken hold of.
const SMALLEST: f32 = 0.08;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    PicturePile,
    Mosaic,
    FrameMosaic,
    Grid,
    ContactSheet,
    MultipleExposure,
}

impl Style {
    pub const ALL: [Style; 6] = [
        Style::PicturePile,
        Style::Mosaic,
        Style::FrameMosaic,
        Style::Grid,
        Style::ContactSheet,
        Style::MultipleExposure,
    ];

    /// Whether the Grid Spacing slider means something.
    #[must_use]
    pub fn has_spacing(self) -> bool {
        matches!(self, Style::Mosaic | Style::FrameMosaic | Style::Grid)
    }

    /// Whether pictures can have a border.
    #[must_use]
    pub fn has_borders(self) -> bool {
        matches!(self, Style::PicturePile | Style::ContactSheet)
    }

    /// Whether the pictures can be put anywhere, turned and sized.
    #[must_use]
    pub fn is_free(self) -> bool {
        self == Style::PicturePile
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Border {
    None,
    #[default]
    White,
    Polaroid,
}

impl Border {
    /// How wide the border is at the sides and the top, and at the
    /// bottom, as parts of the picture's shorter side.
    fn widths(self) -> (f32, f32) {
        match self {
            Border::None => (0.0, 0.0),
            Border::White => (0.04, 0.04),
            Border::Polaroid => (0.05, 0.22),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    Colour([u8; 3]),
    /// One of the photos, filling the page.
    Picture(usize),
}

impl Default for Background {
    fn default() -> Self {
        Background::Colour([255; 3])
    }
}

/// The shapes of page Picasa's list had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// The screen, in pixels.
    Display(u32, u32),
    Square,
    FourBySix,
    FiveBySeven,
    EightByTen,
    Standard,
    Widescreen,
    Hd,
    A4,
    Letter,
}

impl Format {
    /// Longer side over shorter side.
    #[must_use]
    pub fn shape(self) -> f32 {
        match self {
            Format::Display(width, height) => {
                width.max(height).max(1) as f32 / width.min(height).max(1) as f32
            }
            Format::Square => 1.0,
            Format::FourBySix => 6.0 / 4.0,
            Format::FiveBySeven => 7.0 / 5.0,
            Format::EightByTen => 10.0 / 8.0,
            Format::Standard => 4.0 / 3.0,
            Format::Widescreen => 16.0 / 10.0,
            Format::Hd => 16.0 / 9.0,
            Format::A4 => 297.0 / 210.0,
            Format::Letter => 11.0 / 8.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    #[default]
    Landscape,
    Portrait,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub style: Style,
    pub border: Border,
    pub background: Background,
    pub format: Format,
    pub orientation: Orientation,
    pub shadows: bool,
    pub captions: bool,
    /// The Grid Spacing slider, 0 to 1.
    pub spacing: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            style: Style::default(),
            border: Border::default(),
            background: Background::default(),
            format: Format::FourBySix,
            orientation: Orientation::default(),
            shadows: true,
            captions: false,
            spacing: 0.25,
        }
    }
}

/// A photo of the collage. Where it is only counts in a picture pile;
/// the other styles go by the order of the pieces alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub photo: usize,
    /// The middle, in pages.
    pub x: f32,
    pub y: f32,
    /// The longer side, in pages.
    pub scale: f32,
    /// Clockwise, in radians.
    pub angle: f32,
}

/// Where a piece is on the page: the rectangle of its picture, about its
/// middle, before it is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub piece: usize,
    pub photo: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub angle: f32,
}

impl Placed {
    /// A point of the page, as the picture sees it: from its middle,
    /// along its own sides.
    fn local(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (dx, dy) = (x - self.x, y - self.y);
        let (sin, cos) = self.angle.sin_cos();
        (dx * cos + dy * sin, dy * cos - dx * sin)
    }

    #[must_use]
    pub fn contains(&self, point: (f32, f32)) -> bool {
        let (x, y) = self.local(point);
        x.abs() <= self.width / 2.0 && y.abs() <= self.height / 2.0
    }

    /// Where the handle that turns and sizes the picture is: off its
    /// right side, as Picasa's wheel had it.
    #[must_use]
    pub fn handle(&self) -> (f32, f32) {
        let reach = self.width / 2.0 + HANDLE_REACH;
        let (sin, cos) = self.angle.sin_cos();
        (self.x + reach * cos, self.y + reach * sin)
    }
}

struct Random(u64);

impl Random {
    /// `SplitMix64`: the same collage from the same seed, on any system.
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        let unit = (self.next() >> 40) as f32 / (1u64 << 24) as f32;
        low + (high - low) * unit
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for last in (1..items.len()).rev() {
            let other = (self.next() % (last as u64 + 1)) as usize;
            items.swap(last, other);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Collage {
    pub settings: Settings,
    /// From the bottom of the pile to its top; in the other styles, in
    /// the order the photos are laid out. The first is the middle of a
    /// frame mosaic.
    pub pieces: Vec<Piece>,
    seed: u64,
}

impl Collage {
    /// A collage of the photos numbered from 0 to `photos`, scattered.
    #[must_use]
    pub fn new(photos: usize, settings: Settings, seed: u64) -> Self {
        let mut collage = Collage {
            settings,
            pieces: (0..photos)
                .map(|photo| Piece {
                    photo,
                    x: 0.0,
                    y: 0.0,
                    scale: 0.0,
                    angle: 0.0,
                })
                .collect(),
            seed,
        };
        collage.scramble();
        collage
    }

    /// The page's width; its height is 1.
    #[must_use]
    pub fn page(&self) -> f32 {
        let shape = self.settings.format.shape();
        match self.settings.orientation {
            Orientation::Landscape => shape,
            Orientation::Portrait => 1.0 / shape,
        }
    }

    /// The size of the picture the collage is written as: the screen's
    /// own for a page of its shape, else `longest` on its longer side.
    #[must_use]
    pub fn pixels(&self, longest: u32) -> (u32, u32) {
        let (long, short) = match self.settings.format {
            Format::Display(width, height) => (width.max(height), width.min(height)),
            format => (longest, (longest as f32 / format.shape()).round() as u32),
        };
        match self.settings.orientation {
            Orientation::Landscape => (long.max(1), short.max(1)),
            Orientation::Portrait => (short.max(1), long.max(1)),
        }
    }

    /// The longer side no picture of a pile starts with more than: what
    /// leaves it whole on the page however it is turned, whatever its
    /// shape.
    fn largest(&self) -> f32 {
        MOST_OF_PAGE * self.page().min(1.0)
    }

    /// Moves a piece of the pile so that all of its picture is on the
    /// page. The picture's shape is not known when it is placed (the
    /// photo may not have been read), so it is taken to be square, which
    /// reaches furthest both ways.
    fn keep_on_page(piece: &mut Piece, page: f32) {
        let (sin, cos) = piece.angle.sin_cos();
        let reach = piece.scale * (sin.abs() + cos.abs()) / 2.0;
        let within = |at: f32, length: f32| {
            if 2.0 * reach < length {
                at.clamp(reach, length - reach)
            } else {
                length / 2.0
            }
        };
        piece.x = within(piece.x, page);
        piece.y = within(piece.y, 1.0);
    }

    /// Picasa's Scramble Collage: every picture of the pile somewhere
    /// else, turned another way. The page is shared out in rows, a place
    /// for each picture, and each picture is about as large as its place:
    /// a little smaller when there are few, to lie apart, and a little
    /// larger when there are many, to lie on one another.
    pub fn scramble(&mut self) {
        let mut random = Random(self.seed);
        self.seed = random.next();
        let page = self.page();
        let count = self.pieces.len().max(1);
        // As many rows as make the places largest, counting the
        // shorter side of a place: a photo may lie or stand.
        let place = |rows: usize| {
            let across = count.div_ceil(rows);
            (page / across as f32).min(1.0 / rows as f32)
        };
        let rows = (1..=count)
            .max_by(|a, b| place(*a).total_cmp(&place(*b)).then(b.cmp(a)))
            .unwrap_or(1);
        let crowd = 1.0 - 1.0 / (count as f32).sqrt();
        let scale = place(rows) * (FEW + (MANY - FEW) * crowd);
        let largest = self.largest();
        let mut places: Vec<usize> = (0..self.pieces.len()).collect();
        random.shuffle(&mut places);
        for (piece, place) in self.pieces.iter_mut().zip(places) {
            // The rows share the pictures out evenly, so that none is
            // left half empty.
            let row = place * rows / count;
            let first = (row * count).div_ceil(rows);
            let across = ((row + 1) * count).div_ceil(rows) - first;
            let (width, height) = (page / across as f32, 1.0 / rows as f32);
            piece.scale = (scale * random.between(0.9, 1.1)).clamp(SMALLEST.min(largest), largest);
            piece.angle = random.between(-MOST_TURNED, MOST_TURNED);
            // Anywhere in its place that it has room for, and a little
            // out of it when it has none: a row of three would else be
            // a band across a page left empty above and below.
            let mut aside = |length: f32| {
                let room = ((length - piece.scale) / 2.0).max(0.2 * length);
                random.between(-room, room)
            };
            piece.x = ((place - first) as f32 + 0.5) * width + aside(width);
            piece.y = (row as f32 + 0.5) * height + aside(height);
            Self::keep_on_page(piece, page);
        }
    }

    /// Picasa's Shuffle Pictures: the same places, other photos in them.
    pub fn shuffle(&mut self) {
        let mut random = Random(self.seed);
        self.seed = random.next();
        let mut photos: Vec<usize> = self.pieces.iter().map(|piece| piece.photo).collect();
        random.shuffle(&mut photos);
        for (piece, photo) in self.pieces.iter_mut().zip(photos) {
            piece.photo = photo;
        }
    }

    /// Puts one more photo on top, somewhere on the page.
    pub fn add(&mut self, photo: usize) {
        let mut random = Random(self.seed);
        self.seed = random.next();
        let page = self.page();
        let sizes = self.pieces.iter().map(|piece| piece.scale);
        let scale = sizes.fold(0.0, f32::max);
        let largest = self.largest();
        let mut piece = Piece {
            photo,
            x: random.between(0.25, 0.75) * page,
            y: random.between(0.25, 0.75),
            // As large as the largest there is, unless that one was
            // made larger than a picture starts.
            scale: if scale > 0.0 {
                scale.min(largest)
            } else {
                FEW * largest
            },
            angle: random.between(-MOST_TURNED, MOST_TURNED),
        };
        Self::keep_on_page(&mut piece, page);
        self.pieces.push(piece);
    }

    /// Takes a piece out, and says which photo it was.
    pub fn remove(&mut self, piece: usize) -> Option<usize> {
        (piece < self.pieces.len()).then(|| self.pieces.remove(piece).photo)
    }

    /// Moves a piece to the top of the pile, and says where it is now.
    pub fn bring_to_top(&mut self, piece: usize) -> usize {
        if piece < self.pieces.len() {
            let moved = self.pieces.remove(piece);
            self.pieces.push(moved);
        }
        self.pieces.len().saturating_sub(1)
    }

    pub fn send_to_bottom(&mut self, piece: usize) {
        if piece < self.pieces.len() {
            let moved = self.pieces.remove(piece);
            self.pieces.insert(0, moved);
        }
    }

    /// Makes a photo the middle of a frame mosaic. The one that was
    /// takes its place.
    pub fn set_centre(&mut self, piece: usize) {
        self.swap(0, piece);
    }

    /// Two pieces trade photos, and so places.
    pub fn swap(&mut self, a: usize, b: usize) {
        if a < self.pieces.len() && b < self.pieces.len() {
            let photo = self.pieces[a].photo;
            self.pieces[a].photo = self.pieces[b].photo;
            self.pieces[b].photo = photo;
        }
    }

    /// Puts the middle of a piece of the pile somewhere, on the page.
    pub fn move_to(&mut self, piece: usize, (x, y): (f32, f32)) {
        let page = self.page();
        if let Some(piece) = self.pieces.get_mut(piece) {
            piece.x = x.clamp(0.0, page);
            piece.y = y.clamp(0.0, 1.0);
        }
    }

    /// Turns and sizes a piece of the pile so that its handle is at
    /// `point`. `shape` is the photo's width over its height.
    pub fn pull_handle(&mut self, piece: usize, shape: f32, (x, y): (f32, f32)) {
        let Some(piece) = self.pieces.get_mut(piece) else {
            return;
        };
        let (dx, dy) = (x - piece.x, y - piece.y);
        let width = 2.0 * (dx.hypot(dy) - HANDLE_REACH);
        let longer = if shape >= 1.0 { width } else { width / shape };
        piece.scale = longer.clamp(0.05, 3.0);
        piece.angle = dy.atan2(dx);
    }

    /// Where every piece is, in the order they are drawn. `shapes` has
    /// the width over the height of each photo.
    #[must_use]
    pub fn placed(&self, shapes: &[f32]) -> Vec<Placed> {
        let shape = |photo: usize| {
            let shape = shapes.get(photo).copied().unwrap_or(USUAL_SHAPE);
            if shape.is_finite() && shape > 0.0 {
                shape
            } else {
                USUAL_SHAPE
            }
        };
        let page = self.page();
        let gap = if self.settings.style.has_spacing() {
            self.settings.spacing.clamp(0.0, 1.0) * WIDEST_GAP
        } else {
            0.0
        };
        let photos: Vec<f32> = self.pieces.iter().map(|piece| shape(piece.photo)).collect();
        let cells: Vec<Cell> = match self.settings.style {
            Style::PicturePile => {
                return self
                    .pieces
                    .iter()
                    .enumerate()
                    .map(|(index, piece)| {
                        let shape = shape(piece.photo);
                        let (width, height) = if shape >= 1.0 {
                            (piece.scale, piece.scale / shape)
                        } else {
                            (piece.scale * shape, piece.scale)
                        };
                        Placed {
                            piece: index,
                            photo: piece.photo,
                            x: piece.x,
                            y: piece.y,
                            width,
                            height,
                            angle: piece.angle,
                        }
                    })
                    .collect();
            }
            Style::Mosaic => mosaic(&photos, page),
            Style::FrameMosaic => frame_mosaic(photos.len(), page),
            Style::Grid => grid(photos.len(), page, 0.0),
            Style::ContactSheet => grid(photos.len(), page, 0.04)
                .into_iter()
                .zip(&photos)
                .map(|(cell, &shape)| cell.inset(0.012).holding(shape))
                .collect(),
            Style::MultipleExposure => vec![(0.0, 0.0, page, 1.0).into(); photos.len()],
        };
        let outer = Cell::from((0.0, 0.0, page, 1.0));
        cells
            .into_iter()
            .zip(&self.pieces)
            .enumerate()
            .map(|(index, (cell, piece))| {
                // Half the gap on every side of a cell is a whole gap
                // between two cells; the page's edge gets the other half.
                let cell = cell.inset(gap / 2.0).within(outer.inset(gap));
                Placed {
                    piece: index,
                    photo: piece.photo,
                    x: cell.x + cell.width / 2.0,
                    y: cell.y + cell.height / 2.0,
                    width: cell.width,
                    height: cell.height,
                    angle: 0.0,
                }
            })
            .collect()
    }

    /// The topmost piece at a point of the page.
    #[must_use]
    pub fn piece_at(&self, shapes: &[f32], point: (f32, f32)) -> Option<usize> {
        let placed = self.placed(shapes);
        let over = placed.iter().rev().find(|placed| placed.contains(point));
        over.map(|placed| placed.piece)
    }
}

/// A part of the page: left, top, width, height.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl From<(f32, f32, f32, f32)> for Cell {
    fn from((x, y, width, height): (f32, f32, f32, f32)) -> Self {
        Cell {
            x,
            y,
            width,
            height,
        }
    }
}

impl Cell {
    fn inset(self, by: f32) -> Cell {
        let by = by
            .min(self.width / 2.0 - 0.001)
            .min(self.height / 2.0 - 0.001);
        let by = by.max(0.0);
        Cell {
            x: self.x + by,
            y: self.y + by,
            width: self.width - 2.0 * by,
            height: self.height - 2.0 * by,
        }
    }

    /// The part of the cell that is inside `other`.
    fn within(self, other: Cell) -> Cell {
        let (left, top) = (self.x.max(other.x), self.y.max(other.y));
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        Cell {
            x: left,
            y: top,
            width: (right - left).max(0.001),
            height: (bottom - top).max(0.001),
        }
    }

    /// The largest rectangle of a shape that fits, in the middle.
    fn holding(self, shape: f32) -> Cell {
        let (width, height) = if shape > self.width / self.height {
            (self.width, self.width / shape)
        } else {
            (self.height * shape, self.height)
        };
        Cell {
            x: self.x + (self.width - width) / 2.0,
            y: self.y + (self.height - height) / 2.0,
            width,
            height,
        }
    }
}

/// Rows that fill the page, each as tall as lets its photos keep their
/// shapes, or nearly: what the rows lack to fill the page is shared out
/// among them all.
fn mosaic(shapes: &[f32], page: f32) -> Vec<Cell> {
    let count = shapes.len();
    if count == 0 {
        return Vec::new();
    }
    let total: f32 = shapes.iter().sum();
    let mean = total / count as f32;
    let rows = ((count as f32 * mean / page).sqrt().round() as usize).clamp(1, count);
    // Each row gets its share of the photos' widths, and at least one.
    let mut ends = Vec::with_capacity(rows);
    let (mut taken, mut sum) = (0, 0.0);
    for row in 0..rows {
        let wanted = total * (row + 1) as f32 / rows as f32;
        let must_leave = rows - row - 1;
        let mut end = taken + 1;
        sum += shapes[taken];
        while end < count - must_leave && sum + shapes[end] / 2.0 <= wanted {
            sum += shapes[end];
            end += 1;
        }
        if row + 1 == rows {
            end = count;
        }
        ends.push(end);
        taken = end;
    }
    let widths: Vec<f32> = ends
        .iter()
        .scan(0, |start, &end| {
            let sum: f32 = shapes[*start..end].iter().sum();
            *start = end;
            Some(sum)
        })
        .collect();
    let natural: f32 = widths.iter().map(|sum| page / sum).sum();
    let mut cells = Vec::with_capacity(count);
    let (mut start, mut top) = (0, 0.0);
    for (&end, sum) in ends.iter().zip(&widths) {
        let height = page / sum / natural;
        let mut left = 0.0;
        for shape in &shapes[start..end] {
            let width = page * shape / sum;
            cells.push(Cell::from((left, top, width, height)));
            left += width;
        }
        start = end;
        top += height;
    }
    cells
}

/// The first photo in the middle, the others in a ring around it: as
/// many along each side as its length calls for.
fn frame_mosaic(count: usize, page: f32) -> Vec<Cell> {
    if count == 0 {
        return Vec::new();
    }
    let around = count - 1;
    // Top, bottom, left, right.
    let lengths = [page, page, 1.0 - 2.0 * FRAME, 1.0 - 2.0 * FRAME];
    let whole: f32 = lengths.iter().sum();
    let mut sides = [0usize; 4];
    let mut owed: Vec<(usize, f32)> = Vec::new();
    for (side, length) in lengths.iter().enumerate() {
        let share = around as f32 * length / whole;
        sides[side] = share.floor() as usize;
        owed.push((side, share - share.floor()));
    }
    owed.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut left_over = around - sides.iter().sum::<usize>();
    for (side, _) in owed {
        if left_over == 0 {
            break;
        }
        sides[side] += 1;
        left_over -= 1;
    }
    let [top, bottom, left, right] = sides;
    let edge = |cells: usize| if cells > 0 { FRAME } else { 0.0 };
    let middle = Cell::from((
        edge(left),
        edge(top),
        page - edge(left) - edge(right),
        1.0 - edge(top) - edge(bottom),
    ));
    let mut cells = vec![middle];
    let across = |cells: &mut Vec<Cell>, count: usize, y: f32| {
        for index in 0..count {
            let width = page / count as f32;
            cells.push(Cell::from((index as f32 * width, y, width, FRAME)));
        }
    };
    let down = |cells: &mut Vec<Cell>, count: usize, x: f32| {
        for index in 0..count {
            let height = middle.height / count as f32;
            let y = middle.y + index as f32 * height;
            cells.push(Cell::from((x, y, FRAME, height)));
        }
    };
    across(&mut cells, top, 0.0);
    down(&mut cells, right, page - FRAME);
    across(&mut cells, bottom, 1.0 - FRAME);
    down(&mut cells, left, 0.0);
    cells
}

/// Rows and columns of equal cells, as near the shape of a photo as the
/// count allows, inside a margin.
fn grid(count: usize, page: f32, margin: f32) -> Vec<Cell> {
    if count == 0 {
        return Vec::new();
    }
    let (width, height) = (page - 2.0 * margin, 1.0 - 2.0 * margin);
    let score = |columns: usize| {
        let rows = count.div_ceil(columns);
        let shape = (width / columns as f32) / (height / rows as f32);
        let empty = (columns * rows - count) as f32;
        (shape / 1.4).ln().abs() + empty * 0.35
    };
    let columns = (1..=count)
        .min_by(|a, b| score(*a).total_cmp(&score(*b)))
        .unwrap_or(1);
    let rows = count.div_ceil(columns);
    let (cell_width, cell_height) = (width / columns as f32, height / rows as f32);
    (0..count)
        .map(|index| {
            let (column, row) = (index % columns, index / columns);
            Cell::from((
                margin + column as f32 * cell_width,
                margin + row as f32 * cell_height,
                cell_width,
                cell_height,
            ))
        })
        .collect()
}

fn to_pixmap(picture: &RgbImage) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(picture.width(), picture.height())?;
    let pixels = pixmap.data_mut().as_chunks_mut::<4>().0.iter_mut();
    for (to, from) in pixels.zip(picture.pixels()) {
        *to = [from[0], from[1], from[2], 255];
    }
    Some(pixmap)
}

fn solid([red, green, blue]: [u8; 3], alpha: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(red, green, blue, alpha);
    paint.anti_alias = true;
    paint
}

/// Draws a picture over a rectangle, covering it: what the rectangle's
/// shape has no room for is left out, evenly from both sides.
fn draw_picture(
    canvas: &mut Pixmap,
    picture: &RgbImage,
    (x, y, width, height): (f32, f32, f32, f32),
    placed: Transform,
    opacity: f32,
) {
    let cover =
        |picture: &RgbImage| (width / picture.width() as f32).max(height / picture.height() as f32);
    // Far fewer pixels are wanted than there are: averaged first, or
    // most of them would simply be skipped.
    let smaller;
    let picture = if cover(picture) < 0.5 {
        let scale = cover(picture);
        smaller = imageops::thumbnail(
            picture,
            ((picture.width() as f32 * scale).ceil() as u32).max(1),
            ((picture.height() as f32 * scale).ceil() as u32).max(1),
        );
        &smaller
    } else {
        picture
    };
    let (Some(pixmap), Some(rect)) = (to_pixmap(picture), Rect::from_xywh(x, y, width, height))
    else {
        return;
    };
    let scale = cover(picture);
    let within = Transform::from_scale(scale, scale).post_translate(
        x + (width - picture.width() as f32 * scale) / 2.0,
        y + (height - picture.height() as f32 * scale) / 2.0,
    );
    let paint = Paint {
        shader: Pattern::new(
            pixmap.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            opacity,
            within,
        ),
        anti_alias: true,
        ..Paint::default()
    };
    canvas.fill_rect(rect, &paint, placed, None);
}

fn fill(
    canvas: &mut Pixmap,
    (x, y, width, height): (f32, f32, f32, f32),
    paint: &Paint,
    placed: Transform,
) {
    if let Some(rect) = Rect::from_xywh(x, y, width, height) {
        canvas.fill_rect(rect, paint, placed, None);
    }
}

/// Draws the collage `height` pixels tall. `pictures` and `captions` go
/// by the photos' numbers; a photo without a picture leaves its place
/// empty. `selected` frames a piece and shows its handle, for the screen.
#[must_use]
pub fn render(
    collage: &Collage,
    pictures: &[Option<Arc<RgbImage>>],
    captions: &[Option<String>],
    height: u32,
    selected: Option<usize>,
) -> RgbImage {
    let settings = &collage.settings;
    let unit = height.max(1) as f32;
    let width = ((collage.page() * unit).round() as u32).max(1);
    let Some(mut canvas) = Pixmap::new(width, height.max(1)) else {
        return RgbImage::new(width, height.max(1));
    };
    let picture = |photo: usize| pictures.get(photo).and_then(Option::as_deref);
    let whole = (0.0, 0.0, width as f32, unit);
    match settings.background {
        Background::Colour([red, green, blue]) => {
            canvas.fill(Color::from_rgba8(red, green, blue, 255));
        }
        Background::Picture(photo) => {
            canvas.fill(Color::WHITE);
            if let Some(picture) = picture(photo) {
                draw_picture(&mut canvas, picture, whole, Transform::identity(), 1.0);
            }
        }
    }
    let shapes: Vec<f32> = (0..pictures.len())
        .map(|photo| {
            picture(photo).map_or(USUAL_SHAPE, |p| p.width() as f32 / p.height().max(1) as f32)
        })
        .collect();
    let border = if settings.style.has_borders() {
        settings.border
    } else {
        Border::None
    };
    let exposure = settings.style == Style::MultipleExposure;
    let shadows = settings.shadows && !exposure;
    let placed = collage.placed(&shapes);
    for (drawn, place) in placed.iter().enumerate() {
        let Some(picture) = picture(place.photo) else {
            continue;
        };
        let turned = Transform::from_rotate(place.angle.to_degrees())
            .post_translate(place.x * unit, place.y * unit);
        let (picture_width, picture_height) = (place.width * unit, place.height * unit);
        let (left, top) = (-picture_width / 2.0, -picture_height / 2.0);
        let (side, bottom) = border.widths();
        let shorter = picture_width.min(picture_height);
        let (side, bottom) = (side * shorter, bottom * shorter);
        let framed = (
            left - side,
            top - side,
            picture_width + 2.0 * side,
            picture_height + side + bottom,
        );
        if shadows {
            // A few dark sheets, each a little larger and fainter: a
            // soft edge without a blur.
            let offset = 0.008 * unit;
            for step in 0..4u8 {
                let spread = f32::from(step) * 0.003 * unit;
                let sheet = (
                    framed.0 + offset - spread,
                    framed.1 + offset - spread,
                    framed.2 + 2.0 * spread,
                    framed.3 + 2.0 * spread,
                );
                fill(&mut canvas, sheet, &solid([0; 3], 26), turned);
            }
        }
        if border != Border::None {
            fill(&mut canvas, framed, &solid([255; 3], 255), turned);
        }
        // Each picture as much as all before it together.
        let opacity = if exposure {
            1.0 / (drawn as f32 + 1.0)
        } else {
            1.0
        };
        let inside = (left, top, picture_width, picture_height);
        draw_picture(&mut canvas, picture, inside, turned, opacity);
        let caption = captions.get(place.photo).and_then(Option::as_deref);
        if settings.captions && settings.style == Style::PicturePile {
            let foot = (top + picture_height, picture_width, shorter);
            let edge = (border == Border::Polaroid).then_some(bottom);
            draw_caption(&mut canvas, caption, foot, edge, turned);
        }
    }
    if let Some(place) = selected.and_then(|piece| placed.iter().find(|p| p.piece == piece)) {
        draw_selection(&mut canvas, place, unit, settings.style.is_free());
    }
    let mut out = RgbImage::new(width, height.max(1));
    for (to, from) in out.pixels_mut().zip(canvas.data().as_chunks::<4>().0) {
        to.0 = [from[0], from[1], from[2]];
    }
    out
}

/// Writes a photo's caption under it: `foot` is the picture's lower
/// edge, its width and its shorter side. With `edge`, the height of a
/// polaroid's wide edge, the caption goes in it; else over the foot of
/// the picture.
fn draw_caption(
    canvas: &mut Pixmap,
    caption: Option<&str>,
    (foot, width, shorter): (f32, f32, f32),
    edge: Option<f32>,
    turned: Transform,
) {
    let Some(caption) = caption.map(str::trim).filter(|text| !text.is_empty()) else {
        return;
    };
    let height = (0.09 * shorter).max(8.0);
    let Some((path, text_width)) = fitted(caption, height, width * 0.94) else {
        return;
    };
    let (top, ink) = match edge {
        Some(edge) => (foot + (edge - height) / 2.0, [40; 3]),
        None => (foot - height * 1.4, [255; 3]),
    };
    let at = Transform::from_translate(-text_width / 2.0, top).post_concat(turned);
    if edge.is_none() {
        let stroke = Stroke {
            width: height * 0.12,
            ..Stroke::default()
        };
        canvas.stroke_path(&path, &solid([0; 3], 200), &stroke, at, None);
    }
    canvas.fill_path(&path, &solid(ink, 255), FillRule::Winding, at, None);
}

fn draw_selection(canvas: &mut Pixmap, place: &Placed, unit: f32, handle: bool) {
    let turned = Transform::from_rotate(place.angle.to_degrees())
        .post_translate(place.x * unit, place.y * unit);
    let (width, height) = (place.width * unit, place.height * unit);
    let stroke = Stroke {
        width: (0.005 * unit).max(2.0),
        ..Stroke::default()
    };
    let paint = solid(SELECTION, 255);
    if let Some(rect) = Rect::from_xywh(-width / 2.0, -height / 2.0, width, height) {
        let outline = PathBuilder::from_rect(rect);
        canvas.stroke_path(&outline, &paint, &stroke, turned, None);
    }
    if !handle {
        return;
    }
    let reach = width / 2.0 + HANDLE_REACH * unit;
    let mut arm = PathBuilder::new();
    arm.move_to(0.0, 0.0);
    arm.line_to(reach, 0.0);
    if let Some(arm) = arm.finish() {
        canvas.stroke_path(&arm, &paint, &stroke, turned, None);
    }
    let radius = HANDLE_SIZE * unit;
    if let Some(knob) = PathBuilder::from_circle(reach, 0.0, radius) {
        canvas.fill_path(&knob, &paint, FillRule::Winding, turned, None);
        canvas.stroke_path(&knob, &solid([255; 3], 255), &stroke, turned, None);
    }
}

/// The file a collage is written as: Picasa's name for it.
const FILE_NAME: &str = "collage.jpg";

/// Draws the collage with the photos read for it, as they look with
/// their edits, and writes it into `dir`, which is made if it is not
/// there: `collage.jpg`, or with a number if that is taken. `longest` is
/// the longer side of the picture in pixels, unless the page is the
/// screen's. A photo that cannot be read leaves its place empty.
pub fn create(
    collage: &Collage,
    photos: &[Photo],
    shapes: &[f32],
    dir: &Path,
    longest: u32,
) -> io::Result<PathBuf> {
    let (width, height) = collage.pixels(longest);
    let placed = collage.placed(shapes);
    // No more of a photo is read than its place can show.
    let mut wanted = vec![0u32; photos.len()];
    for place in &placed {
        let pixels = place.width.max(place.height) * height as f32 * 1.5;
        if let Some(most) = wanted.get_mut(place.photo) {
            *most = (*most).max(pixels.ceil() as u32).clamp(64, 4096);
        }
    }
    if let Background::Picture(photo) = collage.settings.background
        && let Some(most) = wanted.get_mut(photo)
    {
        *most = width.max(height);
    }
    let pictures: Vec<Option<Arc<RgbImage>>> = photos
        .iter()
        .zip(&wanted)
        .map(|(photo, &pixels)| {
            (pixels > 0)
                .then(|| proof(photo, pixels).ok().map(Arc::new))
                .flatten()
        })
        .collect();
    let captions: Vec<Option<String>> = photos.iter().map(|photo| photo.caption.clone()).collect();
    let drawn = render(collage, &pictures, &captions, height, None);
    drop(pictures);
    let mut encoded = Vec::new();
    JpegEncoder::new_with_quality(&mut encoded, JPEG_QUALITY)
        .encode_image(&drawn)
        .map_err(io::Error::other)?;
    std::fs::create_dir_all(dir)?;
    write_new(dir, FILE_NAME, &encoded)
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;
    use crate::render::Edits;

    fn settings(style: Style) -> Settings {
        Settings {
            style,
            ..Settings::default()
        }
    }

    fn inside(place: &Placed, page: f32) -> bool {
        let (left, top) = (place.x - place.width / 2.0, place.y - place.height / 2.0);
        left >= -0.001
            && top >= -0.001
            && left + place.width <= page + 0.001
            && top + place.height <= 1.001
    }

    fn apart(a: &Placed, b: &Placed) -> bool {
        (a.x - b.x).abs() >= f32::midpoint(a.width, b.width) - 0.001
            || (a.y - b.y).abs() >= f32::midpoint(a.height, b.height) - 0.001
    }

    fn area(placed: &[Placed]) -> f32 {
        placed.iter().map(|p| p.width * p.height).sum()
    }

    #[test]
    fn the_cell_styles_fill_the_page_without_overlapping() {
        let shapes = [1.5, 0.75, 1.33, 1.5, 1.0, 1.78, 0.66, 1.5, 1.5, 1.25, 1.5];
        for style in [
            Style::Mosaic,
            Style::FrameMosaic,
            Style::Grid,
            Style::ContactSheet,
        ] {
            for count in 1..=shapes.len() {
                let mut collage = Collage::new(count, settings(style), 7);
                collage.settings.spacing = 0.0;
                let page = collage.page();
                let placed = collage.placed(&shapes);
                assert_eq!(placed.len(), count, "{style:?} of {count}");
                for (index, place) in placed.iter().enumerate() {
                    assert!(inside(place, page), "{style:?} of {count}: {place:?}");
                    assert!(place.width > 0.01 && place.height > 0.01, "{place:?}");
                    for other in &placed[..index] {
                        assert!(
                            apart(place, other),
                            "{style:?} of {count}: {place:?} {other:?}"
                        );
                    }
                }
                // Without a gap, a mosaic leaves none of the page out.
                if matches!(style, Style::Mosaic | Style::FrameMosaic) {
                    assert!((area(&placed) - page).abs() < 0.01, "{style:?} of {count}");
                }
            }
        }
    }

    #[test]
    fn a_mosaic_keeps_the_shapes_of_its_photos() {
        let shapes = [1.5, 0.67, 1.5, 1.5, 0.67, 1.5, 1.33];
        let collage = Collage::new(shapes.len(), settings(Style::Mosaic), 1);
        let mut collage = collage;
        collage.settings.spacing = 0.0;
        for place in collage.placed(&shapes) {
            let shape = place.width / place.height;
            let wanted = shapes[place.photo];
            assert!((shape / wanted).ln().abs() < 0.4, "{shape} for {wanted}");
        }
        // The gap is between the pictures and around them all.
        collage.settings.spacing = 1.0;
        let placed = collage.placed(&shapes);
        let left = placed
            .iter()
            .map(|p| p.x - p.width / 2.0)
            .fold(1.0, f32::min);
        assert!((left - WIDEST_GAP).abs() < 0.001, "{left}");
        assert!(area(&placed) < collage.page() - 0.1);
    }

    #[test]
    fn a_frame_mosaic_has_its_first_photo_in_the_middle() {
        let shapes = [1.5; 9];
        let mut collage = Collage::new(9, settings(Style::FrameMosaic), 3);
        let placed = collage.placed(&shapes);
        let page = collage.page();
        assert_eq!(placed[0].photo, 0);
        assert!((placed[0].x - page / 2.0).abs() < 0.01 && (placed[0].y - 0.5).abs() < 0.01);
        assert!(
            placed[1..]
                .iter()
                .all(|p| p.width * p.height < placed[0].width * placed[0].height / 3.0)
        );
        // Set as Frame Center trades places with what was there.
        let chosen = placed[5].piece;
        collage.set_centre(chosen);
        let placed = collage.placed(&shapes);
        assert_eq!(placed[0].photo, 5);
        assert_eq!(placed[5].photo, 0);
        // With one photo it is the whole page.
        let alone = Collage::new(1, settings(Style::FrameMosaic), 3).placed(&shapes);
        assert!((alone[0].width - page).abs() < 0.2 && alone[0].height > 0.8);
    }

    #[test]
    fn a_contact_sheet_shows_whole_pictures() {
        let shapes = [1.5, 0.5, 1.0, 2.0, 1.5];
        let collage = Collage::new(5, settings(Style::ContactSheet), 3);
        for place in collage.placed(&shapes) {
            let shape = place.width / place.height;
            assert!((shape - shapes[place.photo]).abs() < 0.01, "{place:?}");
        }
    }

    #[test]
    fn a_pile_is_scattered_the_same_way_from_the_same_seed() {
        let shapes = [1.5, 0.75, 1.5, 1.5, 1.0, 1.5];
        let mut pile = Collage::new(6, Settings::default(), 42);
        assert_eq!(pile, Collage::new(6, Settings::default(), 42));
        assert_ne!(pile, Collage::new(6, Settings::default(), 43));
        let page = pile.page();
        for place in pile.placed(&shapes) {
            assert!((0.0..=page).contains(&place.x) && (0.0..=1.0).contains(&place.y));
            assert!(place.angle.abs() <= 0.3 && place.width.max(place.height) > 0.1);
            let shape = place.width / place.height;
            assert!((shape - shapes[place.photo]).abs() < 0.01);
        }
        // Scrambling moves the pictures; shuffling only trades them.
        let before = pile.clone();
        pile.shuffle();
        let places = |pile: &Collage| -> Vec<(f32, f32)> {
            pile.pieces.iter().map(|piece| (piece.x, piece.y)).collect()
        };
        assert_eq!(places(&pile), places(&before));
        let mut photos: Vec<usize> = pile.pieces.iter().map(|piece| piece.photo).collect();
        assert_ne!(photos, [0, 1, 2, 3, 4, 5]);
        photos.sort_unstable();
        assert_eq!(photos, [0, 1, 2, 3, 4, 5]);
        pile.scramble();
        assert_ne!(places(&pile), places(&before));
    }

    /// How far outside the page the corner of a picture that is
    /// furthest out is; nothing, for a picture that is all on it.
    fn outside(place: &Placed, page: f32) -> f32 {
        let (sin, cos) = place.angle.sin_cos();
        let (across, down) = (place.width / 2.0, place.height / 2.0);
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        let out = corners.map(|(right, below): (f32, f32)| {
            let (dx, dy) = (right * across, below * down);
            let (x, y) = (place.x + dx * cos - dy * sin, place.y + dx * sin + dy * cos);
            (-x).max(x - page).max(-y).max(y - 1.0)
        });
        out.into_iter().fold(0.0, f32::max)
    }

    const FORMATS: [Format; 10] = [
        Format::Display(1920, 1080),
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

    #[test]
    fn a_pile_starts_with_its_pictures_whole_on_the_page() {
        // Lying, standing, square and very long photos, in turn.
        let shapes: Vec<f32> = (0..40).map(|n| [1.5, 0.67, 1.0, 3.0][n % 4]).collect();
        for format in FORMATS {
            for orientation in [Orientation::Landscape, Orientation::Portrait] {
                let settings = Settings {
                    format,
                    orientation,
                    ..Settings::default()
                };
                let mut before = f32::MAX;
                for count in [1, 2, 4, 10, 40] {
                    let what = format!("{count} on {format:?} {orientation:?}");
                    let mut pile = Collage::new(count, settings, 11);
                    let page = pile.page();
                    let shorter = page.min(1.0);
                    for scrambled in 0..4 {
                        let placed = pile.placed(&shapes);
                        assert_eq!(placed.len(), count, "{what}");
                        for place in &placed {
                            assert!(outside(place, page) <= 0.001, "{what}: {place:?}");
                        }
                        // Their sizes go by how many there are: one
                        // takes most of the page, forty are small, and
                        // together they neither leave the page bare nor
                        // bury it.
                        let sizes = pile.pieces.iter().map(|piece| piece.scale);
                        let (smallest, largest) = sizes
                            .fold((f32::MAX, 0.0f32), |(low, high), s| {
                                (low.min(s), high.max(s))
                            });
                        assert!(largest <= 0.8 * shorter, "{what}: {largest}");
                        assert!(largest <= smallest * 1.25, "{what}: {smallest} {largest}");
                        let least = if count == 1 {
                            0.6
                        } else {
                            0.5 / (count as f32).sqrt()
                        };
                        assert!(smallest >= least * shorter, "{what}: {smallest}");
                        let covered = area(&pile.placed(&vec![USUAL_SHAPE; count])) / page;
                        assert!((0.15..=0.9).contains(&covered), "{what}: {covered}");
                        if scrambled == 0 {
                            assert!(largest <= before * 1.25, "{what}: {largest} after {before}");
                            before = largest;
                        }
                        // The pictures are spread over the page, not
                        // heaped in a part of it.
                        if count >= 4 {
                            let middles = pile.pieces.iter();
                            let (left, right, top, bottom) = middles.fold(
                                (f32::MAX, 0.0f32, f32::MAX, 0.0f32),
                                |(left, right, top, bottom), piece| {
                                    (
                                        left.min(piece.x),
                                        right.max(piece.x),
                                        top.min(piece.y),
                                        bottom.max(piece.y),
                                    )
                                },
                            );
                            assert!(right - left >= 0.3 * page, "{what}: {left} {right}");
                            assert!(bottom - top >= 0.3, "{what}: {top} {bottom}");
                        }
                        pile.scramble();
                    }
                    // One more put on the pile is on the page too, and
                    // no larger than those that are there.
                    let largest = pile.pieces.iter().map(|p| p.scale).fold(0.0, f32::max);
                    pile.add(count);
                    let added = pile.placed(&shapes)[count];
                    assert!(outside(&added, page) <= 0.001, "{what}: {added:?}");
                    assert!(pile.pieces[count].scale <= largest, "{what}");
                }
                // The first on an empty page, as when all were removed.
                let mut empty = Collage::new(0, settings, 11);
                empty.add(0);
                let page = empty.page();
                assert!(outside(&empty.placed(&shapes)[0], page) <= 0.001);
                assert!(empty.pieces[0].scale >= 0.5 * page.min(1.0));
            }
        }
    }

    #[test]
    fn a_picture_of_the_pile_is_found_moved_turned_and_sized() {
        let shapes = [2.0, 2.0];
        let mut pile = Collage::new(2, Settings::default(), 5);
        pile.pieces[0] = Piece {
            photo: 0,
            x: 0.5,
            y: 0.5,
            scale: 0.4,
            angle: 0.0,
        };
        pile.pieces[1] = Piece {
            photo: 1,
            x: 0.6,
            y: 0.5,
            scale: 0.4,
            angle: 0.0,
        };
        // Where both are, the one on top; beside it, the other.
        assert_eq!(pile.piece_at(&shapes, (0.55, 0.5)), Some(1));
        assert_eq!(pile.piece_at(&shapes, (0.32, 0.5)), Some(0));
        assert_eq!(pile.piece_at(&shapes, (0.55, 0.9)), None);
        assert_eq!(pile.bring_to_top(0), 1);
        assert_eq!(pile.piece_at(&shapes, (0.55, 0.5)), Some(1));
        assert_eq!(pile.pieces[1].photo, 0);
        pile.send_to_bottom(1);
        assert_eq!(pile.pieces[0].photo, 0);

        pile.move_to(0, (0.2, 5.0));
        assert_eq!((pile.pieces[0].x, pile.pieces[0].y), (0.2, 1.0));
        pile.move_to(0, (0.5, 0.5));
        let handle = pile.placed(&shapes)[0].handle();
        assert!((handle.0 - (0.7 + HANDLE_REACH)).abs() < 0.001 && (handle.1 - 0.5).abs() < 0.001);
        // Pulled straight down and further out: a quarter turn, larger.
        pile.pull_handle(0, 2.0, (0.5, 0.5 + 0.3 + HANDLE_REACH));
        let piece = pile.pieces[0];
        assert!(
            (piece.angle - std::f32::consts::FRAC_PI_2).abs() < 0.001,
            "{piece:?}"
        );
        assert!((piece.scale - 0.6).abs() < 0.001, "{piece:?}");
        // A point that was beside the picture is on it now it stands.
        assert_eq!(pile.piece_at(&shapes, (0.5, 0.75)), Some(0));
        assert_eq!(pile.remove(0), Some(0));
        assert_eq!(pile.pieces.len(), 1);
    }

    fn plain(colour: [u8; 3], width: u32, height: u32) -> Arc<RgbImage> {
        Arc::new(RgbImage::from_pixel(width, height, Rgb(colour)))
    }

    fn near(pixel: Rgb<u8>, colour: [u8; 3]) -> bool {
        pixel.0.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 12)
    }

    #[test]
    fn the_collage_is_drawn_as_it_is_laid_out() {
        let pictures = [
            Some(plain([200, 30, 30], 300, 200)),
            Some(plain([30, 30, 200], 300, 200)),
            None,
        ];
        let mut collage = Collage::new(3, settings(Style::Grid), 1);
        collage.settings.background = Background::Colour([10, 120, 10]);
        collage.settings.spacing = 1.0;
        collage.settings.shadows = false;
        let drawn = render(&collage, &pictures, &[], 400, None);
        assert_eq!(drawn.dimensions(), (600, 400));
        let shapes = [1.5; 3];
        let placed = collage.placed(&shapes);
        let at = |x: f32, y: f32| *drawn.get_pixel((x * 400.0) as u32, (y * 400.0) as u32);
        assert!(near(at(placed[0].x, placed[0].y), [200, 30, 30]));
        assert!(near(at(placed[1].x, placed[1].y), [30, 30, 200]));
        // The photo that could not be read leaves the background, which
        // also shows in the gap at the page's edge.
        assert!(near(at(placed[2].x, placed[2].y), [10, 120, 10]));
        assert!(near(*drawn.get_pixel(3, 3), [10, 120, 10]));

        // One over the other, each counts the same.
        collage.settings.style = Style::MultipleExposure;
        let drawn = render(&collage, &pictures[..2], &[], 100, None);
        assert!(
            near(*drawn.get_pixel(75, 50), [115, 30, 115]),
            "{:?}",
            drawn.get_pixel(75, 50)
        );

        // A pile: a white border around the picture, turned with it, and
        // a photo as the background.
        let mut pile = Collage::new(1, Settings::default(), 1);
        pile.settings.background = Background::Picture(1);
        pile.settings.shadows = false;
        pile.pieces[0] = Piece {
            photo: 0,
            x: 0.75,
            y: 0.5,
            scale: 0.6,
            angle: std::f32::consts::FRAC_PI_2,
        };
        let drawn = render(&pile, &pictures, &[], 400, Some(0));
        assert!(near(*drawn.get_pixel(300, 150), [200, 30, 30]));
        assert!(near(*drawn.get_pixel(20, 20), [30, 30, 200]));
        // Standing up it is 0.4 wide and 0.6 tall: white just past its
        // long side, and the selection's colour on the edge itself.
        assert!(
            near(*drawn.get_pixel(300 - 80 - 4, 200), [255; 3]),
            "{:?}",
            drawn.get_pixel(216, 200)
        );
        let handle = pile.placed(&[1.5])[0].handle();
        assert!((handle.0 - 0.75).abs() < 0.001 && handle.1 > 0.8);
        let knob = drawn.get_pixel(300, (handle.1 * 400.0) as u32);
        assert!(near(*knob, SELECTION), "{knob:?}");
        let plain_drawing = render(&pile, &pictures, &[], 400, None);
        assert!(near(
            *plain_drawing.get_pixel(300, (handle.1 * 400.0) as u32),
            [30, 30, 200]
        ));
    }

    #[test]
    fn the_collage_is_written_with_the_photos_as_edited() {
        let dir = std::env::temp_dir().join(format!("mosaic-collage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("photos")).unwrap();
        let photo = |name: &str, colour: [u8; 3]| {
            let path = dir.join("photos").join(name);
            RgbImage::from_pixel(120, 80, Rgb(colour))
                .save(&path)
                .unwrap();
            Photo {
                path,
                edits: Edits::default(),
                caption: None,
            }
        };
        let mut photos = vec![photo("a.png", [200, 30, 30]), photo("b.png", [30, 30, 200])];
        photos[1].edits.filters = picasa_format::filters::parse("bw=1;");
        photos.push(Photo {
            path: dir.join("photos/missing.jpg"),
            edits: Edits::default(),
            caption: None,
        });
        let collage = Collage::new(3, settings(Style::Grid), 9);
        let to = dir.join("Collages");
        let written = create(&collage, &photos, &[1.5; 3], &to, 600).unwrap();
        assert_eq!(written, to.join("collage.jpg"));
        let drawn = image::open(&written).unwrap().to_rgb8();
        assert_eq!(drawn.dimensions(), (600, 400));
        let placed = collage.placed(&[1.5; 3]);
        let at =
            |place: &Placed| *drawn.get_pixel((place.x * 400.0) as u32, (place.y * 400.0) as u32);
        assert!(near(at(&placed[0]), [200, 30, 30]));
        let grey = at(&placed[1]);
        assert!(grey[0].abs_diff(grey[2]) < 10 && grey[0] < 120, "{grey:?}");
        assert!(near(at(&placed[2]), [255; 3]));
        // A second collage does not replace the first.
        let again = create(&collage, &photos, &[1.5; 3], &to, 600).unwrap();
        assert_eq!(again, to.join("collage-1.jpg"));

        // The screen's own size, standing up.
        let mut screen = collage.clone();
        screen.settings.format = Format::Display(320, 200);
        screen.settings.orientation = Orientation::Portrait;
        assert_eq!(screen.pixels(3000), (200, 320));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
