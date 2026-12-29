//! Videos and camera RAW files among the photos, on a library that has
//! one of each. What reads a video's pictures and what plays it are
//! stood in for, as the printers are: no test needs ffmpeg or a player.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use image::{ImageBuffer, Rgb, RgbImage};
use mosaic_library::fixtures::{self, Raw};

use super::MosaicApp;
use super::tests::{Asked, Fixture, NO_FFMPEG, VIDEO_SECONDS, build_library, show, video_shade};
use crate::model::tests::temp_dir;

const VIDEO: &str = "platja.mp4";
const RAW: &str = "port.dng";
/// Where they are among the photos of their folder, by name.
const VIDEO_AT: usize = 5;
const RAW_AT: usize = 6;
/// The video was made on 3 August 2019, at 15:20:05 universal time.
const MADE: i64 = 1_564_845_605;

/// A RAW file whose camera left a picture as large as its sensor's:
/// orange, where the sensor saw blue.
fn raw_file() -> Vec<u8> {
    let sensor = ImageBuffer::from_pixel(320, 240, Rgb([4000u16, 9000, 30000]));
    let preview = RgbImage::from_pixel(320, 240, Rgb([230, 140, 40]));
    fixtures::dng(&Raw {
        sensor: &sensor,
        preview: Some(&preview),
        orientation: 1,
        taken: "2019:08:03 17:20:05",
    })
}

impl Fixture {
    /// The usual library with a video and a RAW file in "Varis", on a
    /// computer with ffmpeg or without.
    fn with_media(name: &str, ffmpeg: bool) -> Self {
        let dir = temp_dir(name);
        build_library(&dir.join("photos"));
        let varis = dir.join("photos/Varis");
        std::fs::write(varis.join(VIDEO), fixtures::quicktime(MADE, false)).unwrap();
        std::fs::write(varis.join(RAW), raw_file()).unwrap();
        if !ffmpeg {
            std::fs::write(dir.join(NO_FFMPEG), "").unwrap();
        }
        Self::start(dir)
    }

    /// Opens one of "Varis", which has more photos here than a row holds.
    fn open_at(&mut self, photo: usize) {
        let thumb = self.thumb("Varis", photo);
        self.act(|window, cx| window.double_click(thumb, cx));
    }

    fn media(&self, file: &str) -> PathBuf {
        self.dir.join("photos/Varis").join(file)
    }

    fn names(&mut self, title: &str) -> Vec<String> {
        let title = title.to_owned();
        self.read(move |view| {
            let library = &view.library;
            let c = library.collections.iter().find(|c| c.title == title);
            c.map_or_default(|c| {
                let photos = c.photos.iter();
                photos
                    .map(|&id| library.photo(id).file_name.clone())
                    .collect()
            })
        })
    }

    /// Opens the video in the viewer, as View and Edit does: a double
    /// click plays it.
    fn view_video(&mut self) {
        self.select("Varis", &[VIDEO_AT]);
        self.update(MosaicApp::view_selected);
        assert_eq!(self.viewed().as_deref(), Some(VIDEO));
    }

    /// The moment the open video's bar is at, and the grey of the
    /// picture on the screen, which says what moment that one is of.
    fn still(&mut self) -> (f32, u8) {
        self.read(|view| {
            let viewer = view.viewer.as_ref().unwrap();
            let shade = viewer.image.as_ref().and_then(|image| image.as_bytes(0));
            (viewer.video.as_ref().unwrap().position, shade.unwrap()[0])
        })
    }

    /// What was handed to the system since this was last asked.
    fn opened(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.outside.opened.lock().unwrap())
    }

    fn projected(&mut self) -> Vec<Asked> {
        std::mem::take(&mut *self.outside.projected.lock().unwrap())
    }

    fn notice(&mut self) -> Option<String> {
        self.read(|view| view.notice.clone())
    }
}

