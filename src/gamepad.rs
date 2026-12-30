use async_channel::Sender;
use gilrs::{Axis, Button, Event, EventType, Gilrs};
use std::collections::HashSet;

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
    fn button(&mut self, id: usize, button: Button, held: bool) -> Option<Action> {
        if held && self.shortcut.insert(id) {
            return Some(Action::Shortcut);
        }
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

pub type Input = (usize, Action);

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
            EventType::ButtonReleased(button, _) if SHORTCUT.contains(&button) => {
                controls.shortcut.remove(&id);
                None
            }
            EventType::ButtonPressed(button, _) => {
                controls.button(id, button, SHORTCUT.into_iter().all(|b| pad.is_pressed(b)))
            }
            EventType::AxisChanged(Axis::LeftStickX | Axis::LeftStickY, ..) => {
                controls.stick(id, pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY))
            }
            _ => None,
        };
        if let Some(action) = action
            && sender.send_blocking((id, action)).is_err()
        {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
