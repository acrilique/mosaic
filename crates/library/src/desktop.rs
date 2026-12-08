//! Picasa's Set as Desktop: a photo, as it looks with its edits, made
//! the background of the desktop.
//!
//! No two systems are told in the same way, and on Linux no two
//! desktops. Each is asked through the program it has for that; nothing
//! is linked against but, on Windows, the system itself.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;

use crate::export::{Failure, Size, opaque, shrink};
use crate::print::Photo;
use crate::render::load_oriented;
use crate::save::JPEG_QUALITY;
use crate::thumbs::fnv1a;

/// No screen shows more of a picture than this on its longer side.
const LONGEST: u32 = 3840;
const PREFIX: &str = "desktop-";

/// Draws the photo with its edits into a new file in `dir`, which is
/// made if it is not there. Nothing else in it is touched: the picture
/// that is the desktop's now stays until [`tell`] knows what became of
/// this one. The file has a name of its own every time, or the desktop
/// would not notice the change.
pub fn write_picture(photo: &Photo, dir: &Path) -> Result<PathBuf, Failure> {
    if !photo.edits.unsupported.is_empty() {
        return Err(Failure::Unsupported(photo.edits.unsupported.clone()));
    }
    let picture = photo.edits.apply(load_oriented(&photo.path)?);
    let picture = opaque(shrink(picture, Size::LongestSide(LONGEST)));
    std::fs::create_dir_all(dir)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |since| since.as_nanos());
    let stamp = format!("{}\0{}", photo.path.display(), photo.edits.cache_key());
    // The time first, so that the names sort from the oldest picture to
    // the newest: the files' own times are too coarse to tell two
    // written one after the other apart.
    let name = format!("{PREFIX}{now:024x}-{:08x}.jpg", fnv1a(stamp.as_bytes()));
    let path = dir.join(&name);
    let written = std::fs::File::create(&path)
        .map_err(Failure::from)
        .and_then(|file| {
            let file = io::BufWriter::new(file);
            Ok(JpegEncoder::new_with_quality(file, JPEG_QUALITY).encode_image(&picture)?)
        });
    if let Err(failure) = written {
        let _ = std::fs::remove_file(&path);
        return Err(failure);
    }
    Ok(path)
}

/// The pictures [`write_picture`] left in `dir`, from the oldest to the
/// newest.
fn kept(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let ours = |entry: &std::fs::DirEntry| entry.file_name().to_string_lossy().starts_with(PREFIX);
    let mut kept: Vec<PathBuf> = entries
        .flatten()
        .filter(ours)
        .map(|entry| entry.path())
        .collect();
    kept.sort();
    kept
}

/// Tells the desktop of a picture through `set`, and only then clears
/// away what `dir` keeps for it, by what the desktop answered:
///
/// - It took the picture: every other picture in `dir` goes, being the
///   desktop's no longer. `picture` may be somewhere else, as a collage
///   is; then all of them go.
/// - It is a desktop that cannot be told (an error of the kind
///   `Unsupported`): the picture stays, to be set by hand, and so does
///   the newest of the others, which may be the one set by hand the
///   last time. Older ones go, so that no more than two are ever kept.
/// - It refused: the picture goes, if it is one of `dir`'s, and the
///   others stay as they were. One of them is still the desktop's.
pub fn tell(
    picture: &Path,
    dir: &Path,
    set: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let told = set(picture);
    let others = kept(dir).into_iter().filter(|other| other != picture);
    let others: Vec<PathBuf> = others.collect();
    let gone: &[PathBuf] = match &told {
        Ok(()) => &others,
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
            &others[..others.len().saturating_sub(1)]
        }
        Err(_) => {
            if kept(dir).iter().any(|ours| ours == picture) {
                let _ = std::fs::remove_file(picture);
            }
            &[]
        }
    };
    for other in gone {
        let _ = std::fs::remove_file(other);
    }
    told
}

/// A program to run, with its arguments.
type Call = Vec<OsString>;

fn call(program: &str, arguments: &[&str], picture: Option<&Path>) -> Call {
    let mut call: Call = vec![program.into()];
    call.extend(arguments.iter().map(Into::into));
    call.extend(picture.map(Into::into));
    call
}

