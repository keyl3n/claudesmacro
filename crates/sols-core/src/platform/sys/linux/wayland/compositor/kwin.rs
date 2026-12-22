//! KDE's KWin. Any program may give it a script to run, and scripts see all windows: one that keeps
//! running reports the windows that could be Sober's over D-Bus whenever something about them
//! changes, and short ones do the rest.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::Mutex;
use serde::Deserialize;
use zbus::blocking::{Connection, Proxy};

use super::{Compositor, Win};
use crate::platform::sys::wayland::bus;
use crate::platform::sys::wayland::geometry::Area;

const SERVICE: &str = "org.kde.KWin";
const SCRIPTING: &str = "org.kde.kwin.Scripting";
/// Where KWin's scripts reach the macro.
const PATH: &str = "/org/claudesmacro/KWin";
const INTERFACE: &str = "org.claudesmacro.KWin";
const WATCHER: &str = "claudesmacro-windows";

/// Shared by all scripts. Plasma 5 has other names for some things.
const COMMON: &str = r#"
const all = () => workspace.windowList ? workspace.windowList() : workspace.clientList();
const active = () => workspace.windowList ? workspace.activeWindow : workspace.activeClient;
const ids = w => String(w.internalId);
function isSober(w) {
    const names = [w.resourceClass, w.resourceName, w.desktopFileName].map(n => String(n || "").toLowerCase());
    return names.some(n => n.includes("sober")) || /^\s*(sober|roblox)\s*$/i.test(w.caption);
}
"#;

const WATCH: &str = r#"
function report() {
    const front = active();
    const list = all().filter(isSober).map(w => {
        const g = w.clientGeometry;
        return {
            id: ids(w), class: String(w.resourceClass || ""), title: String(w.caption || ""),
            x: g.x, y: g.y, w: g.width, h: g.height,
            fullscreen: w.fullScreen, minimized: w.minimized, active: w === front,
            // 3 = in both directions. Plasma 5 doesn't tell; the size does.
            maximized: w.maximizeMode === 3,
        };
    });
    callDBus(SERVICE, PATH, INTERFACE, "Windows", JSON.stringify(list));
}
const watched = {};
function watch(w) {
    if (watched[ids(w)]) return;
    watched[ids(w)] = true;
    for (const name of ["clientGeometryChanged", "frameGeometryChanged", "fullScreenChanged", "minimizedChanged",
                        "maximizedChanged", "captionChanged", "windowClassChanged"]) {
        if (w[name]) w[name].connect(() => { if (isSober(w)) report(); });
    }
}
all().forEach(watch);
(workspace.windowAdded || workspace.clientAdded).connect(w => { watch(w); report(); });
(workspace.windowRemoved || workspace.clientRemoved).connect(w => { delete watched[ids(w)]; report(); });
(workspace.windowActivated || workspace.clientActivated).connect(report);
report();
"#;

#[derive(Deserialize)]
struct Reported {
    id: String,
    class: String,
    title: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    fullscreen: bool,
    minimized: bool,
    maximized: bool,
    active: bool,
}

fn parse(json: &str) -> Result<Vec<Win>, String> {
    let list: Vec<Reported> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    Ok(list
        .into_iter()
        .filter_map(|w| {
            Some(Win {
                id: parse_uuid(&w.id)?,
                class: w.class,
                title: w.title,
                area: Some(Area::new(w.x, w.y, w.w, w.h)),
                fullscreen: w.fullscreen,
                maximized: w.maximized,
                minimized: w.minimized,
                active: w.active,
            })
        })
        .collect())
}

/// "{01234567-89ab-...}" as a number, and back.
fn parse_uuid(s: &str) -> Option<u128> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    (hex.len() == 32).then(|| u128::from_str_radix(&hex, 16).ok())?
}

