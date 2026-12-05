//! Decoded pictures held for drawing: the thumbnails currently in use and
//! the loader for the full-size view.
//!
//! Thumbnails are decoded off the UI thread, most recently requested first so
//! that what is on screen wins over what scrolled past, and the least recently
//! shown ones are released once too many are in memory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{AppContext as _, Context, RenderImage, Window};
use image::{DynamicImage, Frame, ImageResult};
use mosaic_library::{Edits, Photo, ThumbCache, render};

use crate::ui::MosaicApp;

/// Longest edge of a stored thumbnail, in pixels.
pub const THUMB_PIXELS: u32 = 256;
/// Decoded thumbnails kept in memory (each is up to ~250 KB).
const MAX_READY: usize = 600;
/// Requests waiting for a worker; older ones are forgotten and asked again
/// if they scroll back into view.
const MAX_QUEUED: usize = 300;
/// Longest edge of the full-size view's picture.
const FULL_PIXELS: u32 = 2560;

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
    edits: Edits,
}

pub struct ThumbStore {
    cache: ThumbCache,
    /// Keyed by the thumbnail's cache path, unique per photo version and edits.
    slots: HashMap<PathBuf, Slot>,
    queue: Vec<Request>,
    running: usize,
    workers: usize,
    frame: u64,
}

impl ThumbStore {
    pub fn new(cache_dir: PathBuf) -> Self {
        ThumbStore {
            cache: ThumbCache::new(cache_dir, THUMB_PIXELS),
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

    /// The thumbnail as far as it is loaded; starts loading it if needed.
    pub fn get(
        &mut self,
        photo: &Photo,
        edits: &Edits,
        window: &mut Window,
        cx: &mut Context<MosaicApp>,
    ) -> Thumb {
        let key = self.cache.path_for(photo, edits);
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
            edits: edits.clone(),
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
            cx.spawn_in(window, async move |view, cx| {
                let key = request.key;
                let loaded = cx
                    .background_spawn(async move {
                        let path = cache.get(&request.photo, &request.edits)?;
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

    /// Frees the thumbnails that have gone longest without being drawn.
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

/// Decodes a photo for the full-size view. Returns the picture, scaled down
/// if it is very large, and the photo's real size in pixels after edits.
pub fn load_full(path: &Path, edits: &Edits) -> ImageResult<(Arc<RenderImage>, (u32, u32))> {
    let img = render::render(path, edits)?;
    let pixels = (img.width(), img.height());
    let img = if img.width().max(img.height()) > FULL_PIXELS {
        img.thumbnail(FULL_PIXELS, FULL_PIXELS)
    } else {
        img
    };
    Ok((to_render_image(img), pixels))
}

fn to_render_image(img: DynamicImage) -> Arc<RenderImage> {
    let mut buffer = img.into_rgba8();
    // The renderer wants blue first.
    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(buffer)]))
}
