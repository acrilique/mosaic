//! Asking whether a newer version is out, and putting it in place once
//! the user says so. Nothing is fetched or replaced unasked.

use gpui_kit::component::v_flex;
use gpui_kit::{
    Context, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::dialogs::{Form, note};
use super::*;
use crate::update::{Install, Release, VERSION};

#[derive(Default)]
pub(super) struct State {
    /// What is being asked of the network, as the status bar says it.
    pub doing: Option<String>,
    /// The version the open dialog offers.
    pub offered: Option<Release>,
    /// A version that was fetched, and what puts it in place: kept until
    /// the app is started again, so that it is not fetched twice.
    pub ready: Option<(String, Install)>,
    task: Option<Task<()>>,
}

impl MosaicApp {
    /// Once, when the app starts, unless the user turned it off.
    pub(super) fn look_for_update_at_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.check_updates {
            self.look_for_update(false, window, cx);
        }
    }

    pub(super) fn check_for_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.update.ready.is_some() {
            self.update_ready_dialog(window, cx);
        } else {
            self.look_for_update(true, window, cx);
        }
    }

    pub(super) fn toggle_update_check(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.settings.check_updates = !self.settings.check_updates;
        self.save_settings();
        cx.notify();
    }

    /// `asked` by the user, who is then also told when there is nothing
    /// newer or the answer could not be had: a check the app made by
    /// itself only speaks up for a new version.
    fn look_for_update(&mut self, asked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(updates) = self.updates.clone() else {
            return;
        };
        if self.update.doing.is_some() {
            return;
        }
        if asked {
            self.update.doing = Some(t!("update.checking").into_owned());
            cx.notify();
        }
        self.update.task = Some(cx.spawn_in(window, async move |view, cx| {
            let found = cx.background_spawn(async move { updates.newer() }).await;
            view.update_in(cx, |view, window, cx| {
                view.update.doing = None;
                cx.notify();
                match found {
                    Ok(Some(release)) => view.offer_update(release, window, cx),
                    Ok(None) if asked => {
                        let lines = vec![t!("update.latest", version = VERSION).into_owned()];
                        view.report_dialog(tr!("update.title"), lines, None, window, cx);
                    }
                    Err(e) if asked => view.update_failed("update.no_answer", &e, window, cx),
                    Ok(None) | Err(_) => {}
                }
            })
            .ok();
        }));
    }

    fn update_failed(
        &mut self,
        what: &str,
        error: &std::io::Error,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lines = vec![t!(what).into_owned(), error.to_string()];
        self.report_dialog(tr!("update.title"), lines, None, window, cx);
    }

    fn offer_update(&mut self, release: Release, window: &mut Window, cx: &mut Context<Self>) {
        let mut form = Form::new(tr!("update.title"), tr!("update.install"));
        form.cancel = Some(tr!("update.later"));
        form.width = 520.;
        let out = t!("update.out", new = release.version, current = VERSION);
        let out = SharedString::from(out.into_owned());
        let notes: Vec<SharedString> = release
            .notes
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| SharedString::from(line.to_owned()))
            .collect();
        self.update.offered = Some(release);
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| {
                v_flex()
                    .gap_2()
                    .child(div().child(out.clone()))
                    .child(
                        v_flex()
                            .id("update-notes")
                            .gap_1()
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .children(notes.iter().cloned().map(note)),
                    )
                    .into_any_element()
            },
            Self::fetch_update,
        );
    }

    fn fetch_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(release) = self.update.offered.take() else {
            return;
        };
        let version = release.version;
        self.update.doing = Some(t!("update.fetching", version = version).into_owned());
        cx.notify();
        self.update.task = Some(cx.spawn_in(window, async move |view, cx| {
            let fetched = cx.background_spawn(async move { (release.fetch)() }).await;
            view.update_in(cx, |view, window, cx| {
                view.update.doing = None;
                cx.notify();
                match fetched {
                    Ok(install) => {
                        view.update.ready = Some((version, install));
                        view.update_ready_dialog(window, cx);
                    }
                    Err(e) => view.update_failed("update.not_fetched", &e, window, cx),
                }
            })
            .ok();
        }));
    }

    fn update_ready_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((version, _)) = &self.update.ready else {
            return;
        };
        let mut form = Form::new(tr!("update.title"), tr!("update.restart"));
        form.cancel = Some(tr!("update.later"));
        let ready = t!("update.ready", version = version).into_owned();
        Self::ask(form, ready, window, cx, Self::install_update);
    }

    fn install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(updates) = self.updates.clone() else {
            return;
        };
        // The app ends once the new version is in place, and on Windows
        // before that: nothing is to be half written then.
        if self.busy || self.create.movie_progress.is_some() {
            self.notice = None;
            self.error = Some(t!("update.working").into_owned());
            cx.notify();
            return;
        }
        let Some((version, install)) = self.update.ready.take() else {
            return;
        };
        self.update.doing = Some(t!("update.installing", version = version).into_owned());
        cx.notify();
        self.update.task = Some(cx.spawn_in(window, async move |view, cx| {
            let installed = cx
                .background_spawn(async move {
                    install()?;
                    updates.restart()
                })
                .await;
            view.update_in(cx, |view, window, cx| {
                view.update.doing = None;
                match installed {
                    Ok(()) => cx.quit(),
                    Err(e) => view.update_failed("update.not_installed", &e, window, cx),
                }
            })
            .ok();
        }));
    }
}
