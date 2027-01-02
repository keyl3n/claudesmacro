//! Discord HTTP API calls used by the bot. Interaction replies are not covered by the global rate
//! limit; a 429 is still waited out and retried a couple of times.

use std::time::Duration;

use reqwest::blocking::{Client, RequestBuilder, multipart};
use serde_json::Value;

use crate::discord::webhook::network_error;

const API: &str = "https://discord.com/api/v10";
/// Discord asks bots for a `DiscordBot (url, version)` user agent.
const USER_AGENT: &str =
    concat!("DiscordBot (https://github.com/keyl3n/claudesmacro, ", env!("CARGO_PKG_VERSION"), ")");

#[derive(Debug)]
pub enum ApiError {
    /// 401: the token is wrong.
    Unauthorized,
    Http(u16, String),
    Network(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "the bot token was rejected"),
            ApiError::Http(code, text) => write!(f, "Discord returned {code}: {text}"),
            ApiError::Network(e) => write!(f, "{e}"),
        }
    }
}

/// Send a request (rebuilt for each attempt) and return the JSON body (`Null` when empty).
fn call(make: impl Fn() -> RequestBuilder) -> Result<Value, ApiError> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        let resp = make().header("User-Agent", USER_AGENT).send().map_err(|e| ApiError::Network(network_error(e)))?;
        let status = resp.status().as_u16();
        if status == 429 && attempt < 3 {
            let header: Option<f64> =
                resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
            let body: Value = resp.json().unwrap_or(Value::Null);
            let wait = body["retry_after"].as_f64().or(header).unwrap_or(1.0).clamp(0.05, 30.0);
            std::thread::sleep(Duration::from_secs_f64(wait));
            continue;
        }
        if status == 401 {
            return Err(ApiError::Unauthorized);
        }
        let text = resp.text().unwrap_or_default();
        if (200..300).contains(&status) {
            return Ok(serde_json::from_str(&text).unwrap_or(Value::Null));
        }
        return Err(ApiError::Http(status, text.chars().take(300).collect()));
    }
}

fn bot_auth(token: &str) -> String {
    format!("Bot {token}")
}

#[derive(Clone, Debug)]
pub struct AppInfo {
    pub id: String,
    /// The owner's user id, or every member of the owning team.
    pub owners: Vec<String>,
}

/// The bot's application (also checks the token).
pub fn application(http: &Client, token: &str) -> Result<AppInfo, ApiError> {
    let v = call(|| http.get(format!("{API}/applications/@me")).header("Authorization", bot_auth(token)))?;
    Ok(parse_app(&v))
}

fn parse_app(v: &Value) -> AppInfo {
    let mut owners: Vec<String> = Vec::new();
    let mut add = |id: Option<&str>| {
        if let Some(id) = id.filter(|s| !s.is_empty())
            && !owners.iter().any(|o| o == id)
        {
            owners.push(id.to_string());
        }
    };
    add(v["owner"]["id"].as_str());
    add(v["team"]["owner_user_id"].as_str());
    for m in v["team"]["members"].as_array().into_iter().flatten() {
        add(m["user"]["id"].as_str());
    }
    AppInfo { id: v["id"].as_str().unwrap_or_default().to_string(), owners }
}

/// Replace the bot's global slash commands; returns how many are registered.
pub fn register_commands(http: &Client, token: &str, app_id: &str, defs: &Value) -> Result<usize, ApiError> {
    let v = call(|| {
        http.put(format!("{API}/applications/{app_id}/commands")).header("Authorization", bot_auth(token)).json(defs)
    })?;
    Ok(v.as_array().map_or(0, Vec::len))
}

/// A JSON body, plus an optional PNG sent as `screenshot.png`.
fn with_file(req: RequestBuilder, body: &Value, png: Option<&[u8]>) -> RequestBuilder {
    match png {
        Some(bytes) => {
            let part = multipart::Part::bytes(bytes.to_vec())
                .file_name("screenshot.png")
                .mime_str("image/png")
                .expect("static mime type");
            req.multipart(multipart::Form::new().text("payload_json", body.to_string()).part("files[0]", part))
        }
        None => req.json(body),
    }
}

/// Answer an interaction (must happen within 3 seconds of receiving it).
pub fn callback(http: &Client, id: &str, token: &str, body: &Value, png: Option<&[u8]>) -> Result<(), ApiError> {
    call(|| with_file(http.post(format!("{API}/interactions/{id}/{token}/callback")), body, png)).map(|_| ())
}

/// Replace the first reply to an interaction (possible for 15 minutes).
pub fn edit_original(
    http: &Client,
    app_id: &str,
    token: &str,
    body: &Value,
    png: Option<&[u8]>,
) -> Result<(), ApiError> {
    call(|| with_file(http.patch(format!("{API}/webhooks/{app_id}/{token}/messages/@original")), body, png)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn owners_from_user_or_team() {
        let v = json!({ "id": "1", "owner": { "id": "10" } });
        let a = parse_app(&v);
        assert_eq!(a.id, "1");
        assert_eq!(a.owners, vec!["10"]);
        let v = json!({
            "id": "1",
            "owner": { "id": "999" },
            "team": { "owner_user_id": "20", "members": [{ "user": { "id": "20" } }, { "user": { "id": "21" } }] }
        });
        assert_eq!(parse_app(&v).owners, vec!["999", "20", "21"]);
    }

    /// Live check: a fake token reaches the API and is answered 401 (not blocked as a bad client).
    /// Run with `cargo test -p sols-core rest_live -- --ignored`.
    #[test]
    #[ignore]
    fn rest_live() {
        let http = crate::discord::webhook::http_client();
        assert!(matches!(application(&http, "fake.token.for-testing"), Err(ApiError::Unauthorized)));
    }

    #[test]
    fn user_agent_format() {
        assert!(USER_AGENT.starts_with("DiscordBot (https://"));
        assert!(USER_AGENT.ends_with(&format!("{})", env!("CARGO_PKG_VERSION"))));
    }
}
