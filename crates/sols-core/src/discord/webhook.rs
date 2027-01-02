//! Webhook worker thread: FIFO delivery with Discord rate-limit handling.
//!
//! - 2xx with `X-RateLimit-Remaining: 0` -> wait `X-RateLimit-Reset-After` before the next send.
//! - 429 -> wait `retry_after` (body) / `Retry-After` (header), retry.
//! - 5xx / connect errors (request never sent) -> wait longer and longer ([`pause`]) and try again until the message is
//!   [`GIVE_UP`] old, so that an internet outage loses nothing.
//! - Failures after the request was sent (timeouts) are tried [`UNSURE_TRIES`] times: the message may arrive twice, which
//!   is better than never.
//! - The queue is capped, and messages that have to wait behind many others go without their picture.

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use reqwest::blocking::{Client, multipart};
use serde_json::Value;

use crate::util::{crash_pause, keep_running};

/// How long a message is worth sending. Its embed says when it happened.
const GIVE_UP: Duration = Duration::from_secs(10 * 60);
/// The same for the Test button, where somebody is waiting.
const GIVE_UP_TEST: Duration = Duration::from_secs(15);
/// How often to send a message when it's not known whether Discord got it.
const UNSURE_TRIES: u32 = 3;
/// A screenshot is about 2 MB, so only this many messages in the queue keep theirs.
const MAX_PICTURES: usize = 20;

#[derive(Clone, Debug)]
pub struct Attachment {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub struct OutgoingMessage {
    pub url: String,
    pub payload: Value,
    pub file: Option<Attachment>,
    /// When to stop trying.
    pub until: Instant,
    /// Receives the delivery result (used by the GUI's Test button).
    pub reply: Option<Sender<Result<(), String>>>,
}

#[derive(Clone)]
pub struct WebhookSender {
    tx: Sender<OutgoingMessage>,
}

impl WebhookSender {
    pub fn start() -> Self {
        let (tx, rx) = bounded::<OutgoingMessage>(256);
        let run = move || {
            let crashed = |_, _| tracing::error!("the webhook thread crashed");
            keep_running(crash_pause, crashed, || worker(&rx));
        };
        std::thread::Builder::new().name("webhook".into()).spawn(run).expect("spawn webhook thread");
        Self { tx }
    }

    /// Queue a message (dropped with a warning when the URL is empty or the queue is full).
    pub fn send(&self, url: &str, mut payload: Value, mut file: Option<Attachment>) {
        if url.trim().is_empty() {
            return;
        }
        if self.tx.len() >= MAX_PICTURES && file.take().is_some() {
            without_picture(&mut payload);
        }
        let until = Instant::now() + GIVE_UP;
        let msg = OutgoingMessage { url: url.trim().to_string(), payload, file, until, reply: None };
        if let Err(TrySendError::Full(_)) = self.tx.try_send(msg) {
            tracing::warn!("webhook queue full; message dropped");
        }
    }

    /// Queue and wait for the result.
    pub fn send_and_wait(
        &self,
        url: &str,
        payload: Value,
        file: Option<Attachment>,
        timeout: Duration,
    ) -> Result<(), String> {
        if url.trim().is_empty() {
            return Err("No webhook URL set.".into());
        }
        let (rtx, rrx) = bounded(1);
        let until = Instant::now() + GIVE_UP_TEST;
        let msg = OutgoingMessage { url: url.trim().to_string(), payload, file, until, reply: Some(rtx) };
        self.tx.try_send(msg).map_err(|_| "Webhook queue is full.".to_string())?;
        rrx.recv_timeout(timeout).unwrap_or_else(|_| Err("Timed out waiting for Discord.".into()))
    }
}

pub fn http_client() -> Client {
    Client::builder()
        .user_agent(format!("{}/{}", crate::APP_NAME, crate::APP_VERSION))
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .expect("http client")
}

fn header_secs(resp: &reqwest::blocking::Response, name: &str) -> Option<f64> {
    resp.headers().get(name)?.to_str().ok()?.trim().parse().ok()
}

fn worker(rx: &Receiver<OutgoingMessage>) {
    let client = http_client();
    while let Ok(msg) = rx.recv() {
        let result = deliver(&client, &msg, pause);
        if let Err(e) = &result {
            tracing::warn!("webhook delivery failed: {e}");
        }
        if let Some(reply) = msg.reply {
            let _ = reply.send(result);
        }
    }
}

/// Take the attached picture out of an embed.
fn without_picture(payload: &mut Value) {
    let Some(embeds) = payload["embeds"].as_array_mut() else { return };
    for embed in embeds.iter_mut().filter_map(Value::as_object_mut) {
        embed.retain(|_, v| !v["url"].as_str().is_some_and(|url| url.starts_with("attachment://")));
    }
}

fn deliver(client: &Client, msg: &OutgoingMessage, pause: impl Fn(u32) -> Duration) -> Result<(), String> {
    let mut url = reqwest::Url::parse(&msg.url).map_err(|e| format!("Invalid webhook URL: {e}"))?;
    url.query_pairs_mut().append_pair("wait", "true");
    let body = serde_json::to_string(&msg.payload).map_err(|e| e.to_string())?;
    let mut attempt: u32 = 0;
    let mut unsure: u32 = 0;
    loop {
        attempt += 1;
        // Wait before the next try, if there's time for one.
        let again = |why: &str| {
            let wait = pause(attempt);
            if Instant::now() + wait >= msg.until {
                return false;
            }
            if attempt == 1 {
                tracing::warn!("webhook: {why}; trying again for up to {} s", (msg.until - Instant::now()).as_secs());
            }
            std::thread::sleep(wait);
            true
        };
        let req = client.post(url.clone());
        let req = match &msg.file {
            Some(file) => {
                let part = multipart::Part::bytes(file.bytes.clone())
                    .file_name(file.name.clone())
                    .mime_str("image/png")
                    .map_err(|e| e.to_string())?;
                let form = multipart::Form::new().text("payload_json", body.clone()).part("files[0]", part);
                req.multipart(form)
            }
            None => req.header("Content-Type", "application/json").body(body.clone()),
        };
        match req.send() {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    if resp.headers().get("x-ratelimit-remaining").and_then(|v| v.to_str().ok()) == Some("0")
                        && let Some(s) = header_secs(&resp, "x-ratelimit-reset-after")
                    {
                        std::thread::sleep(Duration::from_secs_f64(s.clamp(0.0, 60.0)));
                    }
                    return Ok(());
                }
                if status.as_u16() == 429 {
                    let header_wait = header_secs(&resp, "retry-after");
                    let body: Value = resp.json().unwrap_or(Value::Null);
                    let wait = body["retry_after"].as_f64().or(header_wait).unwrap_or(1.0).clamp(0.05, 120.0);
                    if attempt >= 5 {
                        return Err(format!("rate limited (429) after {attempt} attempts"));
                    }
                    std::thread::sleep(Duration::from_secs_f64(wait));
                    continue;
                }
                if status.is_server_error() && again(&format!("Discord returned {status}")) {
                    continue;
                }
                let text = resp.text().unwrap_or_default();
                return Err(format!("Discord returned {status}: {}", text.chars().take(300).collect::<String>()));
            }
            Err(e) => {
                unsure += u32::from(!e.is_connect());
                let why = format!("network error: {}", network_error(e));
                if unsure < UNSURE_TRIES && again(&why) {
                    continue;
                }
                return Err(why);
            }
        }
    }
}

