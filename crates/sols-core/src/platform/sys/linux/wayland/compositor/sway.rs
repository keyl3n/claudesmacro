//! sway (and its relatives), through its IPC socket: a header with the length and kind of the
//! message, then JSON.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::{Compositor, Win};
use crate::platform::sys::wayland::geometry::Area;

const RUN_COMMAND: u32 = 0;
const GET_TREE: u32 = 4;

pub struct Sway {
    socket: PathBuf,
}

impl Sway {
    pub fn from_env() -> Option<Sway> {
        let socket = PathBuf::from(std::env::var_os("SWAYSOCK")?);
        socket.exists().then_some(Sway { socket })
    }

    fn ask(&self, kind: u32, text: &str) -> std::io::Result<Value> {
        let mut s = UnixStream::connect(&self.socket)?;
        s.set_read_timeout(Some(Duration::from_secs(2)))?;
        s.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut message = b"i3-ipc".to_vec();
        message.extend((text.len() as u32).to_ne_bytes());
        message.extend(kind.to_ne_bytes());
        message.extend(text.as_bytes());
        s.write_all(&message)?;
        let mut header = [0u8; 14];
        s.read_exact(&mut header)?;
        let mut body = vec![0u8; u32::from_ne_bytes([header[6], header[7], header[8], header[9]]) as usize];
        s.read_exact(&mut body)?;
        Ok(serde_json::from_slice(&body)?)
    }

    fn command(&self, text: &str) -> Result<(), String> {
        let answer = self.ask(RUN_COMMAND, text).map_err(|e| e.to_string())?;
        match answer[0]["success"].as_bool() {
            Some(true) => Ok(()),
            _ => Err(answer[0]["error"].as_str().unwrap_or("sway refused the command").to_string()),
        }
    }
}

fn area(v: &Value) -> Option<Area> {
    let n = |key: &str| v[key].as_f64();
    Some(Area::new(n("x")?, n("y")?, n("width")?, n("height")?))
}

/// Windows are the tree's nodes with a process id.
fn collect(node: &Value, out: &mut Vec<Win>) {
    if node["pid"].is_u64() {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let class = match node["app_id"].as_str() {
            Some(id) => id.to_string(),
            None => text(&node["window_properties"]["class"]),
        };
        // `window_rect` is the content, relative to the container with its title bar and borders.
        let content = area(&node["rect"]).zip(area(&node["window_rect"]));
        out.push(Win {
            id: node["id"].as_u64().unwrap_or(0) as u128,
            class,
            title: text(&node["name"]),
            area: content.map(|(outer, inner)| Area::new(outer.x + inner.x, outer.y + inner.y, inner.w, inner.h)),
            fullscreen: node["fullscreen_mode"].as_u64().unwrap_or(0) > 0,
            maximized: false,
            minimized: node["visible"].as_bool() == Some(false),
            active: node["focused"].as_bool() == Some(true),
        });
    }
    for list in ["nodes", "floating_nodes"] {
        for child in node[list].as_array().into_iter().flatten() {
            collect(child, out);
        }
    }
}

impl Compositor for Sway {
    fn name(&self) -> &'static str {
        "sway"
    }

    fn windows(&self) -> Result<Vec<Win>, String> {
        let tree = self.ask(GET_TREE, "").map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        collect(&tree, &mut out);
        Ok(out)
    }

    fn activate(&self, id: u128) -> Result<(), String> {
        self.command(&format!("[con_id={id}] focus"))
    }

    /// Tiled windows already fill the space they can have.
    fn maximize(&self, _: u128) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_tree() {
        let tree = serde_json::json!({
            "id": 1, "type": "root", "nodes": [{
                "id": 2, "type": "output", "rect": {"x": 0, "y": 0, "width": 1920, "height": 1080},
                "nodes": [{
                    "id": 3, "type": "workspace",
                    "nodes": [{
                        "id": 9, "type": "con", "pid": 77, "name": "Roblox", "app_id": "org.vinegarhq.Sober",
                        "rect": {"x": 100, "y": 50, "width": 800, "height": 600},
                        "window_rect": {"x": 2, "y": 24, "width": 796, "height": 574},
                        "focused": true, "visible": true, "fullscreen_mode": 0
                    }],
                    "floating_nodes": [{
                        "id": 10, "type": "floating_con", "pid": 78, "name": "X", "app_id": null,
                        "window_properties": {"class": "xterm"}, "visible": false, "fullscreen_mode": 1,
                        "rect": {"x": 0, "y": 0, "width": 10, "height": 10},
                        "window_rect": {"x": 0, "y": 0, "width": 10, "height": 10}
                    }]
                }]
            }]
        });
        let mut wins = Vec::new();
        collect(&tree, &mut wins);
        assert_eq!(wins.len(), 2);
        assert_eq!((wins[0].id, wins[0].class.as_str()), (9, "org.vinegarhq.Sober"));
        assert_eq!(wins[0].area, Some(Area::new(102.0, 74.0, 796.0, 574.0)));
        assert!(wins[0].active && !wins[0].minimized && !wins[0].fullscreen);
        assert_eq!(wins[1].class, "xterm");
        assert!(wins[1].minimized && wins[1].fullscreen && !wins[1].active);
    }
}