/// A path as the address GNOME's settings hold.
fn file_uri(path: &Path) -> String {
    use std::fmt::Write as _;

    let mut uri = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// What sets the background on a Linux desktop: the calls to make, of
/// which the first must work. `desktop` is `XDG_CURRENT_DESKTOP`, and
/// `sway` whether a sway is running. `None` for a desktop not known
/// here.
fn linux_calls(desktop: &str, sway: bool, picture: &Path) -> Option<Vec<Call>> {
    let desktop = desktop.to_ascii_uppercase();
    let is = |name: &str| desktop.split(':').any(|part| part == name);
    let uri = file_uri(picture);
    let gsettings = |schema: &str, key: &str, value: &str| {
        call("gsettings", &["set", schema, key, value], None)
    };
    if is("X-CINNAMON") || is("CINNAMON") {
        let schema = "org.cinnamon.desktop.background";
        return Some(vec![gsettings(schema, "picture-uri", &uri)]);
    }
    if is("MATE") {
        let path = picture.to_string_lossy();
        return Some(vec![gsettings(
            "org.mate.background",
            "picture-filename",
            &path,
        )]);
    }
    if ["GNOME", "UNITY", "BUDGIE", "PANTHEON"].into_iter().any(is) {
        let schema = "org.gnome.desktop.background";
        return Some(vec![
            gsettings(schema, "picture-uri", &uri),
            // What is shown while the dark style is on; older versions
            // do not have it.
            gsettings(schema, "picture-uri-dark", &uri),
        ]);
    }
    if is("KDE") {
        return Some(vec![call(
            "plasma-apply-wallpaperimage",
            &[],
            Some(picture),
        )]);
    }
    if is("LXQT") {
        return Some(vec![call(
            "pcmanfm-qt",
            &["--set-wallpaper"],
            Some(picture),
        )]);
    }
    if is("LXDE") {
        return Some(vec![call("pcmanfm", &["--set-wallpaper"], Some(picture))]);
    }
    if sway {
        let path = picture.to_string_lossy();
        return Some(vec![call(
            "swaymsg",
            &["output", "*", "bg", &path, "fill"],
            None,
        )]);
    }
    None
}

fn run(call: &Call) -> io::Result<String> {
    let (program, arguments) = call.split_first().ok_or(io::ErrorKind::InvalidInput)?;
    let output = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

/// Xfce keeps a background for every screen and workspace, each under a
/// name of its own: all of them are set.
fn set_xfce(picture: &Path) -> io::Result<()> {
    let channel = ["-c", "xfce4-desktop"];
    let listed = run(&call("xfconf-query", &[channel[0], channel[1], "-l"], None))?;
    let mut any = false;
    for property in listed.lines().filter(|line| line.ends_with("/last-image")) {
        let set = [channel[0], channel[1], "-p", property, "-s"];
        run(&call("xfconf-query", &set, Some(picture)))?;
        any = true;
    }
    if any {
        Ok(())
    } else {
        Err(io::Error::other("Xfce has no desktop to set a picture for"))
    }
}

fn unsupported(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, what.to_owned())
}

fn set_on_linux(picture: &Path) -> io::Result<()> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if desktop
        .to_ascii_uppercase()
        .split(':')
        .any(|part| part == "XFCE")
    {
        return set_xfce(picture);
    }
    let sway = std::env::var_os("SWAYSOCK").is_some();
    if let Some(calls) = linux_calls(&desktop, sway, picture) {
        let mut results = calls.iter().map(run);
        let first = results
            .next()
            .unwrap_or(Err(io::ErrorKind::InvalidInput.into()));
        // The others are for versions that have more to set.
        for _ in results {}
        return first.map(|_| ());
    }
    // A window manager without a desktop of its own, under X: the
    // program most of them are set up to draw the background with.
    if std::env::var_os("DISPLAY").is_some()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
        && run(&call("feh", &["--bg-fill"], Some(picture))).is_ok()
    {
        return Ok(());
    }
    Err(unsupported(if desktop.is_empty() {
        "this desktop"
    } else {
        &desktop
    }))
}

/// What tells every desktop of macOS, through System Events.
fn mac_call(picture: &Path) -> Call {
    let path = picture.to_string_lossy();
    let quoted = path.replace('\\', "\\\\").replace('"', "\\\"");
    let script = format!(
        "tell application \"System Events\" to tell every desktop to set picture to \
         POSIX file \"{quoted}\""
    );
    call("osascript", &["-e", &script], None)
}

#[cfg(windows)]
fn set_on_windows(picture: &Path) -> io::Result<()> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            parameter: u32,
            value: *mut std::ffi::c_void,
            flags: u32,
        ) -> i32;
    }
    const SET_DESKTOP_WALLPAPER: u32 = 0x0014;
    // Kept for the next sign-in, and every window told.
    const UPDATE_AND_TELL: u32 = 0x0001 | 0x0002;

    let path = picture
        .to_str()
        .ok_or_else(|| unsupported("a path that is not Unicode"))?;
    let mut wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the
    // call, which is all this action reads through the pointer.
    let done = unsafe {
        SystemParametersInfoW(
            SET_DESKTOP_WALLPAPER,
            0,
            wide.as_mut_ptr().cast(),
            UPDATE_AND_TELL,
        )
    };
    if done == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn set_on_windows(_: &Path) -> io::Result<()> {
    Err(unsupported("Windows"))
}