/// Why a request failed, without its address: a webhook's is a secret, and this ends up in the log.
pub fn network_error(e: reqwest::Error) -> String {
    let e = e.without_url();
    let mut text = e.to_string();
    let mut source = std::error::Error::source(&e);
    while let Some(s) = source {
        let s_text = s.to_string();
        if !text.contains(&s_text) {
            text = format!("{text}: {s_text}");
        }
        source = s.source();
    }
    text
}

/// How long to wait after the nth failed try.
fn pause(attempt: u32) -> Duration {
    Duration::from_secs([1, 2, 4, 8, 15].get(attempt as usize - 1).copied().unwrap_or(30))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn message(port: u16) -> OutgoingMessage {
        OutgoingMessage {
            url: format!("http://127.0.0.1:{port}/api/webhooks/1/x"),
            payload: serde_json::json!({ "content": "hi" }),
            file: None,
            until: Instant::now() + Duration::from_secs(60),
            reply: None,
        }
    }

    /// Answer `n` connections with `reply`; nothing at all closes them.
    fn serve(listener: TcpListener, n: usize, reply: &'static str) -> std::thread::JoinHandle<usize> {
        std::thread::spawn(move || {
            for _ in 0..n {
                let (mut s, _) = listener.accept().unwrap();
                let _ = s.read(&mut [0; 4096]);
                let _ = s.write_all(reply.as_bytes());
            }
            n
        })
    }

    const OK: &str = "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n";

    #[test]
    fn a_message_is_sent_once_the_connection_is_back() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let server = RefCell::new(None);
        let tries = RefCell::new(0);
        let result = deliver(&http_client(), &message(port), |n| {
            *tries.borrow_mut() = n;
            if n == 2 {
                *server.borrow_mut() = Some(serve(TcpListener::bind(("127.0.0.1", port)).unwrap(), 1, OK));
            }
            Duration::ZERO
        });
        assert_eq!(result, Ok(()));
        assert_eq!(*tries.borrow(), 2);
        assert_eq!(server.take().unwrap().join().unwrap(), 1);
    }

    #[test]
    fn without_an_answer_it_is_sent_a_few_times_only() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = serve(listener, UNSURE_TRIES as usize, "");
        assert!(deliver(&http_client(), &message(port), |_| Duration::ZERO).is_err());
        assert_eq!(server.join().unwrap(), UNSURE_TRIES as usize);
    }

    #[test]
    fn an_old_message_is_dropped() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server =
            serve(listener, 1, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let msg = OutgoingMessage { until: Instant::now(), ..message(port) };
        assert!(deliver(&http_client(), &msg, pause).is_err_and(|e| e.contains("503")));
        server.join().unwrap();
        assert_eq!([1, 2, 3, 4, 5, 6, 60].map(|n| pause(n).as_secs()), [1, 2, 4, 8, 15, 30, 30]);
    }

    #[test]
    fn a_message_can_go_without_its_picture() {
        let mut p = serde_json::json!({ "content": "", "embeds": [{
            "title": "A", "image": { "url": "attachment://a.png" }, "thumbnail": { "url": "https://x/y.png" },
        }] });
        without_picture(&mut p);
        assert_eq!(p["embeds"][0], serde_json::json!({ "title": "A", "thumbnail": { "url": "https://x/y.png" } }));
    }

    #[test]
    fn errors_dont_show_the_webhooks_address() {
        // Nothing listens there.
        let e = http_client().post("http://127.0.0.1:1/api/webhooks/123/SECRET?wait=true").send().unwrap_err();
        assert!(e.to_string().contains("SECRET"));
        let text = network_error(e);
        assert!(!text.contains("SECRET") && !text.contains("webhooks"), "{text}");
        // It still says why.
        assert!(text.contains(": "), "{text}");
        println!("{text}");
    }
}
