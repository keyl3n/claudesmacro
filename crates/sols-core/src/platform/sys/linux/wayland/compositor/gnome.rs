//! GNOME Shell. It tells programs nothing about other windows, so the macro brings an extension
//! (`assets/gnome-extension`) that answers its questions over D-Bus.

use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use zbus::blocking::Proxy;
use zbus::zvariant::{DynamicType, Type};

use super::{Compositor, Win};
use crate::platform::sys::wayland::bus;
use crate::platform::sys::wayland::geometry::Area;

const UUID: &str = "claudesmacro@claudesmacro";
const FILES: [(&str, &str); 2] = [
    ("metadata.json", include_str!("../../../../../../../../assets/gnome-extension/metadata.json")),
    ("extension.js", include_str!("../../../../../../../../assets/gnome-extension/extension.js")),
];

pub struct Gnome;

fn call<A, R>(method: &str, args: &A) -> Result<R, String>
where
    A: serde::Serialize + DynamicType,
    R: DeserializeOwned + Type,
{
    let conn = bus().ok_or("the session bus can't be reached")?;
    Proxy::new(conn, "org.gnome.Shell", "/org/claudesmacro/Shell", "org.claudesmacro.Shell")
        .and_then(|p| p.call(method, args))
        .map_err(|e| format!("the ClaudesMacro extension: {e}"))
}

#[derive(Deserialize)]
struct Reported {
    id: u64,
    class: String,
    title: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fullscreen: bool,
    maximized: bool,
    minimized: bool,
    active: bool,
}

fn parse(json: &str) -> Result<Vec<Win>, String> {
    let list: Vec<Reported> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let win = |w: Reported| Win {
        id: w.id as u128,
        class: w.class,
        title: w.title,
        area: Some(Area::new(w.x, w.y, w.w, w.h)),
        fullscreen: w.fullscreen,
        maximized: w.maximized,
        minimized: w.minimized,
        active: w.active,
    };
    Ok(list.into_iter().map(win).collect())
}

impl Compositor for Gnome {
    fn name(&self) -> &'static str {
        super::GNOME
    }

    fn windows(&self) -> Result<Vec<Win>, String> {
        parse(&call::<_, String>("Windows", &())?)
    }

    fn activate(&self, id: u128) -> Result<(), String> {
        call("Activate", &(id as u64,))
    }

    fn maximize(&self, id: u128) -> Result<(), String> {
        call("Maximize", &(id as u64,))
    }

    fn pointer(&self) -> Option<(f64, f64)> {
        let (x, y): (i32, i32) = call("Pointer", &()).ok()?;
        Some((x as f64, y as f64))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extension {
    Missing,
    /// Installed, but the running shell doesn't know it: it only looks for new ones when it starts.
    NeedsLogin,
    Running,
}

fn folder() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::roblox::home_dir().join(".local").join("share"));
    data.join("gnome-shell").join("extensions").join(UUID)
}

pub fn extension() -> Extension {
    if call::<_, String>("Windows", &()).is_ok() {
        return Extension::Running;
    }
    let installed =
        FILES.iter().all(|(name, text)| std::fs::read_to_string(folder().join(name)).is_ok_and(|t| t == *text));
    if installed { Extension::NeedsLogin } else { Extension::Missing }
}

/// Copy the extension to where GNOME looks for it, and have it switched on from the next login.
pub fn install_extension() -> Result<(), String> {
    let folder = folder();
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    for (name, text) in FILES {
        std::fs::write(folder.join(name), text).map_err(|e| format!("{name}: {e}"))?;
    }
    let settings = |args: &[&str]| -> Result<String, String> {
        let out = Command::new("gsettings").args(args).output().map_err(|e| format!("gsettings: {e}"))?;
        if !out.status.success() {
            return Err(format!("gsettings: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let enabled = settings(&["get", "org.gnome.shell", "enabled-extensions"])?;
    if let Some(list) = with_extension(&enabled) {
        settings(&["set", "org.gnome.shell", "enabled-extensions", &list])?;
    }
    // A switch for all extensions the user installed.
    if settings(&["get", "org.gnome.shell", "disable-user-extensions"])? == "true" {
        settings(&["set", "org.gnome.shell", "disable-user-extensions", "false"])?;
    }
    Ok(())
}

/// The list of enabled extensions (`['a', 'b']`, or `@as []` when empty) with the macro's added.
/// `None` if it's in there already.
fn with_extension(list: &str) -> Option<String> {
    let entry = format!("'{UUID}'");
    if list.contains(&entry) {
        return None;
    }
    let inner = list.trim_start_matches("@as").trim().trim_start_matches('[').trim_end_matches(']').trim();
    Some(if inner.is_empty() { format!("[{entry}]") } else { format!("[{inner}, {entry}]") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enables_the_extension() {
        assert_eq!(with_extension("@as []").unwrap(), format!("['{UUID}']"));
        assert_eq!(with_extension("['a@b', 'c@d']").unwrap(), format!("['a@b', 'c@d', '{UUID}']"));
        assert_eq!(with_extension(&format!("['a@b', '{UUID}']")), None);
        let metadata: serde_json::Value = serde_json::from_str(FILES[0].1).unwrap();
        assert_eq!(metadata["uuid"], UUID);
    }

    #[test]
    fn reads_windows() {
        let json = r#"[{"id":7,"class":"org.vinegarhq.Sober","title":"Roblox","x":0,"y":69,"w":1920,"h":1011,
                        "fullscreen":false,"maximized":true,"minimized":false,"active":true}]"#;
        let wins = parse(json).unwrap();
        assert_eq!((wins[0].id, wins[0].area), (7, Some(Area::new(0.0, 69.0, 1920.0, 1011.0))));
        assert!(wins[0].maximized && wins[0].active);
    }
}
