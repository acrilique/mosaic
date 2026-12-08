//! What Mosaic can do for a screensaver: keep a folder of copies of the
//! photos of the Screensaver album, as they look with their edits, for
//! the system's own screensaver to be pointed at. Every system has one
//! that shows the pictures of a folder; none can be handed an album.

use std::io;
use std::path::{Path, PathBuf};

use crate::export::{self, Options, Quality, Report, Size};

/// Lists the copies in the folder, one name to a line: what may be
/// cleared away when the album changes. Anything else there is somebody
/// else's, and is left alone.
const MANIFEST: &str = ".mosaic-screensaver";
/// More than a screen shows would only make the folder larger.
const LONGEST: u32 = 2560;

fn listed(dir: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(dir.join(MANIFEST)).unwrap_or_default();
    text.lines()
        // A name and nothing more: never a way out of the folder.
        .filter(|name| !name.is_empty() && !name.contains(['/', '\\']) && *name != "..")
        .map(str::to_owned)
        .collect()
}

/// Makes `dir` hold copies of exactly these photos: the copies of the
/// time before are taken away and new ones written. A photo that cannot
/// be copied is left out and told of.
pub fn sync(photos: &[PathBuf], dir: &Path) -> io::Result<Report> {
    std::fs::create_dir_all(dir)?;
    for name in listed(dir) {
        let _ = std::fs::remove_file(dir.join(name));
    }
    // Before any copy is made: a list that is too short would leave
    // copies behind for good.
    std::fs::write(dir.join(MANIFEST), "")?;
    let options = Options {
        size: Size::LongestSide(LONGEST),
        quality: Quality::Automatic,
        watermark: None,
    };
    let mut report = Report::default();
    let mut names = String::new();
    for path in photos {
        let folder = path.parent().unwrap_or(Path::new(""));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match export::export(folder, &name, dir, &options) {
            Ok(exported) => {
                let copy = exported.path.file_name().unwrap_or_default();
                names.push_str(&copy.to_string_lossy());
                names.push('\n');
                std::fs::write(dir.join(MANIFEST), &names)?;
                report.exported.push(exported);
            }
            Err(failure) => report.skipped.push((path.clone(), failure)),
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    #[test]
    fn the_folder_follows_the_album() {
        let dir = std::env::temp_dir().join(format!("mosaic-screensaver-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let photos = dir.join("photos");
        std::fs::create_dir_all(&photos).unwrap();
        let photo = |name: &str| {
            let path = photos.join(name);
            RgbImage::from_pixel(60, 40, Rgb([200, 90, 30]))
                .save(&path)
                .unwrap();
            path
        };
        let (a, b, c) = (photo("a.jpg"), photo("b.jpg"), photo("c.png"));
        std::fs::write(photos.join(".picasa.ini"), "[c.png]\r\nfilters=bw=1;\r\n").unwrap();
        let to = dir.join("Screensaver");
        let names = |dir: &Path| {
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let report = sync(&[a.clone(), b, c.clone()], &to).unwrap();
        assert_eq!(report.exported.len(), 3);
        assert_eq!(names(&to), [MANIFEST, "a.jpg", "b.jpg", "c.jpg"]);
        let grey = image::open(to.join("c.jpg")).unwrap().to_rgb8();
        assert!(grey.get_pixel(5, 5)[0].abs_diff(grey.get_pixel(5, 5)[2]) < 8);

        // Something of the user's own in the folder stays; a photo that
        // left the album goes, and one that is gone is told of.
        std::fs::write(to.join("meva.jpg"), "mine").unwrap();
        let report = sync(&[a, c, photos.join("gone.jpg")], &to).unwrap();
        assert_eq!(report.exported.len(), 2);
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(names(&to), [MANIFEST, "a.jpg", "c.jpg", "meva.jpg"]);
        assert_eq!(
            std::fs::read_to_string(to.join(MANIFEST)).unwrap(),
            "a.jpg\nc.jpg\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
