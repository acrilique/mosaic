//! Picasa's Tags panel: the tags of the selected photos, and a field to
//! add one to all of them.

use std::collections::BTreeMap;

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    px,
};

use super::*;

impl MosaicApp {
    pub(super) fn toggle_tags_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.tags_panel = !self.settings.tags_panel;
        if self.settings.tags_panel {
            self.settings.properties_panel = false;
        }
        if self.settings.tags_panel && self.settings.people_panel {
            // The People panel had the place, and its tool with it.
            self.settings.people_panel = false;
            self.cancel_face_tool(window, cx);
        }
        self.save_settings();
        // The thumbnails have more or less room now.
        self.library_will_change();
        cx.notify();
    }

    /// Each tag on any of the targets, with how many of them have it.
    pub(super) fn target_tags(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for id in self.targets() {
            for tag in &self.library.info(id).tags {
                *counts.entry(tag.clone()).or_default() += 1;
            }
        }
        counts.into_iter().collect()
    }

    pub(super) fn render_tags_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let targets = self.targets().len();
        let tags = self.target_tags();
        let rows = tags.into_iter().enumerate().map(|(index, (tag, count))| {
            let label = if count < targets {
                format!("{tag} ({count})")
            } else {
                tag.clone()
            };
            h_flex()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(label)),
                )
                .child(
                    Button::new(("tag-remove", index))
                        .ghost()
                        .xsmall()
                        .icon(Glyph::X)
                        .tooltip(tr!("tags.remove"))
                        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                            view.remove_tag(&tag, window, cx);
                        })),
                )
        });
        v_flex()
            .w(px(TAGS_WIDTH))
            .flex_shrink_0()
            .p_2()
            .gap_2()
            .bg(color(PANEL))
            .border_l_1()
            .border_color(color(BORDER))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(color(MUTED))
                    .child(tr!("tags.title")),
            )
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.new_tag).small()),
                    )
                    .child(
                        Button::new("tag-add")
                            .small()
                            .icon(Glyph::Plus)
                            .tooltip(tr!("tags.add"))
                            .disabled(targets == 0)
                            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                                view.add_typed_tag(window, cx);
                            })),
                    ),
            )
            .when(targets == 0, |this| {
                this.child(
                    div()
                        .text_size(px(12.))
                        .text_color(color(MUTED))
                        .child(tr!("tags.none_selected")),
                )
            })
            .child(
                v_flex()
                    .id("tag-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_0p5()
                    .children(rows),
            )
            .into_any_element()
    }
}
