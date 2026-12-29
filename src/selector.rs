use crate::gamepad::{Action, Input};
use crate::hyprland::Monitor;
use async_channel::{Receiver, Sender};
use gpui_kit::{
    AsyncApp, Bounds, Context, FocusHandle, FontWeight, KeyDownEvent, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    assets::{IconName, icon_assets},
    div,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    point,
    prelude::*,
    px, rgb, size, svg,
};
use std::io;

icon_assets!(pub Icons, [Monitor, Check, ArrowUpDown, Gamepad2]);

const ROW: f32 = 90.;
const GAP: f32 = 10.;
const HEADER: f32 = 78.;
const FOOTER: f32 = 76.;
const MARGIN: f32 = 18.;

struct Selector {
    monitors: Vec<Monitor>,
    selected: usize,
    visible: usize,
    focus: FocusHandle,
    answer: Sender<String>,
}

pub async fn choose(
    cx: &mut AsyncApp,
    monitors: Vec<Monitor>,
    pad: usize,
    inputs: Receiver<Input>,
) -> io::Result<Option<String>> {
    let selected = monitors.iter().position(|m| m.focused).unwrap_or(0);
    let focused = &monitors[selected];
    let origin = point(px(focused.x as f32), px(focused.y as f32));
    let display = cx.update(|cx| {
        cx.displays()
            .into_iter()
            .find(|d| d.bounds().origin == origin)
    });
    let visible = monitors.len().min(4);
    let height = HEADER + (ROW + GAP) * visible as f32 - GAP + FOOTER + 2. * MARGIN;
    let options = WindowOptions {
        display_id: display.map(|d| d.id()),
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(600.), px(height)),
        ))),
        window_background: WindowBackgroundAppearance::Transparent,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "gamepad-daemon".into(),
            layer: Layer::Overlay,
            // No anchors centers the surface. Ignore panels without reserving desktop space.
            anchor: Anchor::empty(),
            exclusive_zone: Some(px(-1.)),
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            ..Default::default()
        }),
        ..Default::default()
    };

    let (answer, result) = async_channel::bounded(1);
    let handle = cx
        .open_window(options, move |window, cx| {
            cx.new(|cx| {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                Selector {
                    monitors,
                    selected,
                    visible,
                    focus,
                    answer,
                }
            })
        })
        .await
        .map_err(io::Error::other)?;

    // Only the pad that opened the selector controls it. Closing the layer drops its sender.
    let _controls = cx.spawn(async move |cx| {
        while let Ok((id, action)) = inputs.recv().await {
            if id == pad
                && handle
                    .update(cx, |view, window, cx| {
                        view.act(action, window, cx);
                    })
                    .is_err()
            {
                break;
            }
        }
    });
    Ok(result.recv().await.ok())
}

impl Selector {
    fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.monitors.len();
        match action {
            Action::Previous => self.selected = (self.selected + count - 1) % count,
            Action::Next => self.selected = (self.selected + 1) % count,
            Action::Confirm => {
                let _ = self
                    .answer
                    .try_send(self.monitors[self.selected].name.clone());
                window.remove_window();
                return;
            }
            Action::Cancel | Action::Shortcut => {
                window.remove_window();
                return;
            }
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let action = match event.keystroke.key.as_str() {
            "up" | "left" => Action::Previous,
            "down" | "right" => Action::Next,
            "enter" => Action::Confirm,
            "escape" => Action::Cancel,
            _ => return,
        };
        self.act(action, window, cx);
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let monitor = &self.monitors[index];
        let selected = index == self.selected;
        let accent = rgb(0x67ccff);
        let label = if monitor.model.is_empty() {
            &monitor.name
        } else {
            &monitor.model
        };
        div()
            .id(("display", index))
            .flex()
            .items_center()
            .gap(px(18.))
            .px(px(20.))
            .h(px(ROW))
            .rounded(px(13.))
            .border_2()
            .border_color(if selected { accent } else { rgb(0x303946) })
            .bg(if selected {
                rgb(0x19374d)
            } else {
                rgb(0x222b37)
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected = index;
                this.act(Action::Confirm, window, cx);
            }))
            .child(
                svg()
                    .path(IconName::Monitor.path())
                    .size(px(38.))
                    .text_color(if selected { accent } else { rgb(0xadbccc) }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(20.))
                                    .child(label.clone()),
                            )
                            .when(!monitor.model.is_empty(), |row| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .rounded(px(5.))
                                        .px(px(7.))
                                        .py(px(2.))
                                        .bg(rgb(0x101c29))
                                        .text_color(rgb(0xbad1e1))
                                        .text_size(px(13.))
                                        .child(monitor.name.clone()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_color(rgb(0xb4c6d6))
                            .text_size(px(16.))
                            .child(format!(
                                "{} × {}   ·   {} Hz",
                                monitor.width,
                                monitor.height,
                                monitor.hz()
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded_full()
                    .border_2()
                    .border_color(if selected { accent } else { rgb(0x637182) })
                    .when(selected, |circle| {
                        circle.bg(accent).child(
                            svg()
                                .path(IconName::Check.path())
                                .size(px(18.))
                                .text_color(rgb(0x092035)),
                        )
                    }),
            )
    }
}

fn button_hint(button: &'static str, color: u32, label: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(23.))
                .rounded_full()
                .bg(rgb(color))
                .text_color(rgb(0x101923))
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .child(button),
        )
        .child(label)
}

impl Render for Selector {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.monitors.len();
        let start = (self.selected / self.visible * self.visible).min(count - self.visible);
        let header = div()
            .flex()
            .justify_between()
            .items_center()
            .h(px(HEADER))
            .child(
                div()
                    .text_size(px(25.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Choose a display"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(rgb(0xadc2d7))
                    .child(
                        svg()
                            .path(IconName::Gamepad2.path())
                            .size(px(22.))
                            .text_color(rgb(0xadc2d7)),
                    )
                    .child("Big Picture"),
            );
        let rows = div()
            .flex()
            .flex_col()
            .gap(px(GAP))
            .children((start..start + self.visible).map(|index| self.row(index, cx)));
        let footer = div()
            .flex()
            .items_center()
            .h(px(FOOTER))
            .gap(px(24.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(rgb(0xa9bacd))
                    .when(count > 1, |hint| {
                        hint.child(
                            svg()
                                .path(IconName::ArrowUpDown.path())
                                .size(px(18.))
                                .text_color(rgb(0xa9bacd)),
                        )
                        .child(if count > self.visible {
                            format!("{} / {}", self.selected + 1, count)
                        } else {
                            "Navigate".to_owned()
                        })
                    }),
            )
            .child(button_hint("A", 0x83e4a1, "Launch"))
            .child(button_hint("B", 0xff908b, "Cancel"));
        div()
            .size_full()
            .p(px(MARGIN))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .px(px(24.))
                    .rounded(px(20.))
                    .bg(rgb(0x151d28))
                    .shadow_lg()
                    .border_1()
                    .border_color(rgb(0x394658))
                    .text_size(px(16.))
                    .text_color(rgb(0xf1f6fc))
                    .child(header)
                    .child(rows)
                    .child(footer),
            )
    }
}