/// Makes a picture, as [`write_picture`] wrote it, the background of the
/// desktop. An error of the kind `Unsupported` says that this desktop is
/// not one that is known how to tell.
pub fn set(picture: &Path) -> io::Result<()> {
    if cfg!(windows) {
        set_on_windows(picture)
    } else if cfg!(target_os = "macos") {
        run(&mac_call(picture)).map(|_| ())
    } else {
        set_on_linux(picture)
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;
    use crate::render::Edits;

    fn words(calls: &[Call]) -> Vec<String> {
        calls
            .iter()
            .map(|call| {
                let words: Vec<_> = call.iter().map(|word| word.to_string_lossy()).collect();
                words.join(" ")
            })
            .collect()
    }

    #[test]
    fn each_desktop_is_told_in_its_own_way() {
        let picture = Path::new("/home/me/.config/mosaic/desktop/el mar.jpg");
        let uri = "file:///home/me/.config/mosaic/desktop/el%20mar.jpg";
        let told = |desktop: &str| words(&linux_calls(desktop, false, picture).unwrap());
        assert_eq!(
            told("ubuntu:GNOME"),
            [
                format!("gsettings set org.gnome.desktop.background picture-uri {uri}"),
                format!("gsettings set org.gnome.desktop.background picture-uri-dark {uri}"),
            ]
        );
        assert_eq!(
            told("KDE"),
            ["plasma-apply-wallpaperimage /home/me/.config/mosaic/desktop/el mar.jpg"]
        );
        assert_eq!(
            told("X-Cinnamon"),
            [format!(
                "gsettings set org.cinnamon.desktop.background picture-uri {uri}"
            )]
        );
        assert_eq!(
            told("MATE"),
            ["gsettings set org.mate.background picture-filename \
              /home/me/.config/mosaic/desktop/el mar.jpg"]
        );
        // A desktop that is not known is not guessed at.
        assert_eq!(linux_calls("Enlightenment", false, picture), None);
        assert_eq!(linux_calls("", false, picture), None);
        assert_eq!(
            words(&linux_calls("sway", true, picture).unwrap()),
            ["swaymsg output * bg /home/me/.config/mosaic/desktop/el mar.jpg fill"]
        );
        let script = &mac_call(Path::new("/Users/me/a \"b\".jpg"))[2];
        assert_eq!(
            script.to_string_lossy(),
            "tell application \"System Events\" to tell every desktop to set picture to \
             POSIX file \"/Users/me/a \\\"b\\\".jpg\""
        );
    }

    #[test]
    fn the_last_picture_stays_until_the_desktop_has_taken_the_new_one() {
        let dir = std::env::temp_dir().join(format!("mosaic-desktop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mar.png");
        RgbImage::from_pixel(300, 200, Rgb([30, 90, 200]))
            .save(&path)
            .unwrap();
        let mut photo = Photo {
            path,
            edits: Edits::default(),
            caption: None,
        };
        let to = dir.join("desktop");
        let taken = |_: &Path| Ok(());
        let refused = |_: &Path| Err(io::Error::other("no"));
        let unknown = |_: &Path| Err(unsupported("this desktop"));

        let first = write_picture(&photo, &to).unwrap();
        assert_eq!(
            image::open(&first).unwrap().to_rgb8().dimensions(),
            (300, 200)
        );
        tell(&first, &to, taken).unwrap();
        photo.edits.rotation = 1;
        let second = write_picture(&photo, &to).unwrap();
        assert_ne!(first, second);
        assert_eq!(
            image::open(&second).unwrap().to_rgb8().dimensions(),
            (200, 300)
        );
        // Written, not yet told of: the desktop still shows the first.
        assert_eq!(kept(&to), [first.clone(), second.clone()]);
        // The desktop sees the new picture while the old one is there.
        let mut seen = Vec::new();
        tell(&second, &to, |picture| {
            seen = vec![picture.is_file(), first.is_file()];
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, [true, true]);
        assert_eq!(kept(&to), std::slice::from_ref(&second));

        // Refused: the desktop keeps what it had, and so does the
        // folder, however often it is tried.
        for _ in 0..3 {
            let third = write_picture(&photo, &to).unwrap();
            assert!(tell(&third, &to, refused).is_err());
            assert_eq!(kept(&to), std::slice::from_ref(&second));
        }
        // A picture that cannot be drawn leaves everything as it was.
        photo.edits.unsupported = vec!["autolight".to_owned()];
        assert!(matches!(
            write_picture(&photo, &to),
            Err(Failure::Unsupported(_))
        ));
        assert_eq!(kept(&to), std::slice::from_ref(&second));
        photo.edits.unsupported.clear();

        // A desktop that cannot be told: the new picture is kept to be
        // set by hand, with the one before it, and no more than those.
        let by_hand = write_picture(&photo, &to).unwrap();
        let error = tell(&by_hand, &to, unknown).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert_eq!(kept(&to), [second.clone(), by_hand.clone()]);
        let again = write_picture(&photo, &to).unwrap();
        assert!(tell(&again, &to, unknown).is_err());
        assert_eq!(kept(&to), [by_hand.clone(), again.clone()]);

        // A picture from elsewhere, as a collage is: taken, nothing
        // kept here is the desktop's any more; refused, it is not this
        // folder's to take away.
        let collage = dir.join("collage.jpg");
        std::fs::copy(&again, &collage).unwrap();
        assert!(tell(&collage, &to, refused).is_err());
        assert!(collage.is_file());
        assert_eq!(kept(&to), [by_hand, again]);
        tell(&collage, &to, taken).unwrap();
        assert!(collage.is_file());
        assert_eq!(kept(&to), Vec::<PathBuf>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