#[test]
fn videos_are_listed_with_the_photos_marked_and_filtered() {
    let mut fx = Fixture::with_media("ui-video-list", true);
    assert_eq!(
        fx.names("Varis"),
        [
            "foto_01.jpg",
            "foto_02.jpg",
            "foto_03.jpg",
            "foto_04.jpg",
            "foto_05.jpg",
            VIDEO,
            RAW
        ]
    );
    show(&mut fx, "Varis");
    fx.settle();
    // Its thumbnail is a picture from a second in, asked of ffmpeg once.
    let asked = fx.projected();
    assert_eq!(asked, [Asked::Frame(VIDEO.to_owned(), 1., 256)]);
    // It is dated by what its file says, like a photo by its camera.
    let (video, date) = fx.read(|view| {
        let id = view
            .library
            .id_of(&view.library.folders[2].path.join(VIDEO));
        let info = view.library.info(id.unwrap());
        (info.video, info.date.date())
    });
    assert!(video);
    let made = chrono::DateTime::from_timestamp(MADE, 0).unwrap();
    assert_eq!(date, made.with_timezone(&chrono::Local).date_naive());
    // Nothing looks for faces in a video; the RAW file was looked at.
    assert!(fx.read(|view| view.library.unscanned().is_empty()));
    assert_eq!(fx.read(|view| view.error.clone()), None);
    assert_eq!(fx.read(|view| view.report.clone()), None);
    fx.shot("60-video-among-photos");

    fx.act(|window, cx| window.click("filter-movies", cx));
    assert_eq!(fx.names("Varis"), [VIDEO]);
    let titles: Vec<String> = fx.read(|view| {
        view.library
            .collections
            .iter()
            .map(|c| c.title.clone())
            .collect()
    });
    assert_eq!(titles, ["Varis"]);
    fx.shot("61-only-movies");
    fx.act(|window, cx| window.click("filter-movies", cx));
    assert_eq!(fx.names("Varis").len(), 7);

    // A second run reads neither the files nor their pictures again.
    let mut fx = fx.restart();
    show(&mut fx, "Varis");
    fx.settle();
    assert_eq!(fx.projected(), []);
    assert_eq!(fx.names("Varis").len(), 7);
}

#[test]
fn a_video_is_played_by_the_systems_player() {
    let mut fx = Fixture::with_media("ui-video-play", true);
    show(&mut fx, "Varis");
    fx.settle();
    fx.projected();

    // A double click hands it over, and nothing of it is read here.
    fx.open_at(VIDEO_AT);
    assert_eq!(fx.opened(), [fx.media(VIDEO)]);
    assert_eq!(fx.viewed(), None);
    assert_eq!(fx.projected(), []);
    assert!(fx.notice().unwrap().contains(VIDEO));
    assert_eq!(fx.error(), None);
    fx.shot("62-video-handed-to-the-player");
    // So does Enter, as it opens a photo.
    fx.act(|window, cx| window.press("enter", cx));
    assert_eq!(fx.opened(), [fx.media(VIDEO)]);
    assert_eq!(fx.viewed(), None);
    // A photo beside it opens here as before.
    fx.open_at(RAW_AT);
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
    fx.act(|window, cx| window.press("escape", cx));

    // On a computer with nothing to play it with, that is said.
    let relaxed = std::sync::atomic::Ordering::Relaxed;
    fx.outside.nothing_opens.store(true, relaxed);
    fx.open_at(VIDEO_AT);
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
    assert!(fx.error().unwrap().contains(VIDEO));
    assert_eq!(fx.notice(), None);
    assert_eq!(fx.viewed(), None);
    fx.shot("63-video-nothing-plays-it");
}

