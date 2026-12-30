# Gamepad daemon

Press **LeftTrigger + RightTrigger + Start + Select** together on one controller
to open a quick menu on every Hyprland display. The controller that opened the
menu controls the selection on all displays.

| Tile | Action |
| --- | --- |
| Open SteamUI | Choose a display to launch Steam Big Picture fullscreen in Gamescope at its current resolution and refresh rate. Confirming the display closes existing Steam clients before launch. |
| Close SteamUI | Replaces Open SteamUI when Big Picture is running in Gamescope. Asks before closing that session. |
| Change Input Device | Choose the default microphone or other audio source. |
| Change Output Device | Choose the default playback device. |
| Put PC to Sleep | Asks before suspending the PC. |

Use the **D-pad or left stick** to navigate, **A / South** to select and
**B / East** to go back or close the menu. Both confirmations start on
**Cancel**. Move right and press **A** to proceed. The shortcut also dismisses
the menu from any screen. Arrow keys, Enter, Escape and mouse clicks work too.

The menu checks Steam and audio devices each time it opens. Audio changes use
`pactl` with PulseAudio or PipeWire's PulseAudio server. Apps configured to use
a specific device may keep using it.

The daemon runs as a systemd user service (`gamepad-daemon.service`). Steam
controls use `hyprctl`, `gamescope`, `steam`, `pgrep` and `pkill`. If installed,
`xdotool` helps detect Big Picture mode after Steam starts. Sleep uses
`systemctl suspend`.
