use crate::audio::{Device, Kind};
use crate::gamepad::Action;
use crate::{hyprland, steam};
use gpui_kit::assets::IconName;
use std::io;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Launch(String),
    CloseSteam,
    SetDefault(Kind, String),
    Sleep,
}

impl Request {
    pub fn run(self) -> io::Result<()> {
        match self {
            Self::Launch(name) => steam::launch_on(&name),
            Self::CloseSteam => steam::close_big_picture(),
            Self::SetDefault(kind, name) => kind.set_default(&name),
            Self::Sleep => {
                let status = Command::new("systemctl")
                    .args(["--no-ask-password", "suspend"])
                    .status()?;
                if !status.success() {
                    return Err(io::Error::other(format!("Suspend failed: {status}")));
                }
                Ok(())
            }
        }
    }
}

pub struct Choice {
    pub label: String,
    pub detail: String,
    pub badge: Option<String>,
    pub request: Request,
}

pub enum Page {
    List {
        title: &'static str,
        choices: Vec<Choice>,
        initial: usize,
    },
    Confirm {
        message: &'static str,
        accept: &'static str,
        request: Request,
    },
    Unavailable(String),
}

pub struct Tile {
    pub title: &'static str,
    pub subtitle: String,
    pub icon: IconName,
    pub page: Page,
}

impl Tile {
    fn steam(running: io::Result<bool>, monitors: io::Result<Vec<hyprland::Monitor>>) -> Self {
        if matches!(running, Ok(true)) {
            return Self {
                title: "Close SteamUI",
                subtitle: "Running in Gamescope".into(),
                icon: IconName::Gamepad2,
                page: Page::Confirm {
                    message: "Exiting Steam may interrupt a running game. Save your progress first.",
                    accept: "Close SteamUI",
                    request: Request::CloseSteam,
                },
            };
        }
        let page = match running.and(monitors) {
            Ok(monitors) if !monitors.is_empty() => Page::List {
                title: "Choose a display",
                initial: monitors.iter().position(|m| m.focused).unwrap_or(0),
                choices: monitors
                    .into_iter()
                    .map(|m| Choice {
                        detail: format!("{} × {}   ·   {} Hz", m.width, m.height, m.hz()),
                        badge: (!m.model.is_empty()).then(|| m.name.clone()),
                        label: if m.model.is_empty() {
                            m.name.clone()
                        } else {
                            m.model
                        },
                        request: Request::Launch(m.name),
                    })
                    .collect(),
            },
            Err(err) => Page::Unavailable(err.to_string()),
            Ok(_) => Page::Unavailable("No displays available".into()),
        };
        Self {
            title: "Open SteamUI",
            subtitle: "Big Picture in Gamescope".into(),
            icon: IconName::Gamepad2,
            page,
        }
    }

    fn audio(kind: Kind, devices: io::Result<Vec<Device>>) -> Self {
        let (title, heading, icon) = match kind {
            Kind::Input => ("Change Input Device", "Audio input", IconName::Mic),
            Kind::Output => ("Change Output Device", "Audio output", IconName::Volume2),
        };
        let mut subtitle = "No default device".to_owned();
        let page = match devices {
            Ok(devices) if !devices.is_empty() => {
                let current = devices.iter().position(|d| d.current);
                if let Some(i) = current {
                    subtitle = devices[i].label.clone();
                }
                Page::List {
                    title: heading,
                    initial: current.unwrap_or(0),
                    choices: devices
                        .into_iter()
                        .map(|d| Choice {
                            label: d.label,
                            detail: d.profile,
                            badge: d.current.then(|| "Default".into()),
                            request: Request::SetDefault(kind, d.name),
                        })
                        .collect(),
                }
            }
            Ok(_) => Page::Unavailable("No audio devices detected.".into()),
            Err(err) => Page::Unavailable(err.to_string()),
        };
        Self {
            title,
            subtitle,
            icon,
            page,
        }
    }

    fn sleep() -> Self {
        Self {
            title: "Put PC to Sleep",
            subtitle: "Suspend your session".into(),
            icon: IconName::MoonStar,
            page: Page::Confirm {
                message: "Your apps will stay open. Wake your PC to continue where you left off.",
                accept: "Sleep",
                request: Request::Sleep,
            },
        }
    }
}

pub struct Menu {
    pub origin: (i32, i32),
    pub tiles: [Tile; 4],
    pub tile: usize,
    // None is the tile grid. Submenus keep their own cursor so Back restores the tile.
    pub cursor: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Dismiss,
    Run(Request),
}

impl Menu {
    pub fn load() -> Self {
        let monitors = hyprland::monitors();
        let origin = monitors
            .as_ref()
            .ok()
            .and_then(|list| list.iter().find(|m| m.focused))
            .map(|m| (m.x, m.y))
            .unwrap_or_default();
        Self {
            origin,
            tiles: [
                Tile::steam(steam::big_picture_running(), monitors),
                Tile::audio(Kind::Input, Kind::Input.devices()),
                Tile::audio(Kind::Output, Kind::Output.devices()),
                Tile::sleep(),
            ],
            tile: 0,
            cursor: None,
        }
    }

