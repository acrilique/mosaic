//! Looks through the library for faces, and at what each looks like,
//! behind everything else.
//!
//! This is not work the app is `busy` with: nothing it does touches a
//! photo or an ini, so starring, editing, saving and moving go on beside
//! it. What it finds is only kept in the cache, and joins the faces of the
//! ini in what [`model::PhotoInfo`] says of a photo. Which of the faces
//! look alike is worked out from there by [`super::alike`].

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::{
    ClickEvent, Context, InteractiveElement as _, IntoElement, ParentElement as _, Priority,
    SharedString, Styled as _, Task, TestSupportExt as _, Window, div,
};
use mosaic_library::detect::{ScanError, Scanned};
use mosaic_library::recognise::{self, Looked};
use mosaic_library::scan::Stamp;

use super::*;

/// Photos each worker looks at between two visits to the window: few
/// enough that a pause is obeyed at once, and that a photo just opened
/// has its turn in a fraction of a second.
const ROUND: usize = 4;

/// A photo to look at: with the faces found in it before, if only what
/// they look like is still to be worked out.
type Waiting = (PathBuf, Stamp, Option<Scanned>);
type Seen = (PathBuf, Stamp, Result<Looked, ScanError>);

pub(super) struct FaceScan {
    /// The photos still to look at, the next one first.
    queue: VecDeque<Waiting>,
    /// How many photos have been looked at since there last were none to.
    pub done: usize,
    /// Until the app is closed; unlike the setting it is not remembered.
    pub paused: bool,
    /// The photos being looked at now.
    in_hand: HashSet<PathBuf>,
    workers: usize,
    task: Option<Task<()>>,
}

impl FaceScan {
    pub fn new() -> Self {
        // A quarter of the processors, and never more than four: what is
        // left draws the window, decodes thumbnails and runs the edits.
        let cores = std::thread::available_parallelism().map_or(2, std::num::NonZero::get);
        FaceScan {
            queue: VecDeque::new(),
            done: 0,
            paused: false,
            in_hand: HashSet::new(),
            workers: (cores / 4).clamp(1, 4),
            task: None,
        }
    }

    /// How many photos are still to be looked at.
    pub fn left(&self) -> usize {
        self.queue.len() + self.in_hand.len()
    }

    fn set_queue(&mut self, photos: Vec<Waiting>) {
        self.queue = photos.into();
        if self.task.is_none() {
            self.done = 0;
        }
    }

    fn take_round(&mut self) -> Vec<Vec<Waiting>> {
        let mut round = Vec::new();
        for _ in 0..self.workers {
            let share = self.queue.len().min(ROUND);
            if share > 0 {
                let photos: Vec<Waiting> = self.queue.drain(..share).collect();
                self.in_hand
                    .extend(photos.iter().map(|(path, ..)| path.clone()));
                round.push(photos);
            }
        }
        round
    }
}

fn look(photos: Vec<Waiting>) -> Vec<Seen> {
    photos
        .into_iter()
        .map(|(path, stamp, known)| {
            let looked = recognise::look(&path, known.as_ref());
            (path, stamp, looked)
        })
        .collect()
}

