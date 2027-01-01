//! Webhook worker thread: FIFO delivery with Discord rate-limit handling.
//!
//! - 2xx with `X-RateLimit-Remaining: 0` -> wait `X-RateLimit-Reset-After` before the next send.
//! - 429 -> wait `retry_after` (body) / `Retry-After` (header), retry.
//! - 5xx / connect errors (request never sent) -> exponential backoff `min(8, 0.5 * 2^n)` s, retry.
//! - Ambiguous failures after the request was sent (timeouts) are NOT retried, to avoid double pings.
//! - At most 5 attempts per message; the queue is capped.

use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use reqwest::blocking::{Client, multipart};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Attachment {
    pub name: String,
    pub bytes: Vec<u8>,
}

pub struct OutgoingMessage {
    pub url: String,
    pub payload: Value,
    pub file: Option<Attachment>,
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
        std::thread::Builder::new().name("webhook".into()).spawn(move || worker(rx)).expect("spawn webhook thread");
        Self { tx }
    }

    /// Queue a message (dropped with a warning when the URL is empty or the queue is full).
    pub fn send(&self, url: &str, payload: Value, file: Option<Attachment>) {
        if url.trim().is_empty() {
            return;
        }
        let msg = OutgoingMessage { url: url.trim().to_string(), payload, file, reply: None };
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
        let msg = OutgoingMessage { url: url.trim().to_string(), payload, file, reply: Some(rtx) };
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

fn worker(rx: Receiver<OutgoingMessage>) {
    let client = http_client();
    while let Ok(msg) = rx.recv() {
        let result = deliver(&client, &msg);
        if let Err(e) = &result {
            tracing::warn!("webhook delivery failed: {e}");
        }
        if let Some(reply) = msg.reply {
            let _ = reply.send(result);
        }
    }
}

fn deliver(client: &Client, msg: &OutgoingMessage) -> Result<(), String> {
    let mut url = reqwest::Url::parse(&msg.url).map_err(|e| format!("Invalid webhook URL: {e}"))?;
    url.query_pairs_mut().append_pair("wait", "true");
    let body = serde_json::to_string(&msg.payload).map_err(|e| e.to_string())?;
    let mut attempt: u32 = 0;
    loop {
        attempt += 1;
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
                if status.is_server_error() && attempt < 5 {
                    std::thread::sleep(backoff(attempt));
                    continue;
                }
                let text = resp.text().unwrap_or_default();
                return Err(format!("Discord returned {status}: {}", text.chars().take(300).collect::<String>()));
            }
            Err(e) => {
                if e.is_connect() && attempt < 5 {
                    std::thread::sleep(backoff(attempt));
                    continue;
                }
                return Err(format!("network error: {}", network_error(e)));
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

fn backoff(attempt: u32) -> Duration {
    Duration::from_secs_f64((0.5 * 2f64.powi(attempt as i32)).min(8.0))
}

#[cfg(test)]
mod tests {
    use super::*;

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