    pub fn act(&mut self, action: Action) -> Outcome {
        use Action::*;
        if matches!(action, Shortcut | Disconnect) {
            return Outcome::Dismiss;
        }
        if action == Cancel {
            return if self.cursor.take().is_some() {
                Outcome::Stay
            } else {
                Outcome::Dismiss
            };
        }

        let page = &self.tiles[self.tile].page;
        if let Some(cursor) = &mut self.cursor {
            match (page, action) {
                (Page::List { choices, .. }, Confirm) => {
                    return Outcome::Run(choices[*cursor].request.clone());
                }
                (Page::List { choices, .. }, _) => {
                    let count = choices.len();
                    let step = if matches!(action, Left | Up) {
                        count - 1
                    } else {
                        1
                    };
                    *cursor = (*cursor + step) % count;
                }
                (Page::Confirm { request, .. }, Confirm) if *cursor == 1 => {
                    return Outcome::Run(request.clone());
                }
                (_, Confirm) => self.cursor = None,
                (Page::Confirm { .. }, _) => *cursor = usize::from(matches!(action, Right | Down)),
                (Page::Unavailable(_), _) => {}
            }
        } else {
            match action {
                // The low bit is the column and the next bit is the row in the 2×2 grid.
                Left | Right => self.tile ^= 1,
                Up | Down => self.tile ^= 2,
                Confirm => {
                    self.cursor = Some(match page {
                        Page::List { initial, .. } => *initial,
                        _ => 0, // Always focus Cancel for destructive actions.
                    })
                }
                _ => {}
            }
        }
        Outcome::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;

    fn menu(running: bool) -> Menu {
        let monitors = serde_json::from_str(r#"[
            {"name":"DP-1","x":0,"y":0,"width":1920,"height":1080,"refreshRate":60,"focused":false},
            {"name":"DP-2","x":1920,"y":0,"width":1920,"height":1080,"refreshRate":60,"focused":true}
        ]"#).unwrap();
        let devices = || {
            ["speaker", "headset"]
                .map(|name| Device {
                    label: name.into(),
                    name: name.into(),
                    current: name == "headset",
                    profile: String::new(),
                })
                .into()
        };
        Menu {
            origin: (0, 0),
            tiles: [
                Tile::steam(Ok(running), Ok(monitors)),
                Tile::audio(Kind::Input, Ok(devices())),
                Tile::audio(Kind::Output, Ok(devices())),
                Tile::sleep(),
            ],
            tile: 0,
            cursor: None,
        }
    }

    #[test]
    fn both_destructive_actions_require_explicit_confirmation() {
        for (tile, request) in [(0, Request::CloseSteam), (3, Request::Sleep)] {
            let mut menu = menu(true);
            menu.tile = tile;
            assert_eq!(menu.act(Confirm), Outcome::Stay);
            assert_eq!(menu.act(Confirm), Outcome::Stay);
            assert_eq!(menu.cursor, None);
            menu.act(Confirm);
            menu.act(Right);
            assert_eq!(menu.act(Cancel), Outcome::Stay);
            menu.act(Confirm);
            assert_eq!(menu.cursor, Some(0));
            menu.act(Right);
            assert_eq!(menu.act(Confirm), Outcome::Run(request));
        }
    }

    #[test]
    fn open_steam_starts_on_the_focused_display() {
        let mut menu = menu(false);
        assert_eq!(menu.tiles[0].title, "Open SteamUI");
        assert_eq!(menu.act(Confirm), Outcome::Stay);
        assert_eq!(menu.cursor, Some(1));
        menu.act(Up);
        assert_eq!(
            menu.act(Confirm),
            Outcome::Run(Request::Launch("DP-1".into()))
        );
        assert_eq!(self::menu(true).tiles[0].title, "Close SteamUI");
    }

    #[test]
    fn audio_lists_start_on_the_default_and_preserve_direction() {
        for (action, kind) in [(Right, Kind::Input), (Down, Kind::Output)] {
            let mut menu = menu(false);
            menu.act(action);
            menu.act(Confirm);
            assert_eq!(menu.cursor, Some(1));
            menu.act(Down);
            assert_eq!(
                menu.act(Confirm),
                Outcome::Run(Request::SetDefault(kind, "speaker".into()))
            );
        }
    }

    #[test]
    fn unavailable_audio_does_not_block_other_tiles() {
        let mut menu = menu(false);
        menu.tiles[1] = Tile::audio(Kind::Input, Err(io::Error::other("No audio server")));
        menu.tiles[2] = Tile::audio(Kind::Output, Ok(vec![]));

        for tile in [1, 2] {
            menu.tile = tile;
            assert_eq!(menu.act(Confirm), Outcome::Stay);
            assert_eq!(menu.act(Down), Outcome::Stay);
            assert_eq!(menu.act(Confirm), Outcome::Stay);
            assert_eq!(menu.cursor, None);
        }
        menu.act(Up);
        menu.act(Confirm);
        assert_eq!(
            menu.act(Confirm),
            Outcome::Run(Request::Launch("DP-2".into()))
        );
    }

    #[test]
    fn back_restores_the_tile_and_disconnect_dismisses_the_whole_menu() {
        let mut menu = menu(false);
        menu.act(Right);
        menu.act(Down);
        menu.act(Confirm);
        assert_eq!(menu.act(Cancel), Outcome::Stay);
        assert_eq!(menu.tile, 3);
        assert_eq!(menu.act(Cancel), Outcome::Dismiss);
        menu.act(Confirm);
        assert_eq!(menu.act(Disconnect), Outcome::Dismiss);
        assert_eq!(menu.act(Shortcut), Outcome::Dismiss);
    }
}
