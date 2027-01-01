//! GNOME Shell. It tells programs nothing about other windows, so the macro brings an extension
//! (`assets/gnome-extension`) that answers its questions over D-Bus.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use zbus::blocking::Proxy;
use zbus::zvariant::{DynamicType, OwnedValue, Type};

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

#[derive(Clone, Debug, PartialEq)]
pub enum Extension {
    Missing,
    /// The shell couldn't start it, with its reason.
    Broken(String),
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

/// The running shell's major version.
fn shell_version() -> Option<u32> {
    let shell = Proxy::new(bus()?, "org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell").ok()?;
    shell.get_property::<String>("ShellVersion").ok()?.split('.').next()?.parse().ok()
}

/// The extension's files for this shell. GNOME doesn't start an extension that doesn't name its version, and a new one
/// comes out every 6 months, so the running one is added to the list.
fn files(shell: Option<u32>) -> Vec<(&'static str, String)> {
    let mut files: Vec<_> = FILES.iter().map(|(name, text)| (*name, text.to_string())).collect();
    let mut metadata: serde_json::Value = serde_json::from_str(FILES[0].1).expect("the extension's metadata");
    if let (Some(shell), Some(versions)) = (shell, metadata["shell-version"].as_array_mut()) {
        let listed = |v: &serde_json::Value| v.as_str().and_then(|v| v.parse::<u32>().ok());
        if versions.iter().filter_map(listed).all(|v| v < shell) {
            versions.push(shell.to_string().into());
            files[0].1 = metadata.to_string();
        }
    }
    files
}

/// Why the shell couldn't start the extension, if it tried.
fn failure() -> Option<String> {
    const ERROR: f64 = 3.0;
    let shell = Proxy::new(bus()?, "org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell.Extensions").ok()?;
    let info: HashMap<String, OwnedValue> = shell.call("GetExtensionInfo", &(UUID,)).ok()?;
    let state = info.get("state").and_then(|v| f64::try_from(v).ok())?;
    let why = info.get("error").and_then(|v| <&str>::try_from(v).ok()).unwrap_or_default();
    (state == ERROR).then(|| why.to_string())
}

/// The extension was installed since the macro started.
static INSTALLED: AtomicBool = AtomicBool::new(false);

pub fn extension() -> Extension {
    if call::<_, String>("Windows", &()).is_ok() {
        return Extension::Running;
    }
    let is_there =
        |(name, text): &(&str, String)| std::fs::read_to_string(folder().join(name)).is_ok_and(|t| t == *text);
    if !files(shell_version()).iter().all(is_there) {
        return Extension::Missing;
    }
    // What the shell says is about the files it started with.
    let outdated = INSTALLED.load(Ordering::Relaxed);
    failure().filter(|_| !outdated).map_or(Extension::NeedsLogin, Extension::Broken)
}

/// Copy the extension to where GNOME looks for it, and have it switched on from the next login.
pub fn install_extension() -> Result<(), String> {
    let folder = folder();
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    for (name, text) in files(shell_version()) {
        std::fs::write(folder.join(name), text).map_err(|e| format!("{name}: {e}"))?;
    }
    INSTALLED.store(true, Ordering::Relaxed);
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

    /// An extension that doesn't name the running version isn't started.
    #[test]
    fn a_newer_shell_is_added_to_the_versions() {
        let versions = |shell| -> Vec<String> {
            let metadata: serde_json::Value = serde_json::from_str(&files(shell)[0].1).unwrap();
            assert_eq!(metadata["uuid"], UUID);
            serde_json::from_value(metadata["shell-version"].clone()).unwrap()
        };
        let known = versions(None);
        let newest: u32 = known.last().unwrap().parse().unwrap();
        // Unchanged, or everybody would have to install it again.
        assert_eq!(files(Some(newest))[0].1, FILES[0].1);
        // Too old for the extension's code.
        assert_eq!(files(Some(44))[0].1, FILES[0].1);
        assert_eq!(versions(Some(newest + 2)), [known, vec![(newest + 2).to_string()]].concat());
    }

    /// Run it twice, and start the shell again in between.
    #[test]
    #[ignore = "needs GNOME Shell, and installs the extension"]
    fn the_extension_runs() {
        eprintln!("GNOME {:?}, {:?}", shell_version(), extension());
        if extension() == Extension::Missing {
            install_extension().unwrap();
            assert_eq!(extension(), Extension::NeedsLogin);
            panic!("It's installed now. Start the shell again, then this test.");
        }
        assert_eq!(extension(), Extension::Running);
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
