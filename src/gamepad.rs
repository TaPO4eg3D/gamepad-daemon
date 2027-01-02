mod grab;

use async_channel::Sender;
use gilrs::{Axis, Button, Event, EventType, Gilrs, LinuxGamepadExt};
use std::collections::HashSet;
use std::io;
use std::os::fd::OwnedFd;

const SHORTCUT: [Button; 4] = [
    Button::LeftTrigger,
    Button::RightTrigger,
    Button::Start,
    Button::Select,
];

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Action {
    Shortcut,
    Left,
    Right,
    Up,
    Down,
    Confirm,
    Cancel,
    Disconnect,
}

#[derive(Default)]
struct Controls {
    shortcut: HashSet<usize>,
    stick: HashSet<usize>,
}

impl Controls {
    fn shortcut(&mut self, id: usize, held: usize) -> Option<Action> {
        // Other clients saw the presses. Let them see every release before
        // taking exclusive access so the chord doesn't stay held in a game.
        if held == SHORTCUT.len() {
            self.shortcut.insert(id);
        }
        (held == 0 && self.shortcut.remove(&id)).then_some(Action::Shortcut)
    }

    fn button(button: Button) -> Option<Action> {
        match button {
            Button::DPadLeft => Some(Action::Left),
            Button::DPadRight => Some(Action::Right),
            Button::DPadUp => Some(Action::Up),
            Button::DPadDown => Some(Action::Down),
            Button::South => Some(Action::Confirm),
            Button::East => Some(Action::Cancel),
            _ => None,
        }
    }

    fn stick(&mut self, id: usize, x: f32, y: f32) -> Option<Action> {
        // Require a return to center between steps, including diagonal movements.
        let magnitude = x.abs().max(y.abs());
        if magnitude < 0.35 {
            self.stick.remove(&id);
        }
        if magnitude < 0.65 || !self.stick.insert(id) {
            return None;
        }
        Some(if x.abs() > y.abs() {
            if x < 0.0 { Action::Left } else { Action::Right }
        } else if y > 0.0 {
            Action::Up
        } else {
            Action::Down
        })
    }
}

pub struct Input {
    pub pad: usize,
    pub action: Action,
    reader: Option<io::Result<OwnedFd>>,
}

impl Input {
    pub fn grab(self) -> Option<grab::Grab> {
        self.reader?
            .and_then(grab::Grab::acquire)
            .inspect_err(|err| eprintln!("Cannot grab gamepad {}: {err}", self.pad))
            .ok()
    }
}

pub fn listen(sender: Sender<Input>) -> Result<(), Box<dyn std::error::Error>> {
    let mut gilrs = Gilrs::new()?;
    let mut controls = Controls::default();

    for (_id, gamepad) in gilrs.gamepads() {
        println!("{} is {:?}", gamepad.name(), gamepad.power_info());
    }

    loop {
        let Some(Event { id, event, .. }) = gilrs.next_event_blocking(None) else {
            continue;
        };

        let pad = gilrs.gamepad(id);
        let id = usize::from(id);
        let action = match event {
            EventType::Disconnected => {
                controls.shortcut.remove(&id);
                controls.stick.remove(&id);
                Some(Action::Disconnect)
            }
            EventType::ButtonPressed(button, _) | EventType::ButtonReleased(button, _)
                if SHORTCUT.contains(&button) =>
            {
                let held = SHORTCUT.iter().filter(|&&b| pad.is_pressed(b)).count();
                controls.shortcut(id, held)
            }
            EventType::ButtonPressed(button, _) => Controls::button(button),
            EventType::AxisChanged(Axis::LeftStickX | Axis::LeftStickY, ..) => {
                controls.stick(id, pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY))
            }
            _ => None,
        };
        if let Some(action) = action {
            let reader = (action == Action::Shortcut).then(|| grab::reader(pad.devpath()));
            if sender
                .send_blocking(Input {
                    pad: id,
                    action,
                    reader,
                })
                .is_err()
            {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_waits_for_all_releases_on_the_same_pad() {
        let mut controls = Controls::default();
        assert_eq!(controls.shortcut(1, 3), None);
        assert_eq!(controls.shortcut(1, 0), None);
        assert_eq!(controls.shortcut(1, 4), None);
        assert_eq!(controls.shortcut(2, 0), None);
        assert_eq!(controls.shortcut(1, 1), None);
        assert_eq!(controls.shortcut(1, 4), None);
        assert_eq!(controls.shortcut(1, 0), Some(Action::Shortcut));
        assert_eq!(controls.shortcut(1, 0), None);
    }

    #[test]
    fn stick_moves_once_per_deflection_and_per_controller() {
        let mut controls = Controls::default();
        assert_eq!(controls.stick(1, 0.0, 0.9), Some(Action::Up));
        assert_eq!(controls.stick(1, 0.8, 0.7), None);
        assert_eq!(controls.stick(2, 0.8, 0.1), Some(Action::Right));
        assert_eq!(controls.stick(1, 0.2, 0.0), None);
        assert_eq!(controls.stick(1, 0.0, -0.9), Some(Action::Down));
    }
}
