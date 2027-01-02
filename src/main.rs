mod audio;
mod gamepad;
mod hyprland;
mod menu;
mod selector;
mod steam;

use async_channel::Receiver;
use gamepad::{Action, Input};
use gpui_kit::{AppContext, AsyncApp, QuitMode};
use std::{io, process::Command, thread};

async fn quick_menu(
    cx: &mut AsyncApp,
    shortcut: Input,
    inputs: &Receiver<Input>,
) -> io::Result<()> {
    let menu = cx.background_spawn(async { menu::Menu::load() }).await;
    if let Some(request) = selector::choose(cx, menu, shortcut, inputs.clone()).await? {
        cx.background_spawn(async move { request.run() }).await?;
    }
    Ok(())
}

fn main() {
    let (sender, inputs) = async_channel::unbounded();
    thread::spawn(move || {
        if let Err(err) = gamepad::listen(sender) {
            eprintln!("Gamepad input failed: {err}");
        }
    });

    gpui_kit::application()
        .with_assets(selector::Icons)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.spawn(async move |cx| {
                while let Ok(input) = inputs.recv().await {
                    if input.action != Action::Shortcut {
                        continue;
                    }
                    if let Err(err) = quick_menu(cx, input, &inputs).await {
                        eprintln!("Quick menu: {err}");
                        cx.background_spawn(async move {
                            let _ = Command::new("notify-send")
                                .args(["Quick menu", &err.to_string()])
                                .status();
                        })
                        .detach();
                    }
                    // Never replay a shortcut queued while an action was running.
                    while inputs.try_recv().is_ok() {}
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}
