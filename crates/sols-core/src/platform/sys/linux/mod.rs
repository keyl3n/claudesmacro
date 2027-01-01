//! Linux backend for the Sober client, which opens a Wayland window in a Wayland session and an
//! X11 window in an X11 session. The two have nothing in common, so there is a backend for each:
//! - `x11`: XTest, XInput2, RandR and `GetImage`, all through the X server.
//! - `wayland`: a Wayland client can't see or control other windows, so every part comes from
//!   somewhere else (see that module).
//!
//! `capture`, `input`, `listener` and `window` pick the backend once, by the session.

pub mod capture;
pub mod input;
mod keymap;
pub mod listener;
pub mod wayland;
pub mod window;
mod x11;

pub use super::unix::{elevate, ocr, process, single_instance};

use anyhow::{Context, Result, bail};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Is this a Wayland session? `CLAUDESMACRO_BACKEND=x11` or `=wayland` overrides the answer.
pub fn is_wayland() -> bool {
    static WAYLAND: OnceLock<bool> = OnceLock::new();
    *WAYLAND.get_or_init(|| {
        let var = |name| std::env::var(name).unwrap_or_default().to_lowercase();
        let wayland = wayland_session(&var("CLAUDESMACRO_BACKEND"), &var("WAYLAND_DISPLAY"), &var("XDG_SESSION_TYPE"));
        tracing::info!("{} session", if wayland { "Wayland" } else { "X11" });
        wayland
    })
}

fn wayland_session(forced: &str, wayland_display: &str, session_type: &str) -> bool {
    match forced {
        "x11" => false,
        "wayland" => true,
        _ => !wayland_display.is_empty() || session_type == "wayland",
    }
}

/// Is this window class (`WM_CLASS`, or a Wayland app id) Sober's?
fn is_sober_class(class: &str) -> bool {
    class.to_lowercase().contains("sober")
}

/// Is this window title Sober's? Only the bare name counts: a browser tab or a folder that merely
/// mentions Sober or Roblox has more in its title.
fn is_sober_title(title: &str) -> bool {
    let title = title.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    title.eq_ignore_ascii_case("sober") || title.eq_ignore_ascii_case("roblox")
}

/// Open a URL / deep link with its registered handler (Sober registers `roblox://`). If the
/// desktop has no working handler, the link is handed to Sober directly. The error leaves the link out: it can be the
/// private server's, and errors end up in the log.
pub fn open_url(url: &str) -> Result<()> {
    let opened = Command::new("xdg-open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).status();
    if opened.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    if !url.to_lowercase().starts_with("roblox") {
        bail!("xdg-open failed");
    }
    // `flatpak run` stays alive as long as Sober does: a thread waits for it, so the finished
    // process doesn't linger as a zombie.
    let mut child = Command::new("flatpak")
        .args(["run", crate::roblox::SOBER_APP_ID, url])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("neither xdg-open nor flatpak could open the link")?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Start Sober with a `roblox://` link. Returns how it was started.
///
/// It runs as a service of the user's systemd, as Sober's launchers do, so it doesn't inherit the
/// macro's limits: Sober given a finite `RLIMIT_RTTIME` (PipeWire sets one in programs that use it)
/// quits while it joins (vinegarhq/sober#2401, #2625). Without systemd it's started directly, and
/// without Flatpak through the handler for Roblox links.
pub fn launch_sober(url: &str) -> Result<&'static str> {
    let flatpak = find_program("flatpak");
    if let Some(flatpak) = &flatpak {
        match launch_as_service(flatpak, url) {
            Ok(()) => return Ok("systemd-run"),
            Err(e) => tracing::info!("couldn't start Sober as a service: {e:#}"),
        }
        if let Ok(mut child) = Command::new(flatpak)
            .args(["run", crate::roblox::SOBER_APP_ID, url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            // `flatpak run` lasts as long as Sober; waiting for it keeps it from lingering as a zombie.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok("flatpak run");
        }
    }
    open_url(url)?;
    Ok("the handler for Roblox links")
}

fn launch_as_service(flatpak: &std::path::Path, url: &str) -> Result<()> {
    // systemd expands `$` and `%` in a service's command line; the links the macro makes have neither.
    if !url.bytes().all(|b| b.is_ascii_alphanumeric() || b":/?&=._-".contains(&b)) {
        bail!("the link has characters systemd would change");
    }
    let systemd_run = find_program("systemd-run").context("no systemd-run")?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let unit = format!("claudesmacro-sober-{stamp}");
    let mut cmd = Command::new(systemd_run);
    cmd.args(["--user", "--collect", "--quiet"])
        .arg(format!("--unit={unit}"))
        .arg("--description=Roblox (Sober), started by ClaudesMacro");
    // The user's systemd may not know the session these say Sober should open its window in.
    for name in ["DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP"] {
        if let Some(value) = std::env::var_os(name).filter(|v| !v.is_empty()) {
            let mut arg = std::ffi::OsString::from(format!("--setenv={name}="));
            arg.push(value);
            cmd.arg(arg);
        }
    }
    let mut child = cmd
        .arg(flatpak)
        .args(["run", crate::roblox::SOBER_APP_ID, url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("couldn't run systemd-run")?;
    // systemd-run returns once the service has started.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        if let Some(status) = child.try_wait()? {
            if status.success() {
                return service_keeps_running(&unit);
            }
            let mut err = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                let _ = std::io::Read::read_to_string(&mut stderr, &mut err);
            }
            bail!("systemd-run failed ({status}): {}", err.trim().replace(url, "(the link)"));
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("systemd-run didn't return in 15 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Wait until Sober's process appears, at most 10 s. A service that stops before that (the user's
/// systemd lacks something Sober needs) is a reason to start Sober directly instead.
fn service_keeps_running(unit: &str) -> Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < deadline {
        if crate::roblox::process::roblox_running() {
            return Ok(());
        }
        let active = Command::new("systemctl")
            .args(["--user", "is-active", "--quiet", unit])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if active.is_ok_and(|s| !s.success()) && !crate::roblox::process::roblox_running() {
            bail!("the service {unit} stopped before Sober started");
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Ok(())
}

/// A program's path, found the way a shell would.
fn find_program(name: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session() {
        assert!(wayland_session("", "wayland-0", "wayland"));
        assert!(wayland_session("", "", "wayland"));
        assert!(!wayland_session("", "", "x11"));
        assert!(!wayland_session("", "", ""));
        assert!(!wayland_session("x11", "wayland-0", "wayland"));
        assert!(wayland_session("wayland", "", "x11"));
    }

    #[test]
    fn sober_window() {
        assert!(is_sober_class("sober\0Sober\0"));
        assert!(is_sober_class("org.vinegarhq.Sober"));
        assert!(!is_sober_class("firefox\0Firefox\0"));
        assert!(!is_sober_class("ClaudesMacro"));
        assert!(is_sober_title("Sober"));
        assert!(is_sober_title("Roblox\0"));
        assert!(!is_sober_title("Sober - Mozilla Firefox"));
        assert!(!is_sober_title("ClaudesMacro"));
    }
}