fn format_uuid(id: u128) -> String {
    let h = format!("{id:032x}");
    format!("{{{}-{}-{}-{}-{}}}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// The D-Bus object the scripts call.
struct ScriptCalls {
    windows: Sender<String>,
    pointer: Sender<(f64, f64)>,
}

#[zbus::interface(name = "org.claudesmacro.KWin")]
impl ScriptCalls {
    fn windows(&self, json: String) {
        let _ = self.windows.send(json);
    }

    fn pointer(&self, json: String) {
        if let Ok(at) = serde_json::from_str(&json) {
            let _ = self.pointer.try_send(at);
        }
    }
}

struct Link {
    conn: &'static Connection,
    /// Reports of the watching script, oldest first.
    reports: Receiver<String>,
    pointer: Receiver<(f64, f64)>,
    windows: Vec<Win>,
    /// When it was last checked that the script still runs (KWin can restart).
    checked: Instant,
}

#[derive(Default)]
pub struct KWin {
    link: Mutex<Option<Link>>,
}

fn dbus(e: zbus::Error) -> String {
    format!("KWin: {e}")
}

/// Give KWin a script and start it. Returns its name.
fn run_script(conn: &Connection, name: &str, code: &str) -> Result<(), String> {
    let me = conn.unique_name().map(|n| n.to_string()).unwrap_or_default();
    let head = format!("const SERVICE = \"{me}\", PATH = \"{PATH}\", INTERFACE = \"{INTERFACE}\";\n");
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, Into::into);
    let file = dir.join(format!("{name}-{}.js", std::process::id()));
    let _ = std::fs::remove_file(&file);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)
        .and_then(|mut f| f.write_all(format!("{head}{COMMON}{code}").as_bytes()))
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let result = (|| {
        let scripting = Proxy::new(conn, SERVICE, "/Scripting", SCRIPTING).map_err(dbus)?;
        let id: i32 = scripting.call("loadScript", &(file.to_string_lossy().as_ref(), name)).map_err(dbus)?;
        if id < 0 {
            return Err(format!("KWin already runs a script called {name}"));
        }
        // Plasma 6, then Plasma 5.
        let mut last = String::new();
        for path in [format!("/Scripting/Script{id}"), format!("/{id}")] {
            let run = Proxy::new(conn, SERVICE, path, "org.kde.kwin.Script").and_then(|p| p.call("run", &()));
            match run {
                Ok(()) => return Ok(()),
                Err(e) => last = dbus(e),
            }
        }
        Err(last)
    })();
    let _ = std::fs::remove_file(&file);
    result
}

fn unload(conn: &Connection, name: &str) {
    let _ =
        Proxy::new(conn, SERVICE, "/Scripting", SCRIPTING).and_then(|p| p.call::<_, _, bool>("unloadScript", &(name,)));
}

/// Run a script that is done right away.
fn run_once(conn: &Connection, code: &str) -> Result<(), String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = format!("claudesmacro-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let result = run_script(conn, &name, code);
    unload(conn, &name);
    result
}

/// A new mouse gets the user's mouse settings. Set those of the macro's devices to neutral ones: KWin
/// has an object for each device, and remembers the settings under the device's name.
fn neutral_settings(conn: &Connection, prefix: &str) -> zbus::Result<bool> {
    const DEVICES: &str = "/org/kde/KWin/InputDevice";
    let proxy = |path: String, interface: &'static str| {
        zbus::blocking::proxy::Builder::<Proxy>::new(conn)
            .destination(SERVICE)?
            .path(path)?
            .interface(interface)?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
    };
    let names: Vec<String> =
        proxy(DEVICES.into(), "org.kde.KWin.InputDeviceManager")?.get_property("devicesSysNames")?;
    let mut flat = false;
    for name in names {
        let device = proxy(format!("{DEVICES}/{name}"), "org.kde.KWin.InputDevice")?;
        if !device.get_property::<String>("name").is_ok_and(|n| n.starts_with(prefix)) {
            continue;
        }
        // A device without a setting ignores it.
        let _ = device.set_property("pointerAccelerationProfileFlat", true);
        let _ = device.set_property("pointerAcceleration", 0.0);
        let _ = device.set_property("naturalScroll", false);
        let _ = device.set_property("leftHanded", false);
        let _ = device.set_property("scrollFactor", 1.0);
        flat |= device.get_property("pointerAccelerationProfileFlat").unwrap_or(false);
    }
    Ok(flat)
}

fn start_watching(conn: &Connection) -> Result<(), String> {
    // One left behind by a copy of the macro that crashed reports to nobody.
    unload(conn, WATCHER);
    run_script(conn, WATCHER, WATCH)
}

