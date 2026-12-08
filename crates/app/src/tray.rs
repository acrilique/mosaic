//! Picasa's Photo Tray: the photos held in it, whatever is selected next.

use std::collections::HashSet;

use crate::model::PhotoId;

/// The smallest a thumbnail of the tray gets before the rest are counted
/// instead of shown.
const SMALLEST_CELL: f32 = 12.;

#[derive(Debug, Default)]
pub struct Tray {
    /// In the order they were held, which is the order they are shown in.
    held: Vec<PhotoId>,
    /// The thumbnails clicked in the tray, for Clear to take out alone.
    picked: Vec<PhotoId>,
}

impl Tray {
    pub fn held(&self) -> &[PhotoId] {
        &self.held
    }

    pub fn is_held(&self, id: PhotoId) -> bool {
        self.held.contains(&id)
    }

    /// What the tray shows: the held photos, then those of the selection
    /// that are not held.
    pub fn contents(&self, selection: &[PhotoId]) -> Vec<PhotoId> {
        // By hash: a whole library can be held and a whole folder
        // selected, and this is asked for every time the window is drawn.
        let mut seen: HashSet<PhotoId> = self.held.iter().copied().collect();
        let mut contents = self.held.clone();
        contents.extend(selection.iter().copied().filter(|&id| seen.insert(id)));
        contents
    }

    /// Whether Hold would keep anything that is not kept already.
    pub fn can_hold(&self, selection: &[PhotoId]) -> bool {
        selection.iter().any(|&id| !self.is_held(id))
    }

    pub fn hold(&mut self, selection: &[PhotoId]) {
        self.held = self.contents(selection);
    }

    /// A click on a thumbnail of the tray: it alone is picked, or with
    /// `add` it joins or leaves those that are.
    pub fn pick(&mut self, id: PhotoId, add: bool) {
        match self.picked.iter().position(|&picked| picked == id) {
            Some(at) if add => drop(self.picked.remove(at)),
            None if add => self.picked.push(id),
            _ => self.picked = vec![id],
        }
    }

    /// The picked photos that are still in the tray: one that was only
    /// selected leaves it when something else is.
    pub fn picked(&self, selection: &[PhotoId]) -> Vec<PhotoId> {
        let kept = |id: &PhotoId| self.is_held(*id) || selection.contains(id);
        self.picked.iter().copied().filter(kept).collect()
    }

    pub fn release(&mut self, ids: &[PhotoId]) {
        self.held.retain(|id| !ids.contains(id));
        self.picked.retain(|id| !ids.contains(id));
    }

    pub fn clear(&mut self) {
        self.held.clear();
        self.picked.clear();
    }

    /// Keeps the photos `keep` says to.
    pub fn retain(&mut self, keep: impl Fn(PhotoId) -> bool) {
        self.held.retain(|&id| keep(id));
        self.picked.retain(|&id| keep(id));
    }

    /// For when the library's positions shift: each photo becomes what
    /// `now` says it is, or leaves the tray if it is no longer anywhere.
    pub fn remap(&mut self, now: impl Fn(PhotoId) -> Option<PhotoId>) {
        let moved = |ids: &[PhotoId]| {
            // Two photos can become one: a file moved over what was held too.
            let mut seen = HashSet::new();
            let moved = ids.iter().filter_map(|&id| now(id));
            moved.filter(|&id| seen.insert(id)).collect()
        };
        self.held = moved(&self.held);
        self.picked = moved(&self.picked);
    }
}

/// How the thumbnails of the tray are laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// The side of the square each thumbnail fits in.
    pub cell: f32,
    pub columns: usize,
    pub rows: usize,
}

impl Grid {
    pub fn capacity(self) -> usize {
        self.columns * self.rows
    }
}

