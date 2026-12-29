use serde::Deserialize;
use std::io;
use std::process::Command;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub name: String,
    #[serde(default)]
    pub model: String,
    pub width: u32,
    pub height: u32,
    refresh_rate: f64,
    pub x: i32,
    pub y: i32,
    pub focused: bool,
    #[serde(default)]
    transform: u8,
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    mirror_of: String,
}

impl Monitor {
    pub fn hz(&self) -> u32 {
        // Gamescope's nested refresh argument takes integer Hz.
        self.refresh_rate.round() as u32
    }

    fn launch_rule(&self) -> String {
        let (w, h, hz) = (self.width, self.height, self.hz());
        // Nested Wayland placement belongs to Hyprland. Only this launch gets the rule.
        let output = serde_json::to_string(&self.name).unwrap();
        format!(
            "hl.dsp.exec_cmd(\"gamescope -f -e -W {w} -H {h} -w {w} -h {h} -r {hz} \
             -- steam -gamepadui -steamos3\", {{ monitor = {output}, fullscreen = true }})"
        )
    }

    pub fn launch(&self) -> io::Result<()> {
        let reply = hyprctl(&["dispatch", &self.launch_rule()])?;
        if reply.trim() != "ok" {
            return Err(io::Error::other(format!(
                "Hyprland rejected launch: {reply}"
            )));
        }
        Ok(())
    }
}

fn hyprctl(args: &[&str]) -> io::Result<String> {
    let output = Command::new("hyprctl")
        .args(args)
        .output()
        .map_err(|err| io::Error::new(err.kind(), format!("could not run hyprctl: {err}")))?;
    let reply = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "hyprctl failed: {reply}{}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(reply.into_owned())
}

pub fn monitors() -> io::Result<Vec<Monitor>> {
    parse_monitors(&hyprctl(&["-j", "monitors"])?)
}

fn parse_monitors(json: &str) -> io::Result<Vec<Monitor>> {
    let mut monitors: Vec<Monitor> = serde_json::from_str(json)?;
    monitors.retain(|m| {
        !m.disabled
            && matches!(m.mirror_of.as_str(), "" | "none")
            && !m.name.is_empty()
            && m.width > 0
            && m.height > 0
            && m.hz() > 0
    });
    if monitors.is_empty() {
        return Err(io::Error::other("Hyprland has no selectable displays"));
    }
    for m in &mut monitors {
        // Hyprland reports the physical mode before rotation, independent of UI scale.
        if m.transform % 2 == 1 {
            std::mem::swap(&mut m.width, &mut m.height);
        }
    }
    monitors.sort_by_key(|m| (m.x, m.y));
    Ok(monitors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_active_physical_modes_in_desktop_order() {
        let displays = parse_monitors(r#"[
            {"name":"DP-1","x":0,"y":0,"width":3440,"height":1440,"scale":1.5,"refreshRate":164.999,"focused":true,"mirrorOf":"none"},
            {"name":"HDMI-A-1","x":-1080,"y":0,"width":1920,"height":1080,"transform":1,"refreshRate":59.94,"focused":false},
            {"name":"DP-2","x":0,"y":0,"width":1920,"height":1080,"refreshRate":60,"focused":false,"mirrorOf":"DP-1"}
        ]"#).unwrap();
        assert_eq!(displays.len(), 2);
        assert_eq!(displays[0].name, "HDMI-A-1");
        assert_eq!(
            (displays[0].width, displays[0].height, displays[0].hz()),
            (1080, 1920, 60)
        );
        let rule = displays[1].launch_rule();
        assert!(
            rule.contains("-W 3440 -H 1440 -w 3440 -h 1440 -r 165 -- steam -gamepadui -steamos3")
        );
        assert!(rule.contains("monitor = \"DP-1\""));
    }

    #[test]
    fn rejects_an_empty_or_invalid_response() {
        assert!(parse_monitors("[]").is_err());
        assert!(parse_monitors("not connected").is_err());
    }
}