impl Link {
    fn open() -> Result<Link, String> {
        let conn = bus().ok_or("the session bus can't be reached")?;
        let (windows, reports) = crossbeam_channel::unbounded();
        let (pointer_tx, pointer) = bounded(1);
        conn.object_server().at(PATH, ScriptCalls { windows, pointer: pointer_tx }).map_err(dbus)?;
        start_watching(conn)?;
        let mut link = Link { conn, reports, pointer, windows: Vec::new(), checked: Instant::now() };
        // The first report comes right after the start.
        if let Ok(json) = link.reports.recv_timeout(Duration::from_secs(1)) {
            link.windows = parse(&json)?;
        }
        Ok(link)
    }

    fn windows(&mut self) -> Result<Vec<Win>, String> {
        if self.checked.elapsed() >= Duration::from_secs(5) {
            self.checked = Instant::now();
            let running: bool = Proxy::new(self.conn, SERVICE, "/Scripting", SCRIPTING)
                .and_then(|p| p.call("isScriptLoaded", &(WATCHER,)))
                .map_err(dbus)?;
            if !running {
                start_watching(self.conn)?;
            }
        }
        if let Some(json) = self.reports.try_iter().last() {
            self.windows = parse(&json)?;
        }
        Ok(self.windows.clone())
    }
}

impl KWin {
    fn with_link<T>(&self, f: impl FnOnce(&mut Link) -> Result<T, String>) -> Result<T, String> {
        let mut link = self.link.lock();
        if link.is_none() {
            *link = Some(Link::open()?);
        }
        f(link.as_mut().expect("opened above"))
    }

    fn on_window(&self, id: u128, code: &str) -> Result<(), String> {
        let find = format!("const w = all().find(w => ids(w) === \"{}\");\n", format_uuid(id));
        self.with_link(|l| run_once(l.conn, &format!("{find}if (w) {{ {code} }}")))
    }
}

impl Compositor for KWin {
    fn name(&self) -> &'static str {
        "KWin"
    }

    fn windows(&self) -> Result<Vec<Win>, String> {
        self.with_link(Link::windows)
    }

    fn activate(&self, id: u128) -> Result<(), String> {
        self.on_window(
            id,
            "w.minimized = false; if (workspace.windowList) workspace.activeWindow = w; else workspace.activeClient = w;",
        )
    }

    fn maximize(&self, id: u128) -> Result<(), String> {
        self.on_window(id, "w.setMaximize(true, true);")
    }

    fn pointer(&self) -> Option<(f64, f64)> {
        self.with_link(|l| {
            while l.pointer.try_recv().is_ok() {}
            run_once(
                l.conn,
                "const p = workspace.cursorPos; callDBus(SERVICE, PATH, INTERFACE, \"Pointer\", JSON.stringify([p.x, p.y]));",
            )?;
            l.pointer.recv_timeout(Duration::from_millis(500)).map_err(|e| e.to_string())
        })
        .ok()
    }

    fn prepare_mouse(&self, prefix: &str) {
        let Some(conn) = bus() else { return };
        match neutral_settings(conn, prefix) {
            Ok(true) => tracing::info!("KWin: turned off acceleration for the macro's own mouse"),
            Ok(false) => tracing::warn!("KWin: the macro's mouse isn't in its list of devices"),
            Err(e) => tracing::warn!("KWin: the settings of the macro's mouse: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "changes the settings of the macro's mouse; needs KWin with a virtual mouse of the macro"]
    fn mouse_gets_neutral_settings() {
        assert_eq!(neutral_settings(bus().unwrap(), "ClaudesMacro virtual"), Ok(true));
    }

    #[test]
    fn reads_reports() {
        let id = "{0a1b2c3d-0000-4000-8000-00000000ffff}";
        let json = format!(
            r#"[{{"id":"{id}","class":"org.vinegarhq.Sober","title":"Roblox","x":0,"y":28.5,"w":1536,"h":835.5,
                 "fullscreen":false,"minimized":false,"maximized":true,"active":true}}]"#
        );
        let wins = parse(&json).unwrap();
        assert_eq!(wins[0].area, Some(Area::new(0.0, 28.5, 1536.0, 835.5)));
        assert!(wins[0].maximized && wins[0].active);
        assert_eq!(format_uuid(wins[0].id), id);
        assert_eq!(parse("[]"), Ok(Vec::new()));
        assert!(parse("nope").is_err());
        assert_eq!(parse_uuid("{1234}"), None);
    }
}
