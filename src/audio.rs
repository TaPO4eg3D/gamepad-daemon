use serde::Deserialize;
use std::io;
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Input,
    Output,
}

#[derive(Debug)]
pub struct Device {
    pub name: String,
    pub label: String,
    pub profile: String,
    pub current: bool,
}

impl Kind {
    pub fn devices(self) -> io::Result<Vec<Device>> {
        let (list, default) = match self {
            Self::Input => ("sources", "get-default-source"),
            Self::Output => ("sinks", "get-default-sink"),
        };
        let json = pactl(&["--format=json", "list", list])?;
        let current = pactl(&[default])?;
        parse_devices(&json, current.trim())
    }

    pub fn set_default(self, name: &str) -> io::Result<()> {
        let command = match self {
            Self::Input => "set-default-source",
            Self::Output => "set-default-sink",
        };
        // Use the stable node name: numeric indices can be reused after a disconnect.
        pactl(&[command, name])?;
        Ok(())
    }
}

fn pactl(args: &[&str]) -> io::Result<String> {
    let output = Command::new("pactl")
        .args(args)
        .output()
        .map_err(|e| io::Error::new(e.kind(), format!("Could not run pactl: {e}")))?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "pactl {} failed: {}",
            args[0],
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[derive(Deserialize)]
struct Node {
    name: String,
    description: String,
    #[serde(default)]
    properties: Properties,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Properties {
    #[serde(rename = "device.class")]
    class: String,
    #[serde(rename = "device.description")]
    label: String,
    #[serde(rename = "device.profile.description")]
    profile: String,
}

fn parse_devices(json: &str, current: &str) -> io::Result<Vec<Device>> {
    let nodes: Vec<Node> = serde_json::from_str(json)?;
    Ok(nodes
        .into_iter()
        // Output monitors capture playback and are not microphones.
        .filter(|n| n.properties.class != "monitor" && !n.name.ends_with(".monitor"))
        .map(|n| Device {
            current: n.name == current,
            name: n.name,
            label: if n.properties.label.is_empty() {
                n.description
            } else {
                n.properties.label
            },
            profile: n.properties.profile,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_the_default_and_excludes_playback_monitors() {
        let json = r#"[
            {"name":"headset.monitor","description":"Loopback"},
            {"name":"mix","description":"Mix","properties":{"device.class":"monitor"}},
            {"name":"webcam","description":"Camera mic"},
            {"name":"usb","description":"USB Mono","properties":{
                "device.description":"USB","device.profile.description":"Mono"}}
        ]"#;
        let devices = parse_devices(json, "usb").unwrap();
        assert_eq!(devices.len(), 2);
        assert!(!devices[0].current);
        assert_eq!(devices[0].label, "Camera mic");
        assert!(devices[1].current);
        assert_eq!(devices[1].label, "USB");
        assert_eq!(devices[1].profile, "Mono");
    }
}
