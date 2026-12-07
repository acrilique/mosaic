//! Finds the network that tells faces apart, which is built into the
//! program but too large (39 MB) to keep in the repository: see
//! `models/SOURCE.txt`.
//!
//! It is taken from `MOSAIC_SFACE_MODEL` if that names a file, else from
//! `models/` if it is there already, and else fetched into `models/`, once
//! for every kind of build. Whatever the way, only the file with the
//! published checksum is taken.
//!
//! The fetching is left to the system's `curl`, which Linux, macOS and
//! Windows (since 2018) all come with, rather than to a crate: one that
//! speaks HTTPS brings some forty others to build, for a file fetched once.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest as _, Sha256};

const NAME: &str = "face_recognition_sface_2021dec.onnx";
const URL: &str = "https://github.com/opencv/opencv_zoo/raw/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx";
const SIZE: u64 = 38_696_353;
const SHA256: &str = "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79";
const VARIABLE: &str = "MOSAIC_SFACE_MODEL";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed={VARIABLE}");
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let in_tree = manifest.join("models").join(NAME);
    println!("cargo:rerun-if-changed={}", in_tree.display());

    let model = match env::var_os(VARIABLE).filter(|given| !given.is_empty()) {
        Some(given) => {
            let given = PathBuf::from(given);
            println!("cargo:rerun-if-changed={}", given.display());
            if let Err(wrong) = check(&given) {
                fail(&format!("{VARIABLE} is {}, but {wrong}.", given.display()));
            }
            // Relative to where cargo was started, not to this crate.
            fs::canonicalize(&given).unwrap_or(given)
        }
        None if check(&in_tree).is_ok() => in_tree,
        None => fetch(&in_tree),
    };
    println!("cargo:rustc-env=MOSAIC_SFACE_FILE={}", model.display());
}

/// Whether the file is the published one.
fn check(file: &Path) -> Result<(), String> {
    let bytes = fs::read(file).map_err(|e| format!("it cannot be read ({e})"))?;
    if bytes.len() as u64 != SIZE {
        return Err(format!("it has {} bytes and not {SIZE}", bytes.len()));
    }
    let digest = Sha256::digest(&bytes);
    let hex = digest.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    if hex == SHA256 {
        Ok(())
    } else {
        Err(format!("its SHA-256 is {hex} and not {SHA256}"))
    }
}

/// Fetches the file to where the next build will find it, or beside the
/// build's own files if the source tree cannot be written to.
fn fetch(in_tree: &Path) -> PathBuf {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by cargo")).join(NAME);
    if check(&out).is_ok() {
        return out;
    }
    // Under a name of its own, so that two builds fetching at once (a
    // debug and a release one, an editor's) do not write into each other.
    let partial = out.with_extension(format!("{}.part", std::process::id()));
    let fetched = Command::new("curl")
        .args(["--fail", "--location", "--silent", "--show-error"])
        .args(["--retry", "3", "--output"])
        .arg(&partial)
        .arg(URL)
        .output();
    let problem = match fetched {
        Ok(output) if output.status.success() => check(&partial).err(),
        Ok(output) => Some(format!(
            "curl said: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(e) => Some(format!("curl could not be run ({e})")),
    };
    if let Some(problem) = problem {
        let _ = fs::remove_file(&partial);
        fail(&format!("It could not be fetched from {URL}: {problem}."));
    }
    if fs::rename(&partial, in_tree).is_ok() || fs::copy(&partial, in_tree).is_ok() {
        let _ = fs::remove_file(&partial);
        return in_tree.to_owned();
    }
    let _ = fs::rename(&partial, &out);
    out
}

fn fail(why: &str) -> ! {
    let manifest = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let place = Path::new(&manifest).join("models").join(NAME);
    eprintln!(
        "\nMosaic needs the face recognition network ({NAME}), which is\n\
         not kept in the repository. {why}\n\n\
         To build without a network connection, get the file by any means from\n  \
         {URL}\n\
         ({SIZE} bytes, SHA-256 {SHA256})\n\
         and either put it at\n  {}\n\
         or give its path in the environment variable {VARIABLE}.\n",
        place.display()
    );
    std::process::exit(1);
}
