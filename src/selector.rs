use crate::gamepad::{Action, Input};
use crate::menu::{Choice, Menu, Outcome, Page, Request};
use async_channel::{Receiver, Sender};
use gpui_kit::{
    AsyncApp, Bounds, ClickEvent, Context, DisplayId, FocusHandle, FontWeight, KeyDownEvent,
    Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    assets::{IconName, icon_assets},
    div,
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    point,
    prelude::*,
    px, rgb, size, svg,
};
use std::io;

icon_assets!(pub Icons, [Monitor, Check, Move, Gamepad2, Mic, Volume2, MoonStar, ChevronRight]);

const ROW: f32 = 78.;
const GAP: f32 = 10.;
const HEADER: f32 = 78.;
const FOOTER: f32 = 76.;
const MARGIN: f32 = 18.;
const VISIBLE: usize = 4;
const ACCENT: u32 = 0x67ccff;

struct Selector {
    menu: Menu,
    focus: FocusHandle,
    answer: Sender<Request>,
}

fn overlay_options(display: DisplayId, focused: bool) -> WindowOptions {
    let height = HEADER + (ROW + GAP) * VISIBLE as f32 - GAP + FOOTER + 2. * MARGIN + 2.;
    WindowOptions {
        display_id: Some(display),
        focus: focused,
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(728.), px(height)),
        ))),
        window_background: WindowBackgroundAppearance::Transparent,
        kind: WindowKind::LayerShell(LayerShellOptions {
            namespace: "gamepad-daemon".into(),
            layer: Layer::Overlay,
            // No anchors centers the surface. Ignore panels without reserving desktop space.
            anchor: Anchor::empty(),
            exclusive_zone: Some(px(-1.)),
            keyboard_interactivity: if focused {
                KeyboardInteractivity::Exclusive
            } else {
                KeyboardInteractivity::None
            },
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub async fn choose(
    cx: &mut AsyncApp,
    menu: Menu,
    shortcut: Input,
    inputs: Receiver<Input>,
) -> io::Result<Option<Request>> {
    let pad = shortcut.pad;
    // One grab covers every overlay and submenu. Drop it before running the action.
    let _grab = shortcut.grab();
    let origin = point(px(menu.origin.0 as f32), px(menu.origin.1 as f32));
    let mut displays = cx.update(|cx| cx.displays());
    // Give just one layer keyboard focus, preferring the current Hyprland output.
    displays.sort_by_key(|display| display.bounds().origin != origin);

    // All surfaces render the same GPUI entity, so one input updates every display.
    let (answer, result) = async_channel::bounded(1);
    let selector = cx.new(|cx| Selector {
        menu,
        focus: cx.focus_handle(),
        answer,
    });
    let mut handles = Vec::new();
    for display in displays {
        let focused = handles.is_empty();
        let options = overlay_options(display.id(), focused);
        let view = selector.clone();
        let layer = cx
            .open_window(options, move |window, cx| {
                if focused {
                    let focus = view.read(cx).focus.clone();
                    window.focus(&focus, cx);
                }
                view
            })
            .await;
        match layer {
            Ok(handle) => handles.push(handle),
            Err(err) => eprintln!("Failed to open selector on {:?}: {err}", display.id()),
        }
    }
    if handles.is_empty() {
        return Err(io::Error::other("No display could show the selector"));
    }

    // Let the last surface release the sender if the compositor closes the layers.
    let view = selector.downgrade();
    drop(selector);
    let _controls = cx.spawn(async move |cx| {
        while let Ok(input) = inputs.recv().await {
            if input.pad == pad
                && view
                    .update(cx, |selector, cx| selector.act(input.action, cx))
                    .is_err()
            {
                break;
            }
        }
    });
    let choice = result.recv().await.ok();
    for handle in handles {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
    Ok(choice)
}

impl Selector {
    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        match self.menu.act(action) {
            Outcome::Stay => cx.notify(),
            Outcome::Run(request) => {
                let _ = self.answer.try_send(request);
            }
            Outcome::Dismiss => {
                self.answer.close();
            }
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.is_held {
            return;
        }
        let action = match event.keystroke.key.as_str() {
            "up" => Action::Up,
            "down" => Action::Down,
            "left" => Action::Left,
            "right" => Action::Right,
            "enter" => Action::Confirm,
            "escape" => Action::Cancel,
            _ => return,
        };
        self.act(action, cx);
    }

    fn tile(&self, index: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tile = &self.menu.tiles[index];
        let selected = self.menu.tile == index;
        let color = rgb([ACCENT, 0x72e1be, 0xb6a3ff, 0xffcc80][index]);
        div()
            .id(("tile", index))
            .flex()
            .flex_col()
            .justify_between()
            .flex_1()
            .min_w_0()
            .h(px(152.))
            .p(px(20.))
            .rounded(px(15.))
            .border_2()
            .border_color(if selected { rgb(ACCENT) } else { rgb(0x303c4b) })
            .bg(if selected {
                rgb(0x19374d)
            } else {
                rgb(0x222b37)
            })
            .cursor_pointer()
            .hover(|style| style.border_color(rgb(0x93deff)))
            .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                if this.menu.cursor.is_none() && click.click_count() == 1 {
                    this.menu.tile = index;
                    this.act(Action::Confirm, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(svg().path(tile.icon.path()).size(px(34.)).text_color(color))
                    .child(
                        svg()
                            .path(IconName::ChevronRight.path())
                            .size(px(21.))
                            .text_color(if selected { rgb(ACCENT) } else { rgb(0x899cb1) }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tile.title),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.))
                            .text_color(rgb(0xb4c6d6))
                            .child(tile.subtitle.clone()),
                    ),
            )
    }

    fn row(
        &self,
        index: usize,
        choice: &Choice,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = Some(index) == self.menu.cursor;
        let tile = self.menu.tile;
        let accent = rgb(ACCENT);
        let icon = match choice.request {
            Request::Launch(_) => IconName::Monitor,
            _ => self.menu.tiles[self.menu.tile].icon,
        };
        div()
            .id(("choice", index))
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
            .hover(|style| style.border_color(rgb(0x93deff)))
            .on_click(cx.listener(move |this, click, _, cx| {
                this.choose_item(tile, index, click, cx);
            }))
            .child(
                svg()
                    .path(icon.path())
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
                                    .child(choice.label.clone()),
                            )
                            .when_some(choice.badge.clone(), |row, badge| {
                                row.child(
                                    div()
                                        .flex_shrink_0()
                                        .rounded(px(5.))
                                        .px(px(7.))
                                        .py(px(2.))
                                        .bg(rgb(0x101c29))
                                        .text_color(rgb(0xbad1e1))
                                        .text_size(px(13.))
                                        .child(badge),
                                )
                            }),
                    )
                    .when(!choice.detail.is_empty(), |row| {
                        row.child(
                            div()
                                .truncate()
                                .text_color(rgb(0xb4c6d6))
                                .text_size(px(16.))
                                .child(choice.detail.clone()),
                        )
                    }),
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

    fn choose_item(
        &mut self,
        tile: usize,
        index: usize,
        click: &ClickEvent,
        cx: &mut Context<Self>,
    ) {
        // Ignore a double-click on the tile or a stale click from another display.
        if click.click_count() == 1 && self.menu.tile == tile && self.menu.cursor.is_some() {
            self.menu.cursor = Some(index);
            self.act(Action::Confirm, cx);
        }
    }

    fn confirmation(
        &self,
        message: &'static str,
        accept: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tile = self.menu.tile;
        div()
            .flex()
            .flex_col()
            .gap(px(28.))
            .child(
                div()
                    .text_size(px(18.))
                    .text_color(rgb(0xc2d0df))
                    .child(message),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .children(
                        ["Cancel", accept]
                            .into_iter()
                            .enumerate()
                            .map(|(index, label)| {
                                let focused = self.menu.cursor == Some(index);
                                let color = if index == 0 { ACCENT } else { 0xff908b };
                                div()
                                    .id(("confirm", index))
                                    .flex()
                                    .flex_1()
                                    .items_center()
                                    .justify_center()
                                    .h(px(64.))
                                    .rounded(px(12.))
                                    .border_2()
                                    .border_color(rgb(if focused { color } else { 0x394658 }))
                                    .bg(rgb(match (focused, index) {
                                        (true, 0) => 0x19374d,
                                        (true, _) => 0x462b36,
                                        _ => 0x222b37,
                                    }))
                                    .text_color(rgb(color))
                                    .text_size(px(19.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .cursor_pointer()
                                    .hover(move |s| s.border_color(rgb(color)))
                                    .on_click(cx.listener(move |this, click, _, cx| {
                                        this.choose_item(tile, index, click, cx);
                                    }))
                                    .child(label)
                            }),
                    ),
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
        let tile = &self.menu.tiles[self.menu.tile];
        let mut hint = "Navigate".to_owned();
        let mut confirm = "Select";
        let (title, content) = match (self.menu.cursor, &tile.page) {
            (None, _) => {
                let grid = div()
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .children([0, 2].map(|start| {
                        div()
                            .flex()
                            .gap(px(14.))
                            .child(self.tile(start, cx))
                            .child(self.tile(start + 1, cx))
                    }));
                ("Quick menu".to_owned(), grid)
            }
            (Some(cursor), Page::List { title, choices, .. }) => {
                if choices.len() > VISIBLE {
                    hint = format!("{} / {}", cursor + 1, choices.len());
                }
                confirm = if matches!(choices[cursor].request, Request::Launch(_)) {
                    "Launch"
                } else {
                    "Set default"
                };
                let start = cursor.saturating_sub(VISIBLE - 1);
                let rows = div().flex().flex_col().gap(px(GAP)).children(
                    choices
                        .iter()
                        .enumerate()
                        .skip(start)
                        .take(VISIBLE)
                        .map(|(index, item)| self.row(index, item, cx)),
                );
                (title.to_string(), rows)
            }
            (
                Some(_),
                Page::Confirm {
                    message, accept, ..
                },
            ) => (
                format!("{}?", tile.title),
                div().child(self.confirmation(message, accept, cx)),
            ),
            (Some(_), Page::Unavailable(message)) => {
                confirm = "Back";
                (
                    tile.title.to_owned(),
                    div().text_color(rgb(0xffbcb7)).child(message.clone()),
                )
            }
        };
        let header = div().flex().items_center().h(px(HEADER)).child(
            div()
                .text_size(px(26.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        );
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
                    .when(confirm != "Back", |row| {
                        row.child(
                            svg()
                                .path(IconName::Move.path())
                                .size(px(18.))
                                .text_color(rgb(0xa9bacd)),
                        )
                        .child(hint)
                    }),
            )
            .child(button_hint("A", 0x83e4a1, confirm))
            .child(
                div()
                    .id("back")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Cancel, cx)))
                    .child(button_hint(
                        "B",
                        0xff908b,
                        if self.menu.cursor.is_some() {
                            "Back"
                        } else {
                            "Close"
                        },
                    )),
            );
        div()
            .size_full()
            .p(px(MARGIN))
            .flex()
            .items_center()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .px(px(24.))
                    .rounded(px(20.))
                    .bg(rgb(0x151d28))
                    .shadow_lg()
                    .border_1()
                    .border_color(rgb(0x394658))
                    .text_size(px(16.))
                    .text_color(rgb(0xf1f6fc))
                    .child(header)
                    .child(content)
                    .child(footer),
            )
    }
}