#[test]
fn the_viewer_shows_the_picture_of_the_moment_chosen() {
    let mut fx = Fixture::with_media("ui-video-still", true);
    show(&mut fx, "Varis");
    fx.settle();
    fx.projected();
    // View and Edit is in the menu of a video as of a photo.
    let thumb = fx.thumb("Varis", VIDEO_AT);
    fx.act(|window, cx| window.right_click(thumb, cx));
    let mut offered = false;
    fx.act(|window, _| offered = window.try_find_by_label("View and Edit").is_some());
    assert!(offered);
    fx.act(|window, cx| window.press("escape", cx));

    fx.view_video();
    let (seconds, pixels) = fx.read(|view| {
        let viewer = view.viewer.as_ref().unwrap();
        (viewer.video.as_ref().unwrap().seconds(), viewer.pixels)
    });
    assert_eq!((seconds, pixels), (VIDEO_SECONDS, Some((320, 240))));
    assert_eq!(fx.still(), (0., video_shade(0.)));
    assert_eq!(fx.projected(), [Asked::Frame(VIDEO.to_owned(), 0., 1920)]);
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
    fx.shot("64-video-open");

    // Play hands it to the system's player, and the picture stays.
    fx.act(|window, cx| window.click("video-play", cx));
    assert_eq!(fx.opened(), [fx.media(VIDEO)]);
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    assert!(fx.notice().unwrap().contains(VIDEO));
    // So does the space bar; typed into the caption it is a space, and
    // nothing else: nothing played, the same video, no dialog.
    fx.act(|window, cx| window.press("space", cx));
    assert_eq!(fx.opened(), [fx.media(VIDEO)]);
    fx.type_in(|view| view.photo_caption.clone(), "a");
    fx.act(|window, cx| window.press("space", cx));
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
    assert_eq!(fx.still(), (0., video_shade(0.)));
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    assert!(!fx.asks());
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    // Likewise in an open menu, where it chooses what is highlighted:
    // nothing as this one opens, so it stays open for Escape to close.
    fx.act(|window, cx| window.click("menu-file", cx));
    fx.act(|window, cx| window.press("space", cx));
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
    assert_eq!(fx.still(), (0., video_shade(0.)));
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    assert!(!fx.asks());
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    // One with something checked opens with that highlighted.
    let faces = fx.read(|view| view.settings.face_boxes);
    assert!(faces);
    fx.act(|window, cx| window.click("menu-view", cx));
    fx.act(|window, cx| window.press("space", cx));
    assert!(!fx.read(|view| view.settings.face_boxes));
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
    assert_eq!(fx.still(), (0., video_shade(0.)));
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    assert!(!fx.asks());
    fx.update(|view, window, cx| view.focus.focus(window, cx));
    fx.projected();

    // The bar moved half way: the picture of that moment, asked for once.
    fx.update(|view, window, cx| view.video_bar_moved(0.5, window, cx));
    assert_eq!(fx.still(), (2., video_shade(2.)));
    assert_eq!(fx.projected(), [Asked::Frame(VIDEO.to_owned(), 2., 1920)]);
    let bar = fx.read(|view| view.video_slider.clone());
    let mut at = 0.;
    fx.act(|_, cx| at = bar.read(cx).value().end());
    assert!((at - 0.5).abs() < 0.001);
    fx.shot("65-video-moved-to");

    // Dragged, it passes many moments faster than a picture is
    // fetched: only where it came to rest is asked for and shown.
    fx.update(|view, window, cx| {
        for part in [0.1, 0.3, 0.2, 0.75] {
            view.video_bar_moved(part, window, cx);
        }
    });
    assert_eq!(fx.projected(), [Asked::Frame(VIDEO.to_owned(), 3., 1920)]);
    assert_eq!(fx.still(), (3., video_shade(3.)));
    // Moved back, the picture follows.
    fx.update(|view, window, cx| view.video_bar_moved(0.25, window, cx));
    fx.update(|view, window, cx| view.video_bar_moved(0.5, window, cx));
    assert_eq!(fx.still(), (2., video_shade(2.)));
    // The very end has no picture: the last one shown stays.
    fx.update(|view, window, cx| view.video_bar_moved(1., window, cx));
    assert_eq!(fx.still(), (VIDEO_SECONDS, video_shade(2.)));
    assert_eq!(fx.error(), None);

    // No edit is offered or taken, and the picture is not turned.
    fx.act(|window, cx| window.press("secondary-right", cx));
    fx.update(|view, window, cx| view.batch_edit("bw", window, cx));
    assert_eq!(fx.section("Varis", VIDEO), "");
    let mut tabs = false;
    fx.act(|window, _| tabs = window.try_find("tab-basic").is_some());
    assert!(!tabs);
    // Nor is it shown alone on the screen, where it would not play.
    fx.act(|window, cx| window.press("f11", cx));
    assert!(fx.read(|view| view.show.is_none()));
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    assert!(fx.error().is_some());
    fx.shot("66-video-no-full-screen");

    // The arrows go on to the photo beside it, and come back to it at
    // its start.
    fx.projected();
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().video.is_none()));
    assert_eq!(fx.projected(), []);
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    assert_eq!(fx.still(), (0., video_shade(0.)));
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
}

