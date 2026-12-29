mod gamepad;
mod hyprland;
mod selector;
mod steam;

use async_channel::Receiver;
use gamepad::{Action, Input};
use gpui_kit::{AppContext, AsyncApp, QuitMode};
use std::{io, thread};

async fn toggle(cx: &mut AsyncApp, pad: usize, inputs: &Receiver<Input>) -> io::Result<()> {
    let displays = cx
        .background_spawn(async {
            if steam::close_big_picture()? {
                Ok(None)
            } else {
                hyprland::monitors().map(Some)
            }
        })
        .await?;
    if let Some(displays) = displays
        && let Some(name) = selector::choose(cx, displays, pad, inputs.clone()).await?
    {
        cx.background_spawn(async move { steam::launch_on(&name) })
            .await?;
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
                while let Ok((pad, action)) = inputs.recv().await {
                    if action != Action::Shortcut {
                        continue;
                    }
                    if let Err(err) = toggle(cx, pad, &inputs).await {
                        eprintln!("Failed to toggle Steam: {err}");
                    }
                    // Never replay a shortcut queued while Steam was shutting down.
                    while inputs.try_recv().is_ok() {}
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}
