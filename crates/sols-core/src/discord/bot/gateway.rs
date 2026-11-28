//! One Discord Gateway session (API v10, JSON, no compression).
//!
//! Hello -> Identify (or Resume) -> READY, then heartbeats every `heartbeat_interval` while
//! dispatches are read. The socket is read with a short timeout so heartbeats and the stop check
//! run between reads (schannel keeps partial TLS records across timeouts, so reads can resume).
//! Each INTERACTION_CREATE is handled on its own thread so slow replies never delay heartbeats.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use super::BotCtx;

const GATEWAY_URL: &str = "wss://gateway.discord.gg";
const QUERY: &str = "/?v=10&encoding=json";

/// What is needed to resume a session after a reconnect.
#[derive(Clone, Debug)]
pub struct Resume {
    pub session_id: String,
    pub url: String,
    pub seq: Option<u64>,
    /// The bot's user name (RESUMED does not repeat it).
    pub name: String,
}

#[derive(Debug, PartialEq)]
pub enum End {
    /// The bot was turned off or its token changed.
    Stopped,
    /// Close code 4004: the token was rejected.
    AuthFailed,
    /// Do not reconnect (close codes 4010-4014).
    Fatal(String),
    /// Connection lost: reconnect (and resume while `Resume` is still set).
    Lost(String),
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

enum Read {
    Json(Value),
    Nothing,
    Closed(Option<u16>, String),
    Failed(String),
}

struct Conn {
    ws: Socket,
}

impl Conn {
    fn open(base: &str) -> Result<Conn, String> {
        let url = format!("{}{QUERY}", base.trim_end_matches('/'));
        let host_port = url
            .strip_prefix("wss://")
            .and_then(|rest| rest.split(['/', '?']).next())
            .ok_or_else(|| format!("unexpected gateway URL {base}"))?;
        let (host, port) = match host_port.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().unwrap_or(443)),
            None => (host_port, 443),
        };
        let addr = (host, port)
            .to_socket_addrs()
            .map_err(|e| format!("can't resolve {host}: {e}"))?
            .next()
            .ok_or_else(|| format!("no address for {host}"))?;
        let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| format!("connect: {e}"))?;
        // Bounds the TLS + WebSocket handshake; reads switch to short timeouts afterwards.
        let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
        let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
        let _ = tcp.set_nodelay(true);
        let (ws, _) = tungstenite::client_tls(url.as_str(), tcp).map_err(|e| format!("handshake: {e}"))?;
        Ok(Conn { ws })
    }

    fn set_read_timeout(&self, d: Duration) {
        let tcp = match self.ws.get_ref() {
            MaybeTlsStream::Plain(s) => s,
            MaybeTlsStream::NativeTls(s) => s.get_ref(),
            _ => return,
        };
        let _ = tcp.set_read_timeout(Some(d.max(Duration::from_millis(20))));
    }

    fn read(&mut self, wait: Duration) -> Read {
        self.set_read_timeout(wait);
        match self.ws.read() {
            Ok(Message::Text(t)) => match serde_json::from_str(t.as_str()) {
                Ok(v) => Read::Json(v),
                Err(e) => Read::Failed(format!("unreadable gateway message: {e}")),
            },
            Ok(Message::Close(frame)) => match frame {
                Some(f) => Read::Closed(Some(u16::from(f.code)), f.reason.to_string()),
                None => Read::Closed(None, String::new()),
            },
            // Pings are answered by tungstenite; binary frames only come with compression.
            Ok(_) => Read::Nothing,
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                Read::Nothing
            }
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                Read::Closed(None, "connection closed".into())
            }
            Err(e) => Read::Failed(e.to_string()),
        }
    }

    fn send(&mut self, v: &Value) -> Result<(), String> {
        self.ws.send(Message::text(v.to_string())).map_err(|e| format!("send: {e}"))
    }

    /// Close codes 1000/1001 end the session (the bot shows offline at once); anything else keeps
    /// it resumable. Waits briefly for Discord to answer the close, so the frame is surely sent
    /// before the socket goes away.
    fn close(&mut self, code: u16) {
        self.set_read_timeout(Duration::from_millis(200));
        let _ = self.ws.close(Some(CloseFrame { code: CloseCode::from(code), reason: "".into() }));
        let _ = self.ws.flush();
        let until = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < until {
            match self.ws.read() {
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    let _ = self.ws.flush();
                }
                Err(_) => break,
            }
        }
    }
}

