//! Asking for a monitor through the desktop's "share your screen" dialog
//! (`org.freedesktop.portal.ScreenCast`), which every Wayland desktop has.
//!
//! The answer comes with a token that brings the same monitor back without the dialog next time.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::time::Duration;

use futures_lite::{StreamExt, future};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::geometry::Area;

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SCREENCAST: &str = "org.freedesktop.portal.ScreenCast";

const SOURCE_MONITOR: u32 = 1;
const CURSOR_HIDDEN: u32 = 1;
const CURSOR_EMBEDDED: u32 = 2;
/// Remember the permission until the user takes it back.
const PERSIST: u32 = 2;

/// How long the desktop may take to answer.
const ANSWER: Duration = Duration::from_secs(30);
/// The same while its dialog may be waiting for the user. Most desktops show it at "Start", wlroots' portal at
/// "SelectSources".
const DIALOG: Duration = Duration::from_secs(3 * 60);

/// A monitor the user shared.
pub struct Share {
    pub node: u32,
    /// Where it is in the layout, if the desktop says so.
    pub area: Option<Area>,
    /// For the next time. Each token works once.
    pub token: Option<String>,
    session: OwnedObjectPath,
}

#[derive(Debug, PartialEq)]
pub enum PortalError {
    /// The user closed the dialog.
    Dismissed,
    /// The desktop has no portal that can share a screen.
    Missing,
    /// Nobody answered the dialog, or the portal died while it was open.
    NoAnswer,
    Failed(String),
}

impl From<zbus::Error> for PortalError {
    fn from(e: zbus::Error) -> Self {
        const MISSING: [&str; 4] = ["ServiceUnknown", "UnknownObject", "UnknownInterface", "UnknownMethod"];
        if let zbus::Error::MethodError(name, ..) = &e
            && MISSING.iter().any(|m| name.ends_with(m))
        {
            return PortalError::Missing;
        }
        PortalError::Failed(e.to_string())
    }
}

type Options<'a> = HashMap<&'a str, Value<'a>>;
type Results = HashMap<String, OwnedValue>;

/// A name for a request or session, unique within this connection.
fn new_token() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!("claudesmacro{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Call a portal method that answers later, through a "Response" signal.
fn request<'a>(
    proxy: &Proxy,
    limit: Duration,
    mut options: Options<'a>,
    call: impl FnOnce(Options<'a>) -> zbus::Result<OwnedObjectPath>,
) -> Result<Results, PortalError> {
    let conn = proxy.connection();
    let sender = conn.unique_name().map(|n| n.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let token = new_token();
    // Listen before the call: the answer could be there before its reply.
    let path = format!("{PATH}/request/{sender}/{token}");
    let request = Proxy::new(conn, SERVICE, path, "org.freedesktop.portal.Request")?;
    let mut responses = async_io::block_on(request.inner().receive_signal("Response"))?;
    options.insert("handle_token", token.into());
    call(options)?;
    let response = async_io::block_on(future::or(async { Some(responses.next().await) }, async {
        async_io::Timer::after(limit).await;
        None
    }));
    let Some(response) = response else {
        // Take the dialog away.
        let _ = request.call_method("Close", &());
        return Err(PortalError::NoAnswer);
    };
    let response = response.ok_or_else(|| PortalError::Failed("the desktop portal went away".into()))?;
    let (code, results): (u32, Results) = response.body().deserialize()?;
    match code {
        0 => Ok(results),
        1 => Err(PortalError::Dismissed),
        _ => Err(PortalError::Failed("the desktop ended the request".into())),
    }
}

/// A value of a certain type from an answer.
fn get<T: TryFrom<OwnedValue>>(results: &Results, key: &str) -> Option<T> {
    T::try_from(results.get(key)?.try_clone().ok()?).ok()
}

/// Ask for a monitor. With a `token` from last time there is no dialog, unless the permission was
/// taken back or the monitor is gone.
pub fn share_screen(conn: &Connection, token: Option<&str>) -> Result<Share, PortalError> {
    let proxy = Proxy::new(conn, SERVICE, PATH, SCREENCAST)?;
    let options = Options::from([("session_handle_token", new_token().into())]);
    let answer = request(&proxy, ANSWER, options, |o| proxy.call("CreateSession", &(o,)))?;
    let session = get::<String>(&answer, "session_handle")
        .and_then(|s| OwnedObjectPath::try_from(s).ok())
        .ok_or_else(|| PortalError::Failed("the desktop portal opened no session".into()))?;
    let share = select_and_start(&proxy, &session, token);
    if share.is_err() {
        close(conn, &session);
    }
    share
}

fn select_and_start(proxy: &Proxy, session: &OwnedObjectPath, token: Option<&str>) -> Result<Share, PortalError> {
    // The pictures on the other systems have no mouse pointer in them either.
    let cursor_modes: u32 = proxy.get_property("AvailableCursorModes").unwrap_or(CURSOR_HIDDEN);
    let cursor = if cursor_modes & CURSOR_HIDDEN != 0 { CURSOR_HIDDEN } else { CURSOR_EMBEDDED };
    let mut options =
        Options::from([("types", SOURCE_MONITOR.into()), ("multiple", false.into()), ("cursor_mode", cursor.into())]);
    if proxy.get_property::<u32>("version").unwrap_or(1) >= 4 {
        options.insert("persist_mode", PERSIST.into());
        if let Some(token) = token {
            options.insert("restore_token", token.into());
        }
    }
    request(proxy, DIALOG, options, |o| proxy.call("SelectSources", &(session, o)))?;
    // No parent window: the dialog isn't tied to the macro's own.
    let answer = request(proxy, DIALOG, Options::new(), |o| proxy.call("Start", &(session, "", o)))?;

    let streams: Vec<(u32, Results)> =
        get(&answer, "streams").ok_or_else(|| PortalError::Failed("the desktop portal shared nothing".into()))?;
    let (node, properties) =
        streams.into_iter().next().ok_or_else(|| PortalError::Failed("no screen was chosen".into()))?;
    let area = match (get::<(i32, i32)>(&properties, "position"), get::<(i32, i32)>(&properties, "size")) {
        (Some((x, y)), Some((w, h))) if w > 0 && h > 0 => Some(Area::new(x as f64, y as f64, w as f64, h as f64)),
        _ => None,
    };
    Ok(Share { node, area, token: get(&answer, "restore_token"), session: session.clone() })
}

fn close(conn: &Connection, session: &ObjectPath) {
    let _ = conn.call_method(Some(SERVICE), session, Some("org.freedesktop.portal.Session"), "Close", &());
}

impl Share {
    /// A PipeWire connection that can see the shared monitor.
    pub fn pipewire(&self, conn: &Connection) -> Result<OwnedFd, PortalError> {
        let proxy = Proxy::new(conn, SERVICE, PATH, SCREENCAST)?;
        let fd: zbus::zvariant::OwnedFd = proxy.call("OpenPipeWireRemote", &(&self.session, Options::new()))?;
        Ok(fd.into())
    }

    /// Stop sharing.
    pub fn close(&self, conn: &Connection) {
        close(conn, &self.session);
    }
}