impl MosaicApp {
    /// Has the photos nobody looked at yet looked at, if faces are to be
    /// looked for at all. Called whenever photos may have come or changed.
    pub(super) fn find_faces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings.face_detection {
            return;
        }
        let mut unscanned = self.library.unscanned();
        // Those being looked at at this moment are not looked at twice.
        let in_hand = &self.face_scan.in_hand;
        unscanned.retain(|(path, ..)| !in_hand.contains(path));
        // The photo being looked at by the user first: its faces are the
        // ones waited for.
        if let Some(viewer) = &self.viewer {
            let open = &self.library.photo(viewer.id).path;
            if let Some(at) = unscanned.iter().position(|(path, ..)| path == open) {
                unscanned.swap(0, at);
            }
        }
        self.face_scan.set_queue(unscanned);
        self.run_face_scan(window, cx);
        cx.notify();
    }

    /// Moves a photo to the front of those waiting to be looked at.
    pub(super) fn find_faces_first(&mut self, path: &Path) {
        let queue = &mut self.face_scan.queue;
        if let Some(at) = queue.iter().position(|(waiting, ..)| waiting == path)
            && let Some(photo) = queue.remove(at)
        {
            queue.push_front(photo);
        }
    }

    fn run_face_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let scan = &self.face_scan;
        if scan.task.is_some() || scan.paused || scan.queue.is_empty() {
            return;
        }
        self.face_scan.task = Some(cx.spawn_in(window, async move |view, cx| {
            loop {
                let Ok(round) = view.update(cx, |view, _| {
                    if view.face_scan.paused || !view.settings.face_detection {
                        Vec::new()
                    } else {
                        view.face_scan.take_round()
                    }
                }) else {
                    return;
                };
                if round.is_empty() {
                    break;
                }
                // After whatever else is waiting for a processor: a
                // thumbnail, an edit, a save.
                let looking: Vec<Task<Vec<Seen>>> = round
                    .into_iter()
                    .map(|photos| {
                        cx.background_executor()
                            .spawn_with_priority(Priority::Low, async move { look(photos) })
                    })
                    .collect();
                let mut looked = Vec::new();
                for task in looking {
                    looked.extend(task.await);
                }
                if view
                    .update(cx, |view, cx| view.faces_looked_for(looked, cx))
                    .is_err()
                {
                    return;
                }
            }
            view.update(cx, |view, cx| {
                view.face_scan.task = None;
                if view.face_scan.queue.is_empty() {
                    view.face_scan.done = 0;
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn faces_looked_for(&mut self, looked: Vec<Seen>, cx: &mut Context<Self>) {
        self.face_scan.done += looked.len();
        for (path, _, _) in &looked {
            self.face_scan.in_hand.remove(path);
        }
        let mut found = Vec::new();
        for (path, stamp, scanned) in looked {
            match scanned {
                Ok(looked) => found.push((path, stamp, looked)),
                // Noted as having no faces, or it would be opened again
                // at every start.
                Err(ScanError::Undecodable(_)) => {
                    let nothing = Looked {
                        scanned: Scanned {
                            orientation: 1,
                            faces: Vec::new(),
                        },
                        embeddings: Vec::new(),
                    };
                    found.push((path, stamp, nothing));
                }
                // It may be readable the next time the folders are read.
                Err(ScanError::Unreadable(_)) => {}
                Err(ScanError::Detector(e)) => {
                    // No photo will fare better: the rest are left alone.
                    self.face_scan.queue.clear();
                    self.error = Some(t!("error.face_detection", error = e).into_owned());
                }
            }
        }
        // Most photos have no face nobody knew of, and then nothing that
        // is drawn moves.
        let anchored = self.anchor.is_some();
        self.library_will_change();
        if self.library.set_found(found) {
            self.library_changed(cx);
        } else if !anchored {
            self.anchor = None;
        }
        // Without it the photos are only looked at again another day.
        let _ = self.library.save_found();
        // Also when nothing that is drawn moved: a face of the ini that
        // was found again can now be compared with the others.
        self.compare_faces(cx);
        cx.notify();
    }

    /// After the folders were all looked through: what the cache keeps
    /// for photos that are no longer there is let go of. What was ignored
    /// in them is not: the cache can be made again, that list cannot.
    pub(super) fn forget_gone_photos(&mut self) {
        // With folders given for this run only, the library is not all
        // there is: the cache also serves the remembered ones.
        if self.roots_file.is_none() {
            return;
        }
        let roots = self.shown_roots();
        // A folder that is not there, or is there with nothing in it, as
        // where a disk goes when it is not plugged in, says nothing of
        // the photos that were in it.
        let holds_something =
            |root: &PathBuf| std::fs::read_dir(root).is_ok_and(|mut dir| dir.next().is_some());
        let reachable: Vec<PathBuf> = roots
            .iter()
            .filter(|r| holds_something(r))
            .cloned()
            .collect();
        if self.library.forget_found(&roots, &reachable) > 0 {
            let _ = self.library.save_found();
        }
    }

    pub(super) fn toggle_face_detection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.face_detection = !self.settings.face_detection;
        self.save_settings();
        if self.settings.face_detection {
            self.find_faces(window, cx);
        } else {
            // What is being looked at is still taken in; no more is begun.
            self.face_scan.set_queue(Vec::new());
        }
        cx.notify();
    }

    pub(super) fn toggle_face_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.face_scan.paused = !self.face_scan.paused;
        self.run_face_scan(window, cx);
        cx.notify();
    }

    /// What the status bar says of the scan; nothing once every photo
    /// has been looked at.
    pub(super) fn face_scan_note(&self) -> Option<String> {
        let scan = &self.face_scan;
        if scan.left() == 0 || !self.settings.face_detection {
            return None;
        }
        Some(if scan.paused {
            i18n::plural("status.faces_paused", scan.left() as u64)
        } else {
            t!(
                "status.faces",
                done = scan.done,
                total = scan.done + scan.left()
            )
            .into_owned()
        })
    }

    /// What the status bar says while the photos are read for their
    /// dates, captions and tags.
    pub(super) fn reading_note(&self) -> Option<String> {
        let (done, total) = self.reading?;
        Some(t!("status.reading", done = done, total = total).into_owned())
    }

    pub(super) fn render_reading(&self) -> Option<impl IntoElement> {
        let text = self.reading_note()?;
        Some(
            div()
                .id("reading")
                .test_support()
                .flex_shrink_0()
                .child(SharedString::from(text)),
        )
    }

    /// The note at the right end of the status bar, with the button that
    /// holds the scan and lets it go on.
    pub(super) fn render_face_scan(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let text = self.face_scan_note()?;
        let scan = &self.face_scan;
        Some(
            h_flex()
                .id("face-scan")
                .test_support()
                .flex_shrink_0()
                .gap_1()
                .child(div().child(SharedString::from(text)))
                .child(
                    Button::new("face-scan-pause")
                        .ghost()
                        .xsmall()
                        .icon(if scan.paused {
                            Glyph::Play
                        } else {
                            Glyph::Pause
                        })
                        .tooltip(if scan.paused {
                            tr!("menu.resume_face_scan")
                        } else {
                            tr!("menu.pause_face_scan")
                        })
                        .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                            view.toggle_face_scan(window, cx);
                        })),
                ),
        )
    }
}