/// As Picasa did, the more photos the tray has the smaller they are
/// drawn, in more rows, so that all of them are seen: the largest cells
/// with room for `count` in a tray of this size, `gap` apart.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a few rows and columns of a few pixels, never negative"
)]
pub fn grid(count: usize, width: f32, height: f32, gap: f32) -> Grid {
    let fit = |rows: usize| {
        let cell = ((height + gap) / rows as f32 - gap).floor();
        let columns = ((width + gap) / (cell + gap)).floor().max(1.) as usize;
        Grid {
            cell,
            columns,
            rows,
        }
    };
    let mut rows = 1;
    loop {
        let grid = fit(rows);
        if grid.capacity() >= count || fit(rows + 1).cell < SMALLEST_CELL {
            return grid;
        }
        rows += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(photo: usize) -> PhotoId {
        PhotoId { folder: 0, photo }
    }

    fn ids(photos: &[usize]) -> Vec<PhotoId> {
        photos.iter().map(|&photo| id(photo)).collect()
    }

    #[test]
    fn held_photos_stay_while_the_selection_changes() {
        let mut tray = Tray::default();
        assert_eq!(tray.contents(&ids(&[3, 1])), ids(&[3, 1]));
        assert!(tray.can_hold(&ids(&[3, 1])));
        assert!(!tray.can_hold(&[]));
        tray.hold(&ids(&[3, 1]));
        assert_eq!(tray.held(), ids(&[3, 1]));
        assert!(!tray.can_hold(&ids(&[1])));

        // A held photo that is selected again is in the tray once, where
        // it was.
        assert_eq!(tray.contents(&ids(&[5, 1])), ids(&[3, 1, 5]));
        assert!(tray.can_hold(&ids(&[5, 1])));
        tray.hold(&ids(&[5, 1]));
        assert_eq!(tray.held(), ids(&[3, 1, 5]));
        assert_eq!(tray.contents(&[]), ids(&[3, 1, 5]));
    }

    #[test]
    fn picked_photos_are_released_alone() {
        let mut tray = Tray::default();
        tray.hold(&ids(&[1, 2, 3]));
        tray.pick(id(2), false);
        tray.pick(id(3), true);
        assert_eq!(tray.picked(&[]), ids(&[2, 3]));
        tray.pick(id(3), true);
        assert_eq!(tray.picked(&[]), ids(&[2]));
        tray.pick(id(1), false);
        assert_eq!(tray.picked(&[]), ids(&[1]));

        // One that was only selected is picked while it is.
        tray.pick(id(9), true);
        assert_eq!(tray.picked(&ids(&[9])), ids(&[1, 9]));
        assert_eq!(tray.picked(&ids(&[8])), ids(&[1]));

        tray.release(&ids(&[1]));
        assert_eq!(tray.held(), ids(&[2, 3]));
        assert_eq!(tray.picked(&[]), []);
        tray.pick(id(2), false);
        tray.clear();
        assert_eq!(tray.held(), []);
        assert_eq!(tray.picked(&ids(&[2])), []);
    }

    #[test]
    fn the_tray_follows_photos_that_move_and_drops_those_that_go() {
        let mut tray = Tray::default();
        tray.hold(&ids(&[1, 2, 3, 4]));
        tray.pick(id(2), false);
        tray.pick(id(4), true);
        // 1 is gone, 2 is now 7, and 3 and 4 are one file now.
        tray.remap(|old| match old.photo {
            1 => None,
            2 => Some(id(7)),
            _ => Some(id(0)),
        });
        assert_eq!(tray.held(), ids(&[7, 0]));
        assert_eq!(tray.picked(&[]), ids(&[7, 0]));

        tray.retain(|id| id.photo != 7);
        assert_eq!(tray.held(), ids(&[0]));
        assert_eq!(tray.picked(&[]), ids(&[0]));
    }

    #[test]
    fn thumbnails_shrink_until_all_fit() {
        let grid = |count| grid(count, 174., 52., 2.);
        let one = grid(1);
        assert_eq!((one.cell, one.columns, one.rows), (52., 3, 1));
        assert_eq!(grid(3), one);
        let two = grid(4);
        assert_eq!((two.cell, two.columns, two.rows), (25., 6, 2));
        assert_eq!(grid(12), two);
        let three = grid(13);
        assert_eq!((three.cell, three.columns, three.rows), (16., 9, 3));
        assert_eq!(grid(27), three);
        // Smaller than this nothing would be made out: the rest are counted.
        assert_eq!(grid(28), three);
        assert_eq!(grid(5000), three);
        assert_eq!(three.capacity(), 27);
    }
}
