use crate::hyprland;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::process::{Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};
use std::{fs, io};

const STEAM_PROCESSES: &str = r"steam|steam\.sh|steamwebhelper";
const LIVE_STATES: &str = "R,S,D,T,t"; // Exclude zombies awaiting collection.

fn matched(program: &str, status: ExitStatus) -> io::Result<bool> {
    match status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(io::Error::other(format!("{program} failed: {status}"))),
    }
}

// Steam can switch UI after launch. Query the nested X display when xdotool is available.
fn big_picture_window(display: &[u8]) -> Option<bool> {
    let output = Command::new("xdotool")
        .env("DISPLAY", OsStr::from_bytes(display))
        .args(["search", "--onlyvisible", "--class", "^steam$"])
        .args(["getwindowname", "%@"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let titles = String::from_utf8_lossy(&output.stdout);
    if titles.to_ascii_lowercase().contains("big picture") {
        Some(true)
    } else if titles.lines().any(|title| title == "Steam") {
        Some(false)
    } else {
        None
    }
}

fn big_picture_session(pid: &str) -> io::Result<Option<OsString>> {
    let environ = fs::read(format!("/proc/{pid}/environ"))?;
    let mut vars = environ.split(|&b| b == 0);
    // Gamescope exports a distinct socket name to the client and its helpers.
    let Some(session) = vars.clone().find(|v| {
        v.strip_prefix(b"GAMESCOPE_WAYLAND_DISPLAY=")
            .is_some_and(|name| !name.is_empty())
    }) else {
        return Ok(None);
    };

    let window = vars
        .find_map(|v| v.strip_prefix(b"DISPLAY="))
        .and_then(big_picture_window);
    let active = if let Some(active) = window {
        active
    } else {
        let cmdline = fs::read(format!("/proc/{pid}/cmdline"))?;
        cmdline.split(|&b| b == 0).any(|arg| {
            matches!(
                arg,
                b"-gamepadui" | b"-tenfoot" | b"-bigpicture" | b"steam://open/bigpicture"
            )
        })
    };
    Ok(active.then(|| OsStr::from_bytes(session).to_owned()))
}

fn find_big_picture_session(uid: &str) -> io::Result<Option<OsString>> {
    let clients = Command::new("pgrep")
        .args(["-u", uid, "-r", LIVE_STATES, "-x", r"steam|steam\.sh"])
        .output()
        .map_err(|err| io::Error::new(err.kind(), format!("could not run pgrep: {err}")))?;
    if !matched("pgrep", clients.status)? {
        return Ok(None);
    }

    for pid in String::from_utf8_lossy(&clients.stdout).lines() {
        match big_picture_session(pid) {
            Ok(Some(session)) => return Ok(Some(session)),
            Ok(None) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(None)
}

fn stop_steam(uid: &str, session: Option<&OsStr>) -> io::Result<()> {
    let pkill = |signal: &str, pattern: &str| {
        let mut command = Command::new("pkill");
        command.args([signal, "-u", uid, "-r", LIVE_STATES, "-x"]);
        // On close, leave Steam clients on other displays alone.
        if let Some(session) = session {
            command.arg("--env").arg(session);
        }
        let status = command
            .arg(pattern)
            .status()
            .map_err(|err| io::Error::new(err.kind(), format!("could not run pkill: {err}")))?;
        matched("pkill", status)
    };

    // Give the client time to shut down its helpers before forcing any stragglers out.
    for (signal, pattern, seconds) in [("-TERM", "steam", 5), ("-KILL", STEAM_PROCESSES, 2)] {
        pkill(signal, pattern)?;
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            // Signal 0 checks for matching processes without sending a signal.
            if !pkill("-0", STEAM_PROCESSES)? {
                return Ok(());
            }
            if Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "Steam is still running",
    ))
}

pub fn big_picture_running() -> io::Result<bool> {
    let uid = fs::metadata("/proc/self")?.uid().to_string();
    Ok(find_big_picture_session(&uid)?.is_some())
}

pub fn close_big_picture() -> io::Result<()> {
    let uid = fs::metadata("/proc/self")?.uid().to_string();
    if let Some(session) = find_big_picture_session(&uid)? {
        println!("Closing Steam Big Picture in Gamescope");
        stop_steam(&uid, Some(&session))?;
    }
    Ok(())
}

pub fn launch_on(name: &str) -> io::Result<()> {
    // The output could have changed modes or disappeared while the selector was open.
    let monitor = hyprland::monitors()?
        .into_iter()
        .find(|monitor| monitor.name == name)
        .ok_or_else(|| io::Error::other(format!("{name} is no longer available")))?;
    let uid = fs::metadata("/proc/self")?.uid().to_string();
    if find_big_picture_session(&uid)?.is_some() {
        return Err(io::Error::other("SteamUI is already running"));
    }
    println!("Starting Steam Big Picture on {name}");
    stop_steam(&uid, None)?;
    monitor.launch()
}
