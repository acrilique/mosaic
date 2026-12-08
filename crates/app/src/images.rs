//! Thumbnails are decoded off the UI thread, most recently requested first so
//! that what is on screen wins over what scrolled past, and the least recently
//! shown ones are released once too many are in memory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, RenderImage, Window};
use image::{DynamicImage, Frame};
use mosaic_library::{Edits, Photo, ThumbCache, Working};
use picasa_format::Rect64;

use crate::ui::MosaicApp;

/// Longest edge of a stored thumbnail, in pixels.
pub const THUMB_PIXELS: u32 = 256;
/// Decoded thumbnails kept in memory (each is up to ~250 KB).
const MAX_READY: usize = 600;
/// Requests waiting for a worker; older ones are forgotten and asked again
/// if they scroll back into view.
const MAX_QUEUED: usize = 300;
/// Longest edge of the picture the full-size view shows and edits.
pub const WORKING_PIXELS: u32 = 2048;
/// Longest edge of the picture drawn once that one is zoomed into further
/// than it has pixels for. The whole of it is one texture, and a graphics
/// card need not take a larger one.
pub const FULL_PIXELS: u32 = 8192;

#[derive(Clone)]
pub enum Thumb {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

struct Slot {
    thumb: Thumb,
    last_used: u64,
}

struct Request {
    key: PathBuf,
    photo: Photo,
    wanted: Wanted,
}

enum Wanted {
    /// The photo, with its edits.
    Photo(Edits),
    /// A face of it: its rectangle, and the quarter turns of the photo.
    Face(Rect64, u8),
}

pub struct ThumbStore {
    cache: ThumbCache,
    /// What reads a picture out of a video; without it videos have no
    /// thumbnail.
    video: Option<Arc<dyn mosaic_library::video::Tools>>,
    /// Keyed by the thumbnail's cache path, unique per photo version and edits.
    slots: HashMap<PathBuf, Slot>,
    queue: Vec<Request>,
    running: usize,
    workers: usize,
    frame: u64,
}

impl ThumbStore {
    pub fn new(cache_dir: PathBuf, video: Option<Arc<dyn mosaic_library::video::Tools>>) -> Self {
        ThumbStore {
            cache: ThumbCache::new(cache_dir, THUMB_PIXELS),
            video,
            slots: HashMap::new(),
            queue: Vec::new(),
            running: 0,
            workers: std::thread::available_parallelism().map_or(2, |n| n.get().min(8)),
            frame: 0,
        }
    }

    /// Call once per drawn frame, before requesting thumbnails.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    pub fn get(
        &mut self,
        photo: &Photo,
        edits: &Edits,
        window: &mut Window,
        cx: &mut Context<MosaicApp>,
    ) -> Thumb {
        let key = self.cache.path_for(photo, edits);
        self.get_wanted(key, photo, || Wanted::Photo(edits.clone()), window, cx)
    }

    /// The small picture of a face of a photo, made and kept like the
    /// thumbnails are.
    pub fn get_face(
        &mut self,
        photo: &Photo,
        rect: Rect64,
        quarter_turns: u8,
        window: &mut Window,
        cx: &mut Context<MosaicApp>,
    ) -> Thumb {
        let key = self.cache.face_path_for(photo, rect, quarter_turns);
        let wanted = || Wanted::Face(rect, quarter_turns);
        self.get_wanted(key, photo, wanted, window, cx)
    }

    fn get_wanted(
        &mut self,
        key: PathBuf,
        photo: &Photo,
        wanted: impl FnOnce() -> Wanted,
        window: &mut Window,
        cx: &mut Context<MosaicApp>,
    ) -> Thumb {
        if let Some(slot) = self.slots.get_mut(&key) {
            slot.last_used = self.frame;
            return slot.thumb.clone();
        }
        self.slots.insert(
            key.clone(),
            Slot {
                thumb: Thumb::Loading,
                last_used: self.frame,
            },
        );
        self.queue.push(Request {
            key,
            photo: photo.clone(),
            wanted: wanted(),
        });
        if self.queue.len() > MAX_QUEUED {
            let forgotten = self.queue.remove(0);
            self.slots.remove(&forgotten.key);
        }
        self.start_waiting(window, cx);
        Thumb::Loading
    }

    fn start_waiting(&mut self, window: &mut Window, cx: &mut Context<MosaicApp>) {
        while self.running < self.workers {
            let Some(request) = self.queue.pop() else {
                return;
            };
            self.running += 1;
            let cache = self.cache.clone();
            let video = self.video.clone();
            cx.spawn_in(window, async move |view, cx| {
                let key = request.key;
                let loaded = cx
                    .background_spawn(async move {
                        let moving = mosaic_library::video::is_video(&request.photo.path);
                        let path = match (&request.wanted, &video) {
                            (Wanted::Photo(_), Some(video)) if moving => {
                                cache.get_video(&request.photo, &**video)?
                            }
                            (Wanted::Photo(edits), _) => cache.get(&request.photo, edits)?,
                            (Wanted::Face(rect, turns), _) => {
                                cache.face(&request.photo, *rect, *turns)?
                            }
                        };
                        Ok::<_, image::ImageError>(to_render_image(image::open(path)?))
                    })
                    .await;
                view.update_in(cx, |view, window, cx| {
                    view.thumbs.finish(&key, loaded.ok(), window, cx);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    fn finish(
        &mut self,
        key: &Path,
        image: Option<Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<MosaicApp>,
    ) {
        self.running -= 1;
        // The request may have been forgotten while it was being decoded.
        match (self.slots.get_mut(key), image) {
            (Some(slot), Some(image)) => slot.thumb = Thumb::Ready(image),
            (Some(slot), None) => slot.thumb = Thumb::Failed,
            (None, Some(image)) => cx.drop_image(image, Some(window)),
            (None, None) => {}
        }
        self.release_old(window, cx);
        self.start_waiting(window, cx);
    }

    fn release_old(&mut self, window: &mut Window, cx: &mut Context<MosaicApp>) {
        let ready = self
            .slots
            .values()
            .filter(|s| matches!(s.thumb, Thumb::Ready(_)))
            .count();
        if ready <= MAX_READY {
            return;
        }
        let mut idle: Vec<(u64, PathBuf)> = self
            .slots
            .iter()
            // Anything drawn in the last couple of frames is still on screen.
            .filter(|(_, s)| matches!(s.thumb, Thumb::Ready(_)) && s.last_used + 2 < self.frame)
            .map(|(key, s)| (s.last_used, key.clone()))
            .collect();
        idle.sort();
        for (_, key) in idle.into_iter().take(ready - MAX_READY * 4 / 5) {
            if let Some(Slot {
                thumb: Thumb::Ready(image),
                ..
            }) = self.slots.remove(&key)
            {
                cx.drop_image(image, Some(window));
            }
        }
    }
}

/// The picture with its edits, ready to draw.
pub fn render_working(working: &Working, edits: &Edits) -> Arc<RenderImage> {
    to_render_image(working.render(edits))
}

pub fn to_render_image(img: DynamicImage) -> Arc<RenderImage> {
    let mut buffer = img.into_rgba8();
    // The renderer wants blue first.
    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(buffer)]))
}