#[test]
fn a_snapshot_and_a_clip_are_taken_out_of_a_video() {
    let mut fx = Fixture::with_media("ui-video-clip", true);
    fx.view_video();
    // With no part of it marked, there is no clip to export.
    fx.act(|window, cx| window.click("video-export-clip", cx));
    assert!(!fx.dir.join("projects/Exported Videos").exists());

    // Picasa's Start and End, each at the picture shown.
    fx.update(|view, window, cx| view.seek_video(1., window, cx));
    fx.act(|window, cx| window.click("video-start", cx));
    fx.update(|view, window, cx| view.seek_video(3., window, cx));
    fx.act(|window, cx| window.click("video-end", cx));
    let marks = fx.read(|view| {
        let still = view.viewer.as_ref().unwrap().video.as_ref().unwrap();
        (still.start, still.end)
    });
    assert_eq!(marks, (Some(1.), Some(3.)));
    assert_eq!(fx.still(), (3., video_shade(3.)));
    fx.projected();
    fx.shot("67-video-clip");

    let video = std::fs::read(fx.media(VIDEO)).unwrap();
    fx.act(|window, cx| window.click("video-export-clip", cx));
    let clip = fx.dir.join("projects/Exported Videos").join(VIDEO);
    assert_eq!(
        fx.projected(),
        [Asked::Clip(VIDEO.to_owned(), 1., 3., clip.clone())]
    );
    assert_eq!(std::fs::read(&clip).unwrap(), b"clip");
    assert_eq!(std::fs::read(fx.media(VIDEO)).unwrap(), video);
    assert!(fx.notice().unwrap().contains("Exported Videos"));
    // The folder joins the library, as Picasa's projects were in it.
    assert_eq!(fx.names("Exported Videos"), [VIDEO]);
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    // A second clip does not take the place of the first.
    fx.act(|window, cx| window.click("video-export-clip", cx));
    assert_eq!(fx.names("Exported Videos"), ["platja-1.mp4", VIDEO]);
    fx.projected();

    fx.act(|window, cx| window.click("video-reset-clip", cx));
    let marks = fx.read(|view| {
        let still = view.viewer.as_ref().unwrap().video.as_ref().unwrap();
        (still.start, still.end)
    });
    assert_eq!(marks, (None, None));
    fx.act(|window, cx| window.click("video-export-clip", cx));
    assert_eq!(fx.projected(), []);

    // Take Snapshot: the picture shown, as a photo of its own.
    fx.update(|view, window, cx| view.seek_video(2., window, cx));
    fx.projected();
    fx.act(|window, cx| window.click("video-snapshot", cx));
    assert_eq!(
        fx.projected(),
        [Asked::Frame(VIDEO.to_owned(), 2., u32::MAX)]
    );
    let shot = fx.dir.join("projects/Captured Videos/platja.jpg");
    let picture = image::open(&shot).unwrap().to_rgb8();
    assert_eq!(picture.dimensions(), (320, 240));
    assert!(picture.get_pixel(10, 10).0[0].abs_diff(video_shade(2.)) < 4);
    assert_eq!(fx.names("Captured Videos"), ["platja.jpg"]);
    assert!(fx.notice().unwrap().contains("platja.jpg"));
    assert_eq!(fx.error(), None);
    assert_eq!(fx.viewed().as_deref(), Some(VIDEO));
    // Nothing of all this played it.
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
}

