//! Handing a file to the program the system has for its kind: a video
//! to its player, a PDF to its viewer, a folder to the file manager.
//!
//! Each system is asked through what it has for that, and what it
//! answers is listened to: a computer with nothing to play a video with
//! must not leave a double click doing nothing.

use std::io;
use std::path::Path;
#[cfg(not(windows))]
use std::process::{Command, Stdio};
#[cfg(not(windows))]
use std::time::{Duration, Instant};

/// How long what opens the file is waited for to say it could not. On a
/// Linux without a desktop of the known ones `xdg-open` runs the program
/// itself and ends when that does: still running after this long, it
/// found one.
#[cfg(not(windows))]
const PATIENCE: Duration = Duration::from_secs(3);

#[cfg(not(windows))]
fn hand_over(program: &str, before: &[&str], path: &Path, patience: Duration) -> io::Result<()> {
    let mut child = Command::new(program)
        .args(before)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    loop {
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => {
                return Err(io::Error::other(format!(
                    "{program} could not open {} ({status})",
                    path.display()
                )));
            }
            None if started.elapsed() >= patience => {
                // Waited for all the same, or it would stay listed as a
                // program that ended and nobody asked after.
                std::thread::spawn(move || child.wait());
                return Ok(());
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

#[cfg(windows)]
fn open_on_windows(path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt as _;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }
    const SHOW_NORMAL: i32 = 1;

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the
    // call; the other pointers are null, which the call takes to mean
    // no window, the default operation, no parameters and no directory.
    let answer = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SHOW_NORMAL,
        )
    };
    // Anything up to 32 is one of its errors, such as that no program
    // is set for the kind of file.
    if answer > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Windows could not open {} (error {answer})",
            path.display()
        )))
    }
}

/// Opens a file or a folder with what the system uses for it. Takes up
/// to a few seconds, and is called off the window's thread. An error
/// says that nothing was opened: there is no program for it, or the
/// system has nothing to ask.
pub fn open(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return open_on_windows(path);
    #[cfg(target_os = "macos")]
    return hand_over("open", &["--"], path, PATIENCE);
    #[cfg(not(any(windows, target_os = "macos")))]
    hand_over("xdg-open", &[], path, PATIENCE)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn what_opens_a_file_is_listened_to() {
        let file = Path::new("a.mp4");
        let wait = Duration::from_secs(20);
        assert!(hand_over("true", &[], file, wait).is_ok());
        let refused = hand_over("false", &[], file, wait).unwrap_err();
        assert!(refused.to_string().contains("a.mp4"), "{refused}");
        let missing = hand_over("mosaic-no-such-program", &[], file, wait).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        // The player itself, run by what was asked: it is not waited for.
        let started = Instant::now();
        let short = Duration::from_millis(100);
        assert!(hand_over("sleep", &[], Path::new("2"), short).is_ok());
        assert!(started.elapsed() < Duration::from_millis(1500));
    }
}
