//! The small windows that ask before something is done: Picasa's album
//! properties, its rename box, and the questions before files are moved
//! or deleted.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogEntrance;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use super::*;

type Confirm = Rc<dyn Fn(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>)>;

pub(super) struct Form {
    pub title: SharedString,
    pub ok: SharedString,
    /// What the button that only closes the dialog says; `None` leaves
    /// that button out, for a dialog that only tells something.
    pub cancel: Option<SharedString>,
    /// The button is drawn as one that destroys something.
    pub danger: bool,
    pub width: f32,
    /// The field to type in straight away, whose Enter key confirms.
    pub input: Option<Entity<InputState>>,
}

impl Form {
    pub fn new(title: SharedString, ok: SharedString) -> Self {
        Form {
            title,
            ok,
            cancel: Some(tr!("panel.cancel")),
            danger: false,
            width: 420.,
            input: None,
        }
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn input(mut self, input: &Entity<InputState>) -> Self {
        self.input = Some(input.clone());
        self
    }
}

/// A line of explanation inside a dialog.
pub(super) fn note(text: impl Into<SharedString>) -> AnyElement {
    div()
        .text_size(px(12.))
        .text_color(color(MUTED))
        .child(text.into())
        .into_any_element()
}

/// A field under its name.
pub(super) fn field(label: SharedString, control: impl IntoElement) -> AnyElement {
    v_flex()
        .gap_1()
        .child(div().text_size(px(12.)).child(label))
        .child(control)
        .into_any_element()
}

impl MosaicApp {
    /// Opens a dialog with Cancel and one button that runs `confirm`.
    /// `body` draws what is between the title and the buttons, every time
    /// the dialog is drawn.
    pub(super) fn open_form(
        form: Form,
        window: &mut Window,
        cx: &mut Context<Self>,
        body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
        confirm: impl Fn(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>) + 'static,
    ) {
        let view = cx.entity();
        let confirm: Confirm = Rc::new(confirm);
        let run = {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                window.close_dialog(cx);
                view.update(cx, |view, cx| confirm(view, window, cx));
            }
        };
        // Kept by the dialog, so that it ends with it: the field would
        // otherwise be held for good by its own listener.
        let enter = form.input.as_ref().map(|input| {
            let run = run.clone();
            window.subscribe(input, cx, move |_, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    run(window, cx);
                }
            })
        });
        let first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            let _ = &enter;
            if first.replace(false)
                && let Some(input) = &form.input
            {
                input.focus_handle(cx).focus(window, cx);
            }
            let run = run.clone();
            let ok = Button::new("dialog-ok").label(form.ok.clone());
            let ok = if form.danger {
                ok.danger()
            } else {
                ok.primary()
            };
            dialog
                .title(form.title.clone())
                .width(px(form.width))
                .entrance(DialogEntrance::None)
                .child(v_flex().gap_3().text_size(px(13.)).child(body(window, cx)))
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .children(form.cancel.clone().map(|cancel| {
                            Button::new("dialog-cancel")
                                .label(cancel)
                                .on_click(|_: &ClickEvent, window, cx| window.close_dialog(cx))
                        }))
                        .child(ok.on_click(move |_: &ClickEvent, window, cx| run(window, cx))),
                )
        });
    }

    /// A dialog that only asks a question.
    pub(super) fn ask(
        form: Form,
        question: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        confirm: impl Fn(&mut MosaicApp, &mut Window, &mut Context<MosaicApp>) + 'static,
    ) {
        let question = SharedString::from(question);
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| div().child(question.clone()).into_any_element(),
            confirm,
        );
    }

    /// Tells what became of a long piece of work: the first line says it,
    /// the others what went wrong. With `shown`, a button opens that
    /// file or folder.
    pub(super) fn report_dialog(
        &mut self,
        title: SharedString,
        lines: Vec<String>,
        shown: Option<(SharedString, PathBuf)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.report = Some(lines.clone());
        let mut form = Form::new(title, tr!("dialog.ok"));
        match &shown {
            Some((label, _)) => {
                form.ok = label.clone();
                form.cancel = Some(tr!("dialog.close"));
            }
            None => form.cancel = None,
        }
        form.width = 520.;
        let lines: Vec<SharedString> = lines.into_iter().map(SharedString::from).collect();
        Self::open_form(
            form,
            window,
            cx,
            move |_, _| {
                let (first, rest) = lines.split_first().unzip();
                v_flex()
                    .gap_2()
                    .children(first.cloned().map(|line| div().child(line)))
                    .child(
                        v_flex()
                            .id("report-lines")
                            .gap_1()
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .children(rest.into_iter().flatten().cloned().map(note)),
                    )
                    .into_any_element()
            },
            move |view, _, cx| {
                if let Some((_, path)) = &shown {
                    view.outside.open(path, cx);
                }
            },
        );
    }

    /// A text field for a dialog, holding `value`.
    pub(super) fn dialog_input(
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        cx.new(|cx| InputState::new(window, cx).default_value(value.to_owned()))
    }
}
