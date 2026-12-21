//! Hyprland, through its command socket (what `hyprctl` uses).

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::{Compositor, Win};
use crate::platform::sys::wayland::geometry::Area;

pub struct Hyprland {
    socket: PathBuf,
}

impl Hyprland {
    pub fn from_env() -> Option<Hyprland> {
        let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
        let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let socket = runtime.join("hypr").join(instance).join(".socket.sock");
        socket.exists().then_some(Hyprland { socket })
    }

    fn ask(&self, request: &str) -> std::io::Result<String> {
        let mut s = UnixStream::connect(&self.socket)?;
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        s.set_write_timeout(Some(Duration::from_secs(2)))?;
        s.write_all(request.as_bytes())?;
        let mut answer = String::new();
        s.read_to_string(&mut answer)?;
        Ok(answer)
    }

    fn json(&self, request: &str) -> Result<Value, String> {
        let answer = self.ask(request).map_err(|e| e.to_string())?;
        serde_json::from_str(&answer).map_err(|e| e.to_string())
    }

    /// Newer versions take Lua, older ones a command language of their own.
    fn dispatch(&self, lua: &str, old: &str) -> Result<(), String> {
        let mut answer = String::new();
        for command in [lua, old] {
            answer = self.ask(&format!("dispatch {command}")).map_err(|e| e.to_string())?;
            if answer.trim() == "ok" {
                return Ok(());
            }
        }
        Err(answer.trim().to_string())
    }
}

/// `active` is the address of the focused window, `shown` the ids of the visible workspaces.
fn read_clients(clients: &Value, active: &str, shown: &[i64]) -> Vec<Win> {
    let read = |c: &Value| {
        let address = c["address"].as_str()?;
        let pair = |key: &str| Some((c[key][0].as_f64()?, c[key][1].as_f64()?));
        let text = |key: &str| c[key].as_str().unwrap_or_default().to_string();
        // 1 = maximized, 2 = fullscreen; older versions had true and false.
        let mode = c["fullscreen"].as_i64().unwrap_or(if c["fullscreen"] == true { 2 } else { 0 });
        let workspace = c["workspace"]["id"].as_i64();
        Some(Win {
            id: u128::from_str_radix(address.trim_start_matches("0x"), 16).ok()?,
            class: text("class"),
            title: text("title"),
            area: pair("at").zip(pair("size")).map(|((x, y), (w, h))| Area::new(x, y, w, h)),
            fullscreen: mode & 2 != 0,
            maximized: mode & 1 != 0,
            minimized: c["hidden"] == true || workspace.is_some_and(|w| !shown.contains(&w)),
            active: address == active,
        })
    };
    clients.as_array().into_iter().flatten().filter(|c| c["mapped"] != false).filter_map(read).collect()
}

impl Compositor for Hyprland {
    fn name(&self) -> &'static str {
        "Hyprland"
    }

    fn windows(&self) -> Result<Vec<Win>, String> {
        let clients = self.json("j/clients")?;
        let active = self.json("j/activewindow")?;
        let monitors = self.json("j/monitors")?;
        let shown: Vec<i64> = monitors
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|m| [m["activeWorkspace"]["id"].as_i64(), m["specialWorkspace"]["id"].as_i64()])
            .flatten()
            .collect();
        Ok(read_clients(&clients, active["address"].as_str().unwrap_or_default(), &shown))
    }

    fn activate(&self, id: u128) -> Result<(), String> {
        self.dispatch(
            &format!("hl.dsp.focus({{ window = \"address:0x{id:x}\" }})"),
            &format!("focuswindow address:0x{id:x}"),
        )
    }

    /// Tiled windows already fill the space they can have, and the macro only works with a window
    /// where the user left it.
    fn maximize(&self, _: u128) -> Result<(), String> {
        Ok(())
    }

    fn pointer(&self) -> Option<(f64, f64)> {
        let at = self.json("j/cursorpos").ok()?;
        Some((at["x"].as_f64()?, at["y"].as_f64()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_clients() {
        let clients = serde_json::json!([
            {"address": "0x55d1", "mapped": true, "hidden": false, "at": [22, 60], "size": [1876, 998],
             "workspace": {"id": 1}, "class": "org.vinegarhq.Sober", "title": "Roblox", "fullscreen": 0},
            {"address": "0x55d2", "mapped": true, "hidden": false, "at": [0, 0], "size": [1920, 1080],
             "workspace": {"id": 2}, "class": "foot", "title": "foot", "fullscreen": 2},
            {"address": "0x55d3", "mapped": false, "at": [0, 0], "size": [1, 1], "class": "", "title": ""}
        ]);
        let wins = read_clients(&clients, "0x55d1", &[1]);
        assert_eq!(wins.len(), 2);
        assert_eq!((wins[0].id, wins[0].area), (0x55d1, Some(Area::new(22.0, 60.0, 1876.0, 998.0))));
        assert!(wins[0].active && !wins[0].minimized && !wins[0].fullscreen);
        assert!(!wins[1].active && wins[1].minimized && wins[1].fullscreen);
    }
}