#[test]
fn without_ffmpeg_a_video_is_still_listed_organised_and_played() {
    let mut fx = Fixture::with_media("ui-video-none", false);
    // Said once, when there first is a video and nothing to read it with.
    let told = fx.read(|view| view.report.clone()).expect("told why");
    assert!(told[0].contains("ffmpeg"), "{told:?}");
    fx.shot("68-no-ffmpeg-told");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.names("Varis").len(), 7);
    show(&mut fx, "Varis");
    fx.shot("69-no-ffmpeg-library");

    // Playing it needs none.
    fx.open_at(VIDEO_AT);
    assert_eq!(fx.opened(), [fx.media(VIDEO)]);
    assert_eq!(fx.viewed(), None);
    assert_eq!(fx.error(), None);

    fx.view_video();
    let (unavailable, seconds) = fx.read(|view| {
        let still = view.viewer.as_ref().unwrap().video.as_ref().unwrap();
        (still.unavailable, still.seconds())
    });
    // What the file says of itself is known all the same.
    assert_eq!((unavailable, seconds), (true, 12.5));
    let mut explained = false;
    fx.act(|window, _| explained = window.try_find("video-unavailable").is_some());
    assert!(explained);
    fx.shot("70-no-ffmpeg-viewer");
    // There is no picture to take out of it, or to go to.
    fx.act(|window, cx| window.click("video-snapshot", cx));
    fx.act(|window, cx| window.click("video-start", cx));
    fx.update(|view, window, cx| view.video_bar_moved(0.5, window, cx));
    assert!(!fx.dir.join("projects/Captured Videos").exists());
    let marked = fx.read(|view| {
        let still = view.viewer.as_ref().unwrap().video.as_ref().unwrap();
        (still.start, still.position)
    });
    assert_eq!(marked, (None, 0.));
    assert_eq!(fx.error(), None);

    for play in ["video-play", "video-play-instead"] {
        fx.act(|window, cx| window.click(play, cx));
        assert_eq!(fx.opened(), [fx.media(VIDEO)], "{play}");
    }
    fx.act(|window, cx| window.press("space", cx));
    assert_eq!(fx.opened(), [fx.media(VIDEO)]);

    // Starred and captioned in the ini, as Picasa did for what it could
    // not write into; renamed and moved like a photo.
    fx.act(|window, cx| window.click("star", cx));
    fx.update(|view, window, cx| {
        view.photo_caption.update(cx, |input, cx| {
            input.set_value("A la platja", window, cx);
        });
        view.commit_caption(window, cx);
    });
    assert_eq!(
        fx.section("Varis", VIDEO),
        "star=yes\r\ncaption=A la platja\r\n"
    );
    assert_eq!(fx.error(), None);
    let video = fixtures::quicktime(MADE, false);
    assert_eq!(std::fs::read(fx.media(VIDEO)).unwrap(), video);

    // Not said a second time.
    let mut fx = fx.restart();
    assert_eq!(fx.read(|view| view.report.clone()), None);
    assert!(fx.read(|view| view.settings.told_of_ffmpeg));
    assert_eq!(fx.names("Varis").len(), 7);
}

#[test]
fn a_video_is_left_out_of_what_draws_pictures_and_exported_as_it_is() {
    let mut fx = Fixture::with_media("ui-video-others", true);
    fx.select("Varis", &[0, VIDEO_AT]);
    assert_eq!(fx.read(|view| view.selected.len()), 2);

    // Turned and edited together with a photo, only the photo is.
    fx.act(|window, cx| window.click("rotate-cw", cx));
    fx.update(|view, window, cx| view.batch_edit("bw", window, cx));
    assert_eq!(
        fx.section("Varis", "foto_01.jpg"),
        "rotate=rotate(1)\r\nfilters=bw=1;\r\n"
    );
    assert_eq!(fx.section("Varis", VIDEO), "");
    fx.update(MosaicApp::save_targets);
    let video = fixtures::quicktime(MADE, false);
    assert_eq!(std::fs::read(fx.media(VIDEO)).unwrap(), video);
    assert_eq!(fx.read(|view| view.error.clone()), None);

    // Printing lays out the photo, and says the video was left out.
    let (photos, held_back) = fx.read(|view| view.drawable(&view.targets()));
    assert_eq!(photos.len(), 1);
    assert_eq!(held_back.len(), 1);
    assert!(held_back[0].contains(VIDEO), "{held_back:?}");
    fx.update(MosaicApp::print_dialog);
    fx.shot("71-print-without-the-video");
    fx.act(|window, cx| window.click("dialog-cancel", cx));

    // A video alone cannot be the desktop's background, and says so.
    fx.select("Varis", &[VIDEO_AT]);
    fx.update(MosaicApp::desktop_dialog);
    assert!(!fx.asks());
    assert!(fx.read(|view| view.error.clone()).unwrap().contains(VIDEO));
    // Nor tagged: nothing can be written into it.
    fx.update(|view, window, cx| {
        view.new_tag
            .update(cx, |input, cx| input.set_value("mar", window, cx));
        view.add_typed_tag(window, cx);
    });
    assert_eq!(std::fs::read(fx.media(VIDEO)).unwrap(), video);
    assert!(fx.read(|view| view.error.is_some()));

    // Exported, it is copied byte for byte beside the photo's JPEG.
    fx.select("Varis", &[1, VIDEO_AT]);
    let to = fx.dir.join("elsewhere");
    let paths = vec![fx.media("foto_02.jpg"), fx.media(VIDEO)];
    fx.update(move |view, window, cx| {
        let options = mosaic_library::export::Options::default();
        view.export(&paths, &to, options, window, cx);
    });
    assert_eq!(
        std::fs::read(fx.dir.join("elsewhere").join(VIDEO)).unwrap(),
        video
    );
    assert!(fx.dir.join("elsewhere/foto_02.jpg").exists());
}