fn jitter() -> f64 {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    (nanos % 1000) as f64 / 1000.0
}

fn identify(token: &str) -> Value {
    json!({
        "op": 2,
        "d": {
            "token": token,
            "intents": 0,
            "properties": { "os": "windows", "browser": crate::APP_NAME, "device": crate::APP_NAME },
        }
    })
}

/// What a Gateway close code means for us.
pub fn classify_close(code: Option<u16>, reason: &str, resume: &mut Option<Resume>) -> End {
    let why = |c: u16| {
        if reason.is_empty() {
            format!("closed by Discord ({c})")
        } else {
            format!("closed by Discord ({c}: {reason})")
        }
    };
    match code {
        Some(4004) => End::AuthFailed,
        Some(c @ 4010..=4014) => End::Fatal(why(c)),
        // Invalid sequence / session timed out: start a new session.
        Some(c @ (4007 | 4009)) => {
            *resume = None;
            End::Lost(why(c))
        }
        Some(c) => End::Lost(why(c)),
        None => End::Lost("connection closed".into()),
    }
}

/// Run one session until it ends. `on_ready` gets the bot's user name on READY / RESUMED. Returns
/// how it ended and whether it got ready (to reset the reconnect backoff).
pub fn run(
    bot: &Arc<BotCtx>,
    token: &str,
    resume: &mut Option<Resume>,
    stop: &dyn Fn() -> bool,
    on_ready: &mut dyn FnMut(&str),
) -> (End, bool) {
    let base = resume.as_ref().map(|r| r.url.clone()).unwrap_or_else(|| GATEWAY_URL.to_string());
    let mut conn = match Conn::open(&base) {
        Ok(c) => c,
        Err(e) => return (End::Lost(e), false),
    };

    // Hello.
    let hello_by = Instant::now() + Duration::from_secs(15);
    let interval = loop {
        if Instant::now() >= hello_by {
            return (End::Lost("no Hello from Discord".into()), false);
        }
        match conn.read(Duration::from_millis(500)) {
            Read::Json(p) if p["op"].as_u64() == Some(10) => {
                break Duration::from_millis(p["d"]["heartbeat_interval"].as_u64().unwrap_or(41_250));
            }
            Read::Json(_) | Read::Nothing => {}
            Read::Closed(code, reason) => return (classify_close(code, &reason, resume), false),
            Read::Failed(e) => return (End::Lost(e), false),
        }
        if stop() {
            conn.close(1000);
            return (End::Stopped, false);
        }
    };

    let mut seq = resume.as_ref().and_then(|r| r.seq);
    let hello = match resume {
        Some(r) => json!({ "op": 6, "d": { "token": token, "session_id": r.session_id, "seq": r.seq } }),
        None => identify(token),
    };
    if let Err(e) = conn.send(&hello) {
        return (End::Lost(e), false);
    }

    let mut next_beat = Instant::now() + interval.mul_f64(jitter());
    let mut acked = true;
    let mut ready = false;
    loop {
        if stop() {
            conn.close(1000);
            return (End::Stopped, ready);
        }
        if Instant::now() >= next_beat {
            if !acked {
                // Zombie connection: keep the session so it can be resumed.
                conn.close(4000);
                return (End::Lost("Discord stopped answering heartbeats".into()), ready);
            }
            if let Err(e) = conn.send(&json!({ "op": 1, "d": seq })) {
                return (End::Lost(e), ready);
            }
            acked = false;
            next_beat = Instant::now() + interval;
        }
        let wait = next_beat.saturating_duration_since(Instant::now()).min(Duration::from_millis(500));
        let p = match conn.read(wait) {
            Read::Nothing => continue,
            Read::Json(p) => p,
            Read::Closed(code, reason) => return (classify_close(code, &reason, resume), ready),
            Read::Failed(e) => return (End::Lost(e), ready),
        };
        if let Some(s) = p["s"].as_u64() {
            seq = Some(s);
            if let Some(r) = resume.as_mut() {
                r.seq = Some(s);
            }
        }
        match p["op"].as_u64() {
            Some(0) => match p["t"].as_str() {
                Some("READY") => {
                    let d = &p["d"];
                    let name = d["user"]["username"].as_str().unwrap_or("bot").to_string();
                    on_ready(&name);
                    *resume = Some(Resume {
                        session_id: d["session_id"].as_str().unwrap_or_default().to_string(),
                        url: d["resume_gateway_url"].as_str().unwrap_or(GATEWAY_URL).to_string(),
                        seq,
                        name,
                    });
                    ready = true;
                }
                Some("RESUMED") => {
                    ready = true;
                    on_ready(resume.as_ref().map_or("bot", |r| r.name.as_str()));
                }
                Some("INTERACTION_CREATE") => {
                    let bot = bot.clone();
                    let interaction = p["d"].clone();
                    let _ = std::thread::Builder::new().name("discord-interaction".into()).spawn(move || {
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            super::commands::handle(&bot, &interaction)
                        }));
                        if r.is_err() {
                            tracing::error!("Discord interaction handler panicked");
                        }
                    });
                }
                _ => {}
            },
            // Heartbeat request.
            Some(1) => {
                if let Err(e) = conn.send(&json!({ "op": 1, "d": seq })) {
                    return (End::Lost(e), ready);
                }
            }
            // Reconnect request: resume on a new connection.
            Some(7) => {
                conn.close(4000);
                return (End::Lost("Discord asked to reconnect".into()), ready);
            }
            // Invalid session: d = whether it can be resumed. Wait 1-5 s before identifying again.
            Some(9) => {
                if !p["d"].as_bool().unwrap_or(false) {
                    *resume = None;
                }
                conn.close(4000);
                std::thread::sleep(Duration::from_secs_f64(1.0 + 4.0 * jitter()));
                return (End::Lost("Discord ended the session".into()), ready);
            }
            Some(11) => acked = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_codes() {
        let mut r = Some(Resume { session_id: "s".into(), url: "u".into(), seq: Some(3), name: "b".into() });
        assert_eq!(classify_close(Some(4004), "", &mut r), End::AuthFailed);
        assert!(matches!(classify_close(Some(4014), "Disallowed intent(s).", &mut r), End::Fatal(_)));
        assert!(matches!(classify_close(Some(4000), "", &mut r), End::Lost(_)));
        assert!(r.is_some(), "4000 keeps the session");
        assert!(matches!(classify_close(Some(4009), "", &mut r), End::Lost(_)));
        assert!(r.is_none(), "4009 starts a new session");
    }

    /// Live check against Discord (no token needed): TLS handshake, Hello, read timeouts between
    /// heartbeats, and a heartbeat ACK. Run with `cargo test -p sols-core gateway_live -- --ignored`.
    #[test]
    #[ignore]
    fn gateway_live() {
        let mut conn = Conn::open(GATEWAY_URL).expect("connect");
        let hello = loop {
            match conn.read(Duration::from_millis(300)) {
                Read::Json(p) => break p,
                Read::Nothing => continue,
                Read::Closed(c, r) => panic!("closed {c:?} {r}"),
                Read::Failed(e) => panic!("{e}"),
            }
        };
        assert_eq!(hello["op"], 10);
        assert!(hello["d"]["heartbeat_interval"].as_u64().unwrap() > 1000);
        // Several timed-out reads must leave the TLS stream usable.
        for _ in 0..5 {
            assert!(matches!(conn.read(Duration::from_millis(100)), Read::Nothing));
        }
        conn.send(&json!({ "op": 1, "d": null })).unwrap();
        let ack = loop {
            match conn.read(Duration::from_millis(300)) {
                Read::Json(p) => break p,
                Read::Nothing => continue,
                Read::Closed(c, r) => panic!("closed {c:?} {r}"),
                Read::Failed(e) => panic!("{e}"),
            }
        };
        assert_eq!(ack["op"], 11);
        // A well-formed Identify with a fake token is answered with 4004 (a malformed one with 4002).
        conn.send(&identify("fake.token.for-testing")).unwrap();
        let end = loop {
            match conn.read(Duration::from_millis(300)) {
                Read::Closed(code, reason) => break classify_close(code, &reason, &mut None),
                Read::Failed(e) => panic!("{e}"),
                _ => continue,
            }
        };
        assert_eq!(end, End::AuthFailed);
    }
}
