//! Newer versions of the app. Only a copy the release workflow packaged
//! can put one in its own place (the `self-update` feature): any other
//! has nothing here, and never asks the network.

use std::io;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A version newer than the one running.
pub struct Release {
    pub version: String,
    /// What its release says is new: nothing, or lines of Markdown.
    pub notes: String,
    /// Fetches it, and checks that it is what the release workflow made.
    pub fetch: Box<dyn FnOnce() -> io::Result<Install> + Send>,
}

/// Puts what was fetched in the place of the app. On Windows the
/// installer ends the app and starts it again, and this never returns.
pub type Install = Box<dyn FnOnce() -> io::Result<()> + Send>;

/// Both go over the network or move the app's files, and are called off
/// the window's thread.
pub trait Updates: Send + Sync {
    fn newer(&self) -> io::Result<Option<Release>>;
    /// Starts the version that was installed; this one is then to end.
    fn restart(&self) -> io::Result<()>;
}

#[cfg(not(feature = "self-update"))]
pub fn system() -> Option<std::sync::Arc<dyn Updates>> {
    None
}

#[cfg(feature = "self-update")]
pub use packaged::system;

#[cfg(feature = "self-update")]
mod packaged {
    use std::io;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Arc;

    use cargo_packager_updater::{Config, UpdaterBuilder};

    use super::{Install, Release, Updates, VERSION};

    /// Written by the release workflow, and found here only once a
    /// release is published: a draft and a pre-release are offered to
    /// nobody.
    const MANIFEST: &str =
        "https://github.com/acrilique/mosaic/releases/latest/download/latest.json";
    /// What the workflow signs with the other half of; an installer
    /// signed with anything else is not run.
    const KEY: &str = include_str!("../update.pub");

    /// What the app was started from and a newer one goes in the place
    /// of, if it is such a thing.
    struct Packaged(PathBuf);

    pub fn system() -> Option<Arc<dyn Updates>> {
        Some(Arc::new(Packaged(installed()?)))
    }

    /// An `AppImage` says where it is; a binary beside it, built by hand
    /// or put there by a package manager, is not to be written over.
    #[cfg(not(any(windows, target_os = "macos")))]
    fn installed() -> Option<PathBuf> {
        std::env::var_os("APPIMAGE").map(PathBuf::from)
    }

    /// The bundle, and not a binary run from where it was built.
    #[cfg(target_os = "macos")]
    fn installed() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let bundle = exe.ancestors().nth(3)?;
        (bundle.extension()? == "app").then(|| bundle.to_owned())
    }

    #[cfg(windows)]
    fn installed() -> Option<PathBuf> {
        std::env::current_exe().ok()
    }

    impl Updates for Packaged {
        fn newer(&self) -> io::Result<Option<Release>> {
            let config = Config {
                endpoints: vec![MANIFEST.parse().map_err(io::Error::other)?],
                pubkey: KEY.trim().to_owned(),
                ..Config::default()
            };
            let version = VERSION.parse().map_err(io::Error::other)?;
            let found = UpdaterBuilder::new(version, config)
                .build()
                .and_then(|updater| updater.check())
                .map_err(io::Error::other)?;
            Ok(found.map(|update| Release {
                version: update.version.clone(),
                notes: update.body.clone().unwrap_or_default(),
                fetch: Box::new(move || {
                    let fetched = update.download().map_err(io::Error::other)?;
                    let install = move || update.install(fetched).map_err(io::Error::other);
                    Ok(Box::new(install) as Install)
                }),
            }))
        }

        fn restart(&self) -> io::Result<()> {
            // A second copy of an app that is still running.
            #[cfg(target_os = "macos")]
            let mut start = {
                let mut open = Command::new("open");
                open.arg("-n").arg(&self.0);
                open
            };
            #[cfg(not(target_os = "macos"))]
            let mut start = Command::new(&self.0);
            start.spawn().map(drop)
        }
    }
}
