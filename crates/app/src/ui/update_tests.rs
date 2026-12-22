use gpui_kit::test::TestWindowExt as _;

use super::MosaicApp;
use super::tests::{Fixture, RELEASES, build_library};
use crate::model::tests::temp_dir;
use crate::update::VERSION;

/// The app as a copy that can be replaced, with the releases saying
/// `releases`.
fn packaged(name: &str, releases: &str) -> Fixture {
    let dir = temp_dir(name);
    build_library(&dir.join("photos"));
    std::fs::write(dir.join(RELEASES), releases).unwrap();
    Fixture::start(dir)
}

impl Fixture {
    fn updated(&self) -> Vec<String> {
        self.outside.updated.lock().unwrap().clone()
    }

    fn offered(&mut self) -> Option<String> {
        self.read(|view| view.update.offered.as_ref().map(|r| r.version.clone()))
    }

    fn ready(&mut self) -> Option<String> {
        self.read(|view| view.update.ready.as_ref().map(|(v, _)| v.clone()))
    }

    fn told(&mut self) -> Option<Vec<String>> {
        self.read(|view| view.report.clone())
    }
}

#[test]
fn a_new_version_is_fetched_and_installed_only_when_the_user_says_so() {
    let mut fx = packaged("ui-update", "9.0.0\nFaster thumbnails\n\nFewer bugs");
    assert_eq!(fx.offered().as_deref(), Some("9.0.0"));
    assert_eq!(fx.updated(), [""; 0]);
    fx.shot("90-update-offered");

    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.updated(), ["fetch 9.0.0"]);
    assert_eq!(fx.ready().as_deref(), Some("9.0.0"));
    fx.shot("91-update-ready");

    // Later: it stays fetched, and nothing is replaced.
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    assert_eq!(fx.updated(), ["fetch 9.0.0"]);

    // Asked again, it is not fetched again.
    fx.update(MosaicApp::check_for_updates);
    assert_eq!(fx.updated(), ["fetch 9.0.0"]);

    // Not while files are being written.
    fx.update(|view, _, _| view.busy = true);
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.updated(), ["fetch 9.0.0"]);
    assert!(fx.read(|view| view.error.is_some()));
    assert_eq!(fx.ready().as_deref(), Some("9.0.0"));

    fx.update(|view, _, _| view.busy = false);
    fx.update(MosaicApp::check_for_updates);
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.updated(), ["fetch 9.0.0", "install 9.0.0", "restart"]);
}

#[test]
fn a_new_version_that_is_declined_is_left_alone() {
    let mut fx = packaged("ui-update-later", "9.0.0\n");
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    assert_eq!(fx.updated(), [""; 0]);
    assert_eq!(fx.ready(), None);
    assert_eq!(fx.read(|view| view.error.clone()), None);
}

#[test]
fn the_check_at_start_can_be_turned_off() {
    let mut fx = packaged("ui-update-off", "9.0.0\n");
    fx.act(|window, cx| window.click("dialog-cancel", cx));
    fx.update(MosaicApp::toggle_update_check);

    let mut fx = fx.restart();
    assert_eq!(fx.offered(), None);
    let settings = std::fs::read_to_string(fx.dir.join("state/settings.ini")).unwrap();
    assert!(settings.contains("[Updates]\ncheck=no\n"), "{settings}");

    // Asked for, it is still made.
    fx.update(MosaicApp::check_for_updates);
    assert_eq!(fx.offered().as_deref(), Some("9.0.0"));
}

#[test]
fn only_a_check_the_user_asked_for_says_that_there_is_nothing() {
    let mut fx = packaged("ui-update-latest", "");
    assert_eq!(fx.told(), None);
    fx.update(MosaicApp::check_for_updates);
    let latest = format!("Mosaic {VERSION} is the latest version.");
    assert_eq!(fx.told(), Some(vec![latest]));
    assert_eq!(fx.read(|view| view.update.doing.clone()), None);

    let mut fx = packaged("ui-update-unreachable", "unreachable");
    assert_eq!(fx.told(), None);
    assert_eq!(fx.read(|view| view.error.clone()), None);
    fx.update(MosaicApp::check_for_updates);
    let lines = fx.told().unwrap();
    assert_eq!(lines[1], "unreachable");
}

#[test]
fn a_version_that_cannot_be_fetched_is_not_installed() {
    let mut fx = packaged("ui-update-torn", "torn-9.0.0\n");
    fx.act(|window, cx| window.click("dialog-ok", cx));
    assert_eq!(fx.updated(), ["fetch torn-9.0.0"]);
    assert_eq!(fx.ready(), None);
    assert_eq!(fx.told().unwrap()[1], "cut short");
}

#[test]
fn a_copy_that_cannot_be_replaced_asks_nothing() {
    let mut fx = Fixture::new("ui-update-none");
    assert!(fx.read(|view| view.updates.is_none()));
    fx.update(MosaicApp::check_for_updates);
    assert_eq!(fx.offered(), None);
    assert_eq!(fx.told(), None);
    assert_eq!(fx.read(|view| view.update.doing.clone()), None);
}