#[test]
fn a_slideshow_leaves_videos_out() {
    let mut fx = Fixture::with_media("ui-video-show", true);
    fx.select("Varis", &[4]);
    fx.act(|window, cx| window.press("secondary-4", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_05.jpg"));
    // After the photo before the video comes the one after it.
    fx.wait(Duration::from_millis(3100));
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    fx.shot("72-slideshow-past-the-video");
    // By hand too, in either direction.
    fx.act(|window, cx| window.press("left", cx));
    assert_eq!(fx.viewed().as_deref(), Some("foto_05.jpg"));
    fx.act(|window, cx| window.press("right", cx));
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    fx.act(|window, cx| window.press("escape", cx));
    assert!(fx.read(|view| view.show.is_none()));
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
    assert_eq!(fx.error(), None);

    // Begun at a video, it begins with the photo after it; from the
    // video open in the viewer likewise, and that photo is left open.
    fx.select("Varis", &[VIDEO_AT]);
    fx.act(|window, cx| window.press("secondary-4", cx));
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    assert!(fx.read(|view| view.show.is_some()));
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.viewed(), None);
    fx.view_video();
    fx.act(|window, cx| window.press("secondary-4", cx));
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    assert!(fx.read(|view| view.show.is_some()));
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    fx.act(|window, cx| window.press("escape", cx));
    assert_eq!(fx.error(), None);

    // A video has no full screen, and videos alone make no slideshow:
    // both say so, and nothing else happens.
    fx.select("Varis", &[VIDEO_AT]);
    fx.act(|window, cx| window.press("f11", cx));
    assert_eq!(fx.viewed(), None);
    assert!(fx.read(|view| view.show.is_none()));
    assert!(fx.error().is_some());
    fx.act(|window, cx| window.click("filter-movies", cx));
    fx.select("Varis", &[0]);
    fx.update(|view, _, _| view.error = None);
    fx.act(|window, cx| window.press("secondary-4", cx));
    assert_eq!(fx.viewed(), None);
    assert!(fx.read(|view| view.show.is_none()));
    assert!(fx.error().is_some());
    assert_eq!(fx.opened(), [] as [PathBuf; 0]);
}

#[test]
fn a_raw_file_is_shown_edited_and_saved_as_a_jpeg_beside_it() {
    let mut fx = Fixture::with_media("ui-raw", true);
    let file = raw_file();
    fx.open_at(RAW_AT);
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    let (pixels, shown) = fx.read(|view| {
        let viewer = view.viewer.as_ref().unwrap();
        (viewer.pixels, viewer.image.is_some())
    });
    assert_eq!((pixels, shown), (Some((320, 240)), true));
    // Its Properties are what its camera recorded, as of any photo.
    fx.act(|window, cx| window.click("properties", cx));
    let (name, rows) = fx.read(MosaicApp::properties_listed);
    assert_eq!(name, RAW);
    let said = |label: &str| {
        rows.iter()
            .find(|(l, _)| l == label)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(said("Camera Date"), Some("2019:08:03 17:20:05"));
    assert_eq!(said("Camera Model"), Some("Test Camera"));
    assert_eq!(said("Dimensions"), Some("320 × 240 pixels"));
    fx.act(|window, cx| window.click("properties-close", cx));
    fx.shot("73-raw-open");

    // Edited like any photo: the edits are in the ini, the caption too,
    // and a tag is refused, since nothing may be written into the file.
    fx.act(|window, cx| window.click("tab-effects", cx));
    fx.act(|window, cx| window.click("effect-sepia", cx));
    fx.act(|window, cx| window.click("star", cx));
    fx.update(|view, window, cx| {
        view.photo_caption.update(cx, |input, cx| {
            input.set_value("Al port", window, cx);
        });
        view.commit_caption(window, cx);
    });
    assert_eq!(
        fx.section("Varis", RAW),
        "filters=sepia=1;\r\nstar=yes\r\ncaption=Al port\r\n"
    );
    fx.update(|view, window, cx| {
        view.new_tag
            .update(cx, |input, cx| input.set_value("mar", window, cx));
        view.add_typed_tag(window, cx);
    });
    assert!(fx.read(|view| view.error.is_some()));
    assert_eq!(std::fs::read(fx.media(RAW)).unwrap(), file);

    // Saved: a JPEG beside it with the edits in it, and the RAW file,
    // its edit list and no folder of originals, as before.
    fx.act(|window, cx| window.press("secondary-s", cx));
    assert_eq!(fx.read(|view| view.error.clone()), None);
    assert!(fx.notice().unwrap().contains("JPEG"));
    assert_eq!(std::fs::read(fx.media(RAW)).unwrap(), file);
    assert!(!fx.dir.join("photos/Varis/.picasaoriginals").exists());
    assert!(fx.section("Varis", RAW).starts_with("filters=sepia=1;\r\n"));
    let saved = image::open(fx.media("port.jpg")).unwrap().to_rgb8();
    assert_eq!(saved.dimensions(), (320, 240));
    let pixel = saved.get_pixel(160, 120).0;
    assert!(
        pixel[0] > pixel[1] && pixel[1] > pixel[2],
        "sepia: {pixel:?}"
    );
    let said = mosaic_library::metadata::read(&fx.media("port.jpg")).unwrap();
    assert_eq!(said.caption.as_deref(), Some("Al port"));
    assert!(fx.names("Varis").contains(&"port.jpg".to_owned()));
    assert_eq!(fx.viewed().as_deref(), Some(RAW));
    fx.shot("74-raw-saved-beside");
}

#[test]
fn the_properties_of_a_video_are_what_its_file_and_ffmpeg_say() {
    let dir = temp_dir("ui-video-properties");
    build_library(&dir.join("photos"));
    let varis = dir.join("photos/Varis");
    std::fs::write(varis.join(VIDEO), fixtures::quicktime(MADE, false)).unwrap();
    // Of a kind whose file is not read here.
    std::fs::write(varis.join("zoo.mkv"), b"matroska").unwrap();
    let mut fx = Fixture::start(dir);
    let said = |fx: &mut Fixture| {
        let (name, rows) = fx.read(MosaicApp::properties_listed);
        let labels: Vec<String> = rows.iter().map(|(label, _)| label.clone()).collect();
        let value = |label: &str| {
            rows.iter()
                .find(|(l, _)| l == label)
                .map(|(_, v)| v.clone())
        };
        (name, labels, value("Dimensions"), value("Duration"))
    };

    // Selected among the photos: what the file says, and no histogram
    // or camera to go with it.
    fx.select("Varis", &[VIDEO_AT]);
    fx.act(|window, cx| window.click("properties", cx));
    let (name, labels, size, length) = said(&mut fx);
    assert_eq!(name, VIDEO);
    assert_eq!(
        labels,
        [
            "Location",
            "File Size",
            "Dimensions",
            "Duration",
            "Camera Date",
            "File Date"
        ]
    );
    assert_eq!(size.as_deref(), Some("1920 × 1080 pixels"));
    assert_eq!(length.as_deref(), Some("0:13"));

    // The other says nothing of itself until it is open, when ffmpeg
    // has looked at it.
    fx.select("Varis", &[VIDEO_AT + 1]);
    let (name, labels, ..) = said(&mut fx);
    assert_eq!(name, "zoo.mkv");
    assert_eq!(labels, ["Location", "File Size", "File Date"]);
    fx.update(MosaicApp::view_selected);
    assert_eq!(fx.viewed().as_deref(), Some("zoo.mkv"));
    let (_, labels, size, length) = said(&mut fx);
    assert_eq!(
        labels,
        [
            "Location",
            "File Size",
            "Dimensions",
            "Duration",
            "File Date"
        ]
    );
    assert_eq!(size.as_deref(), Some("320 × 240 pixels"));
    assert_eq!(length.as_deref(), Some("0:04"));
    // A video has no edits, so none are counted for it.
    fx.update(MosaicApp::toggle_histogram);
    assert!(fx.read(|view| view.viewer.as_ref().unwrap().histogram.is_none()));
    let mut button = true;
    fx.act(|window, _| button = window.try_find("histogram").is_some());
    assert!(!button);
}
