//! The panel beside the picture, laid out like Picasa's: tabs of buttons and
//! sliders, replaced by a tool's own controls while it is in use, with Undo
//! and Redo always below.

use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::{
    Disableable as _, IconName, Selectable as _, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FontWeight, ImageSource, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, TestSupportExt as _, Window, div, img, px,
};
use picasa_format::TextStyle;
use picasa_format::text::Align;

use super::edit::{CROP_SHAPES, Effect, Knob, PALETTE, Tab, Tool, edit_name};
use super::*;

const PREVIEW_WIDTH: f32 = 64.;
const PREVIEW_HEIGHT: f32 = 48.;

fn heading(text: SharedString) -> Div {
    div()
        .mt_2()
        .font_weight(FontWeight::BOLD)
        .text_color(color(MUTED))
        .child(text)
}

fn hint(text: SharedString) -> Div {
    div()
        .text_size(px(12.))
        .text_color(color(MUTED))
        .child(text)
}

impl MosaicApp {
    pub(super) fn render_edit_panel(
        &mut self,
        id: PhotoId,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (tab, tool) = self
            .viewer
            .as_ref()
            .map_or((Tab::Basic, false), |v| (v.tab, v.tool.is_some()));
        let body = if tool {
            self.render_tool(cx)
        } else {
            match tab {
                Tab::Basic => self.render_basic_fixes(cx),
                Tab::Tuning => self.render_tuning(cx),
                Tab::Effects => self.render_effects(cx),
                Tab::Info => self.render_details(id).into_any_element(),
            }
        };
        let tab_button = |name: &'static str, icon: Glyph, this: Tab, tip: SharedString| {
            Button::new(name)
                .small()
                .icon(icon)
                .tooltip(tip)
                .when(tab == this, ButtonVariants::primary)
                .selected(tab == this)
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    view.set_tab(this, window, cx);
                }))
        };

        v_flex()
            .w(px(SIDEBAR_WIDTH))
            .flex_shrink_0()
            .p_2()
            .gap_1()
            .bg(color(PANEL))
            .border_r_1()
            .border_color(color(BORDER))
            .child(
                Button::new("back")
                    .icon(IconName::ArrowLeft)
                    .label(tr!("viewer.back"))
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.close_viewer(window, cx);
                    })),
            )
            .when(!tool, |this| {
                this.child(
                    h_flex()
                        .mt_1()
                        .gap_1()
                        .child(tab_button(
                            "tab-basic",
                            Glyph::Wrench,
                            Tab::Basic,
                            tr!("panel.basic"),
                        ))
                        .child(tab_button(
                            "tab-tuning",
                            Glyph::SlidersHorizontal,
                            Tab::Tuning,
                            tr!("panel.tuning"),
                        ))
                        .child(tab_button(
                            "tab-effects",
                            Glyph::Sparkles,
                            Tab::Effects,
                            tr!("panel.effects"),
                        ))
                        .child(tab_button(
                            "tab-info",
                            Glyph::Info,
                            Tab::Info,
                            tr!("panel.info"),
                        )),
                )
            })
            .child(
                div()
                    .id("panel-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
            .when(tool, |this| this.child(self.tool_buttons(cx)))
            .child(self.render_undo_redo(cx))
    }

    fn render_undo_redo(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (undo, redo) = (self.undo_name(), self.redo_name());
        let label = |key: &str, plain: &str, name: &Option<String>| match name {
            Some(name) => SharedString::from(t!(key, edit = name)),
            None => SharedString::from(t!(plain)),
        };
        v_flex()
            .gap_1()
            .pt_1()
            .border_t_1()
            .border_color(color(CHROME_DARK))
            .child(
                Button::new("undo")
                    .small()
                    .icon(Glyph::Undo2)
                    .label(label("panel.undo_edit", "panel.undo", &undo))
                    .disabled(undo.is_none())
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.undo(window, cx);
                    })),
            )
            .child(
                Button::new("redo")
                    .small()
                    .icon(Glyph::Redo2)
                    .label(label("panel.redo_edit", "panel.redo", &redo))
                    .disabled(redo.is_none())
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        view.redo(window, cx);
                    })),
            )
    }

    /// A slider under its name.
    fn knob_row(&self, knob: Knob, label: SharedString) -> Div {
        v_flex()
            .gap_0p5()
            .child(div().text_size(px(12.)).child(label))
            .child(div().px_1().child(Slider::new(self.knob(knob))))
    }

    fn render_basic_fixes(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tool = |name: &'static str, icon: Glyph, label: SharedString| {
            Button::new(name).icon(icon).label(label).w_full()
        };
        v_flex()
            .gap_1p5()
            .pt_1()
            .child(heading(tr!("panel.basic")))
            .child(tool("tool-crop", Glyph::Crop, tr!("edit.crop64")).on_click(
                cx.listener(|view, _: &ClickEvent, window, cx| view.start_crop(window, cx)),
            ))
            .child(
                tool("tool-straighten", Glyph::Ruler, tr!("edit.tilt")).on_click(cx.listener(
                    |view, _: &ClickEvent, window, cx| view.start_straighten(window, cx),
                )),
            )
            .child(
                tool("tool-lucky", Glyph::WandSparkles, tr!("edit.enhance")).on_click(cx.listener(
                    |view, _: &ClickEvent, window, cx| {
                        view.append_edit(&picasa_format::Filter::flag("enhance"), window, cx);
                    },
                )),
            )
            .child(tool("tool-text", Glyph::Type, tr!("edit.text")).on_click(
                cx.listener(|view, _: &ClickEvent, window, cx| view.start_text(window, cx)),
            ))
            .child(div().h_1())
            .child(self.knob_row(Knob::Fill, tr!("edit.fill")))
            .into_any_element()
    }

    fn render_tuning(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let neutral = self.viewer.as_ref().and_then(|v| v.neutral);
        v_flex()
            .gap_2()
            .pt_1()
            .child(heading(tr!("panel.tuning")))
            .child(self.knob_row(Knob::TuneFill, tr!("edit.fill")))
            .child(self.knob_row(Knob::Highlights, tr!("tuning.highlights")))
            .child(self.knob_row(Knob::Shadows, tr!("tuning.shadows")))
            .child(self.knob_row(Knob::Temperature, tr!("tuning.temperature")))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("pick-neutral")
                            .small()
                            .icon(Glyph::Pipette)
                            .label(tr!("tuning.neutral"))
                            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                view.start_neutral_pick(cx);
                            })),
                    )
                    .when_some(neutral, |this, [r, g, b]| {
                        this.child(
                            div()
                                .size_5()
                                .rounded(px(3.))
                                .border_1()
                                .border_color(color(BORDER))
                                .bg(gpui_kit::rgb(
                                    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b),
                                )),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_effects(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let previews = self.viewer.as_ref().map_or_default(|v| v.previews.clone());
        let buttons = Effect::ALL.into_iter().enumerate().map(|(index, effect)| {
            let picture = match previews.get(index) {
                Some(image) => img(ImageSource::Render(image.clone()))
                    .w(px(PREVIEW_WIDTH))
                    .h(px(PREVIEW_HEIGHT))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => div()
                    .w(px(PREVIEW_WIDTH))
                    .h(px(PREVIEW_HEIGHT))
                    .bg(color(CHROME))
                    .into_any_element(),
            };
            v_flex()
                .id(SharedString::from(format!("effect-{}", effect.filter())))
                .w(px(70.))
                .p(px(3.))
                .gap_0p5()
                .items_center()
                .rounded(px(3.))
                .cursor_pointer()
                .hover(|this| this.bg(color(CHROME)))
                .child(picture)
                .child(
                    div()
                        .w_full()
                        .text_size(px(11.))
                        .text_center()
                        .line_height(px(13.))
                        .child(SharedString::from(edit_name(effect.filter()))),
                )
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    view.start_effect(effect, window, cx);
                }))
                .test_support()
        });
        v_flex()
            .pt_1()
            .child(heading(tr!("panel.effects")))
            .child(
                h_flex()
                    .mt_1()
                    .flex_wrap()
                    .gap_x_0p5()
                    .gap_y_1()
                    .children(buttons),
            )
            .into_any_element()
    }

    /// A row of colours to pick from; `current` is ringed.
    fn swatches(
        name: &'static str,
        current: [u8; 3],
        cx: &mut Context<Self>,
        pick: fn(&mut Tool, [u8; 3]),
    ) -> Div {
        h_flex()
            .flex_wrap()
            .gap_1()
            .children(PALETTE.into_iter().enumerate().map(|(index, [r, g, b])| {
                div()
                    .id((name, index))
                    .size_5()
                    .rounded(px(3.))
                    .border_2()
                    .border_color(color(if current == [r, g, b] { ACCENT } else { BORDER }))
                    .bg(gpui_kit::rgb(
                        u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b),
                    ))
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.change_tool(window, cx, |tool| pick(tool, [r, g, b]));
                    }))
                    .test_support()
            }))
    }

    /// A click handler that changes the style of the caption being written.
    fn style_change(
        cx: &mut Context<Self>,
        change: fn(&mut TextStyle),
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |view, _: &ClickEvent, window, cx| {
            view.change_tool(window, cx, |tool| {
                if let Tool::Text { block, .. } = tool {
                    change(&mut block.style);
                }
            });
        })
    }

    /// Apply and Cancel, kept in view below a tool's controls however
    /// many of those there are.
    fn tool_buttons(&mut self, cx: &mut Context<Self>) -> Div {
        let tool = self.viewer.as_ref().and_then(|v| v.tool.as_ref());
        let can_apply = !matches!(tool, Some(Tool::Crop { rect: None, .. }));
        // Neither is applied: one ends with a click, the other with a name.
        let picking = matches!(tool, Some(Tool::PickNeutral | Tool::Face { .. }));
        let has_text = matches!(tool, Some(Tool::Text { .. }))
            && self
                .viewer
                .as_ref()
                .is_some_and(|v| !self.library.info(v.id).edits.text.is_empty());
        h_flex()
            .flex_wrap()
            .gap_2()
            .py_1()
            .when(!picking, |this| {
                this.child(
                    Button::new("apply")
                        .primary()
                        .label(tr!("panel.apply"))
                        .disabled(!can_apply)
                        .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                            view.apply_tool(window, cx);
                        })),
                )
            })
            .child(Button::new("cancel").label(tr!("panel.cancel")).on_click(
                cx.listener(|view, _: &ClickEvent, window, cx| view.cancel_tool(window, cx)),
            ))
            .when(has_text, |this| {
                this.child(Button::new("text-clear").label(tr!("text.clear")).on_click(
                    cx.listener(|view, _: &ClickEvent, window, cx| view.clear_text(window, cx)),
                ))
            })
    }

    fn render_tool(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(tool) = self.viewer.as_ref().and_then(|v| v.tool.as_ref()) else {
            return div().into_any_element();
        };
        let panel = v_flex().gap_2().pt_1();
        match tool {
            Tool::Crop {
                rect,
                shape,
                turned,
                ..
            } => Self::render_crop_tool(rect.is_some(), *shape, *turned, cx),
            Tool::Straighten { amount } => {
                let degrees = format!("{:+.1}°", (amount * 0.2).to_degrees());
                panel
                    .child(heading(tr!("edit.tilt")))
                    .child(hint(tr!("straighten.hint")))
                    .child(self.knob_row(Knob::Straighten, degrees.into()))
                    .into_any_element()
            }
            Tool::Effect { effect, colour, .. } => {
                let (effect, colour) = (*effect, *colour);
                let knobs = [Knob::ParamA, Knob::ParamB];
                panel
                    .child(heading(edit_name(effect.filter()).into()))
                    .when(effect.has_point(), |this| {
                        this.child(hint(tr!("effect.point_hint")))
                    })
                    .children(effect.settings().iter().zip(knobs).map(|(setting, knob)| {
                        self.knob_row(knob, SharedString::from(t!(setting.label)))
                    }))
                    .when(effect.has_colour(), |this| {
                        this.child(div().text_size(px(12.)).child(tr!("effect.colour")))
                            .child(Self::swatches(
                                "effect-colour",
                                colour,
                                cx,
                                |tool, picked| {
                                    if let Tool::Effect { colour, .. } = tool {
                                        *colour = picked;
                                    }
                                },
                            ))
                    })
                    .into_any_element()
            }
            Tool::Text { block, .. } => {
                let (style, font) = (block.style.clone(), block.font.clone());
                self.render_text_tool(&style, font, cx)
            }
            Tool::PickNeutral => panel
                .child(heading(tr!("tuning.neutral")))
                .child(hint(tr!("tuning.neutral_hint")))
                .into_any_element(),
            Tool::Face { .. } => panel
                .child(heading(tr!("people.add_manually")))
                .child(hint(tr!("people.draw_hint")))
                .into_any_element(),
        }
    }

    fn render_crop_tool(
        has_rect: bool,
        shape: usize,
        turned: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = v_flex().gap_2().pt_1();
        panel
            .child(heading(tr!("edit.crop64")))
            .child(hint(tr!("crop.hint")))
            .child(
                v_flex()
                    .gap_1()
                    .children(CROP_SHAPES.iter().enumerate().map(|(index, (label, ..))| {
                        Button::new(("crop-shape", index))
                            .small()
                            .label(SharedString::from(t!(*label)))
                            .when(index == shape, ButtonVariants::primary)
                            .selected(index == shape)
                            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                view.set_crop_shape(index, false, cx);
                            }))
                    })),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("crop-turn")
                            .small()
                            .icon(Glyph::RotateCw)
                            .label(tr!("crop.rotate"))
                            .selected(turned)
                            .disabled(shape < 3)
                            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                                view.set_crop_shape(shape, true, cx);
                            })),
                    )
                    .child(
                        Button::new("crop-reset")
                            .small()
                            .label(tr!("crop.reset"))
                            .disabled(!has_rect)
                            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                                view.change_tool(window, cx, |tool| {
                                    if let Tool::Crop { rect, .. } = tool {
                                        *rect = None;
                                    }
                                });
                            })),
                    ),
            )
            .into_any_element()
    }

    /// The installed fonts, to choose the caption's from.
    fn font_menu(font: String, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        Button::new("text-font")
            .small()
            .label(SharedString::from(font))
            .dropdown_menu(move |menu: PopupMenu, _, _| {
                let mut menu = menu.scrollable(true).max_h(px(320.));
                for family in mosaic_library::text::families() {
                    let view = view.clone();
                    let name = family.clone();
                    menu = menu.item(PopupMenuItem::new(family).on_click(move |_, window, cx| {
                        let name = name.clone();
                        view.update(cx, |view, cx| {
                            view.change_tool(window, cx, |tool| {
                                if let Tool::Text { block, .. } = tool {
                                    block.font = name;
                                }
                            });
                        });
                    }));
                }
                menu
            })
    }

    fn render_text_tool(
        &mut self,
        style: &TextStyle,
        font: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = v_flex().gap_2().pt_1();
        let rgb = |packed: u32| {
            let [_, r, g, b] = packed.to_be_bytes();
            [r, g, b]
        };
        let toggle = |name: &'static str, icon: Glyph, on: bool| {
            Button::new(name)
                .small()
                .icon(icon)
                .when(on, ButtonVariants::primary)
                .selected(on)
        };
        let style_change = Self::style_change;
        panel
            .child(heading(tr!("edit.text")))
            .child(hint(tr!("text.hint")))
            .child(Input::new(&self.caption).small())
            .child(Self::font_menu(font, cx))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        toggle("text-bold", Glyph::Bold, style.bold())
                            .on_click(style_change(cx, |style| style.set_bold(!style.bold()))),
                    )
                    .child(
                        toggle("text-italic", Glyph::Italic, style.italic())
                            .on_click(style_change(cx, |style| style.set_italic(!style.italic()))),
                    )
                    .child(div().w_1())
                    .child(
                        toggle(
                            "text-left",
                            Glyph::TextAlignStart,
                            style.align() == Align::Left,
                        )
                        .on_click(style_change(cx, |style| style.set_align(Align::Left))),
                    )
                    .child(
                        toggle(
                            "text-center",
                            Glyph::TextAlignCenter,
                            style.align() == Align::Center,
                        )
                        .on_click(style_change(cx, |style| {
                            style.set_align(Align::Center);
                        })),
                    )
                    .child(
                        toggle(
                            "text-right",
                            Glyph::TextAlignEnd,
                            style.align() == Align::Right,
                        )
                        .on_click(style_change(cx, |style| style.set_align(Align::Right))),
                    ),
            )
            .child(self.knob_row(Knob::TextSize, tr!("text.size")))
            .child(self.knob_row(Knob::TextAngle, tr!("text.angle")))
            .child(self.knob_row(Knob::TextOpacity, tr!("text.opacity")))
            .child(div().text_size(px(12.)).child(tr!("text.fill")))
            .child(Self::swatches(
                "text-fill",
                rgb(style.fill),
                cx,
                |tool, c| {
                    if let Tool::Text { block, .. } = tool {
                        block.style.fill = u32::from_be_bytes([255, c[0], c[1], c[2]]);
                    }
                },
            ))
            .child(div().text_size(px(12.)).child(tr!("text.outline")))
            .child(Self::swatches(
                "text-outline",
                rgb(style.outline),
                cx,
                |tool, c| {
                    if let Tool::Text { block, .. } = tool {
                        block.style.outline = u32::from_be_bytes([255, c[0], c[1], c[2]]);
                    }
                },
            ))
            .into_any_element()
    }

    /// What is drawn over the picture for the tool in use, for a picture
    /// `width` by `height` on screen.
    pub(super) fn picture_overlays(&self, width: f32, height: f32) -> Vec<AnyElement> {
        let shade = gpui_kit::rgba(0x00000090);
        let line = gpui_kit::rgba(0xffffffb0);
        let mut out = Vec::new();
        let Some(tool) = self.viewer.as_ref().and_then(|v| v.tool.as_ref()) else {
            return out;
        };
        let bar = |x: f32, y: f32, w: f32, h: f32| {
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(w.max(0.)))
                .h(px(h.max(0.)))
        };
        match tool {
            Tool::Crop {
                rect: Some([l, t, r, b]),
                ..
            } => {
                let (l, t, r, b) = (l * width, t * height, r * width, b * height);
                // Everything outside the rectangle is dimmed, as in Picasa.
                out.push(bar(0., 0., width, t).bg(shade).into_any_element());
                out.push(bar(0., b, width, height - b).bg(shade).into_any_element());
                out.push(bar(0., t, l, b - t).bg(shade).into_any_element());
                out.push(bar(r, t, width - r, b - t).bg(shade).into_any_element());
                out.push(
                    bar(l, t, r - l, b - t)
                        .border_1()
                        .border_color(line)
                        .into_any_element(),
                );
                for (x, y) in [(l, t), (r, t), (l, b), (r, b)] {
                    out.push(
                        bar(x - 4., y - 4., 8., 8.)
                            .bg(color(PANEL))
                            .border_1()
                            .border_color(color(TEXT))
                            .into_any_element(),
                    );
                }
            }
            Tool::Straighten { .. } => {
                // A grid to judge the horizon against.
                for step in 1..8 {
                    let at = step as f32 / 8.;
                    out.push(bar(at * width, 0., 1., height).bg(line).into_any_element());
                    out.push(bar(0., at * height, width, 1.).bg(line).into_any_element());
                }
            }
            Tool::Effect { effect, point, .. } if effect.has_point() => {
                let (x, y) = (point.0 * width, point.1 * height);
                out.push(bar(x - 9., y, 19., 1.).bg(line).into_any_element());
                out.push(bar(x, y - 9., 1., 19.).bg(line).into_any_element());
            }
            _ => {}
        }
        out
    }
}
