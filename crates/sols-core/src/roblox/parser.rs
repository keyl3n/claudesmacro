//! Stateless parsing of single Roblox log lines into [`LogFact`]s.
//!
//! Line shape (client 0.745): `2026-11-05T21:55:50.374Z,34.374477,8470,6,Info [FLog::...] message`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use chrono::{DateTime, NaiveDateTime, Utc};
use regex::Regex;
use serde::Deserialize;

use crate::events::{DisconnectStrength, LogFact};

#[derive(Deserialize, Debug, Default)]
struct RpcImage {
    #[serde(rename = "hoverText")]
    hover_text: Option<String>,
}

#[derive(Deserialize, Debug, Default)]
struct RpcData {
    state: Option<serde_json::Value>,
    #[serde(rename = "largeImage")]
    large_image: Option<RpcImage>,
}

#[derive(Deserialize, Debug, Default)]
struct RpcMessage {
    data: Option<RpcData>,
}

/// Parse the leading ISO timestamp (`2026-11-05T21:55:50.374Z`).
pub fn line_timestamp(line: &str) -> Option<DateTime<Utc>> {
    let end = line.find('Z')?;
    if end > 32 {
        return None;
    }
    let ts = &line[..end];
    NaiveDateTime::parse_from_str(ts, "%Y-%m-%dT%H:%M:%S%.f").ok().map(|n| n.and_utc())
}

fn rpc_state_string(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Object(o) => ["text", "value", "name", "label", "title"]
            .iter()
            .find_map(|k| o.get(*k).and_then(|x| x.as_str()).map(str::to_string)),
        _ => None,
    }
}

fn parse_rpc(line: &str) -> Option<LogFact> {
    let idx = line.find("[BloxstrapRPC]")?;
    let rest = &line[idx + "[BloxstrapRPC]".len()..];
    let brace = rest.find('{')?;
    let json = &rest[brace..];
    let msg: RpcMessage = serde_json::Deserializer::from_str(json).into_iter::<RpcMessage>().next()?.ok()?;
    let data = msg.data.unwrap_or_default();
    let biome = data.large_image.and_then(|li| li.hover_text).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let state = data.state.as_ref().and_then(rpc_state_string);
    if biome.is_none() && state.is_none() {
        return None;
    }
    Some(LogFact::Rpc { biome, state })
}

struct Patterns {
    joining: Regex,
    reason: Regex,
    error_code: Regex,
    asset: Regex,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| Patterns {
        joining: Regex::new(r"! Joining game '([^']+)'").expect("regex"),
        reason: Regex::new(
            r"(?i)(?:sending disconnect with reason|disconnection notification\.\s*reason|disconnect reason received):?\s*(\d+)",
        )
        .expect("regex"),
        error_code: Regex::new(r"(?i)error code:?\s*(262|266|273|277|279|280)\b").expect("regex"),
        asset: Regex::new(r"rbxassetid://(\d+)").expect("regex"),
    })
}

fn message_part(line: &str) -> &str {
    // Skip the "timestamp,a,b,c,Level " prefix when present.
    if line_timestamp(line).is_some()
        && let Some(sp) = line.find(' ')
    {
        return line[sp + 1..].trim_end();
    }
    line.trim_end()
}

/// Parse one log line. `merchant_ids` maps asset id -> merchant name.
pub fn parse_line(line: &str, merchant_ids: &BTreeMap<String, String>) -> Option<LogFact> {
    if line.contains("[BloxstrapRPC]") {
        return parse_rpc(line);
    }
    let p = patterns();
    let msg = message_part(line);
    let lower = msg.to_lowercase();

    if let Some(c) = p.joining.captures(msg) {
        return Some(LogFact::Joining { job_id: c[1].to_string() });
    }
    if msg.contains("app: lifecycle: enter_main_loop") {
        return Some(LogFact::ClientStarted);
    }
    if lower.contains("[flog::sessiontransitionfsm] entered play session") {
        return Some(LogFact::EnteredPlaySession);
    }
    if lower.contains("[flog::sessiontransitionfsm] teleported") {
        return Some(LogFact::Teleported);
    }
    if lower.contains("leaveugcgameinternal") {
        return Some(LogFact::LeftGame);
    }
    if lower.contains("rejoin attempt : 2") || lower.contains("teleport failed because") {
        return Some(LogFact::RejoinFailed { line: msg.to_string() });
    }
    // Disconnect-ish lines. Reason 285 accompanies normal teleports (user logs: 584/606 were
    // followed by a teleport), so it is ignored entirely.
    if let Some(c) = p.reason.captures(msg) {
        if &c[1] == "285" {
            return None;
        }
        return Some(LogFact::Disconnect { strength: DisconnectStrength::Strong, line: msg.to_string() });
    }
    if p.error_code.is_match(msg)
        || lower.contains("id_connection_lost")
        || lower.contains("failed to connect to the game")
        || lower.contains("connection attempt failed")
    {
        return Some(LogFact::Disconnect { strength: DisconnectStrength::Strong, line: msg.to_string() });
    }
    if lower.contains("client:disconnect")
        || lower.contains("[flog::network] connection lost")
        || lower.contains("lost connection")
        || lower.contains("connection terminated")
        || lower.contains("disconnected from server")
    {
        return Some(LogFact::Disconnect { strength: DisconnectStrength::Suspicion, line: msg.to_string() });
    }
    // Merchant assets (hosts-file trick).
    if lower.contains("rbxassetid://") {
        for c in p.asset.captures_iter(msg) {
            let id = c[1].to_string();
            if let Some(name) = merchant_ids.get(&id) {
                return Some(LogFact::MerchantAsset { merchant: name.clone(), asset_id: id });
            }
        }
        if (lower.contains("failed to load") || lower.contains("load failed"))
            && let Some(c) = p.asset.captures(msg)
        {
            return Some(LogFact::UnmatchedAsset { asset_id: c[1].to_string(), line: msg.to_string() });
        }
    }
    None
}

/// Parse the aura out of an RPC state: `Equipped "Gaze"` -> Some("Gaze"); `Equipped _None_` -> None.
/// Returns `None` (outer) when the state is not an equip state.
pub fn equipped_aura(state: &str) -> Option<Option<String>> {
    let s = state.trim();
    let rest = s.strip_prefix("Equipped")?.trim();
    if rest.eq_ignore_ascii_case("_none_") || rest.is_empty() {
        return Some(None);
    }
    let name = rest.trim_matches('"').trim();
    if name.is_empty() || name.eq_ignore_ascii_case("_none_") { Some(None) } else { Some(Some(name.to_string())) }
}

pub fn is_main_menu(state: &str) -> bool {
    let l = state.to_lowercase();
    l.contains("main menu") || l == "in menu" || l == "menu"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::merchants::default_asset_map;

    const P: &str = "2026-11-05T21:55:50.374Z,34.374477,8470,6,Info ";

    fn parse(l: &str) -> Option<LogFact> {
        parse_line(&format!("{P}{l}"), &default_asset_map())
    }

    #[test]
    fn rpc_lines() {
        let f = parse(
            r#"[FLog::CreatorOutput] [BloxstrapRPC] {"command":"SetRichPresence","data":{"state":"Equipped \"Gaze\"","smallImage":{"hoverText":"Sol's RNG","assetId":97210505255963},"largeImage":{"hoverText":"WINDY","assetId":138169499467564}}}"#,
        );
        assert_eq!(f, Some(LogFact::Rpc { biome: Some("WINDY".into()), state: Some("Equipped \"Gaze\"".into()) }));
        let f = parse(
            r#"[FLog::CreatorOutput] [BloxstrapRPC] {"command":"SetRichPresence","data":{"state":"In Main Menu","smallImage":{"hoverText":"Sol's RNG","assetId":1},"largeImage":{"hoverText":"NORMAL","assetId":2}}} trailing junk"#,
        );
        assert_eq!(f, Some(LogFact::Rpc { biome: Some("NORMAL".into()), state: Some("In Main Menu".into()) }));
        assert_eq!(parse("[FLog::CreatorOutput] [BloxstrapRPC] {not json"), None);
    }

    #[test]
    fn equip_states() {
        assert_eq!(equipped_aura("Equipped \"Gaze\""), Some(Some("Gaze".into())));
        assert_eq!(equipped_aura("Equipped \":Flushed:_Pumpkinity\""), Some(Some(":Flushed:_Pumpkinity".into())));
        assert_eq!(equipped_aura("Equipped _None_"), Some(None));
        assert_eq!(equipped_aura("In Main Menu"), None);
        assert!(is_main_menu("In Main Menu"));
    }

    #[test]
    fn session_lines() {
        assert_eq!(
            parse(
                "[FLog::Output] ! Joining game '3b8b5ffe-a4a7-42bb-a8e1-0cd6d1883c92' place 15532962292 at 10.37.7.92"
            ),
            Some(LogFact::Joining { job_id: "3b8b5ffe-a4a7-42bb-a8e1-0cd6d1883c92".into() })
        );
        assert_eq!(parse("[FLog::SessionTransitionFSM] Entered play session."), Some(LogFact::EnteredPlaySession));
        // Sober's log (from a private server link, vinegarhq/sober#2625).
        let sober = |l: &str| parse_line(l, &default_asset_map());
        assert_eq!(
            sober("info: app: lifecycle: enter_main_loop delta=0.004166997969150543ms"),
            Some(LogFact::ClientStarted)
        );
        assert_eq!(sober("info: app: lifecycle: pre_main_loop delta=0.02996700257062912ms"), None);
        assert_eq!(
            sober(
                "info: Roblox: 2026-12-14T22:02:32.386Z,9.386298,6ce86c0,6 [FLog::Output] ! Joining game \
                 '4adcad94-1e67-45f8-a119-a9ea318458a7' place 16732694052 at 10.34.6.154"
            ),
            Some(LogFact::Joining { job_id: "4adcad94-1e67-45f8-a119-a9ea318458a7".into() })
        );
        assert_eq!(parse("[FLog::SessionTransitionFSM] Teleported."), Some(LogFact::Teleported));
        assert_eq!(parse("[FLog::SingleSurfaceApp] leaveUGCGameInternal"), Some(LogFact::LeftGame));
    }

    #[test]
    fn disconnect_classification() {
        assert_eq!(parse("[FLog::Network] Sending disconnect with reason: 285"), None);
        assert_eq!(parse("[FLog::Network] Disconnection Notification. Reason: 285"), None);
        assert!(matches!(
            parse("[FLog::Network] Sending disconnect with reason: 277"),
            Some(LogFact::Disconnect { strength: DisconnectStrength::Strong, .. })
        ));
        assert!(matches!(
            parse("[DFLog::NetworkClient] Client:Disconnect"),
            Some(LogFact::Disconnect { strength: DisconnectStrength::Suspicion, .. })
        ));
        assert!(matches!(
            parse("[FLog::Network] Connection lost"),
            Some(LogFact::Disconnect { strength: DisconnectStrength::Suspicion, .. })
        ));
        assert!(matches!(
            parse("[FLog::Output] Error Code: 279 Failed to connect to the Game"),
            Some(LogFact::Disconnect { strength: DisconnectStrength::Strong, .. })
        ));
    }

    #[test]
    fn merchant_assets() {
        assert_eq!(
            parse(
                r#"[FLog::Error] Asset (Animation) "rbxassetid://18247420806" load failed: Animation failed to load"#
            ),
            Some(LogFact::MerchantAsset { merchant: "Jester".into(), asset_id: "18247420806".into() })
        );
        assert_eq!(
            parse(
                "[FLog::CreatorError] Error: Failed to load animation with sanitized ID rbxassetid://18247165978: Animation failed to load, assetId: https://assetdelivery.roblox.com/v1/asset?id=18247165978&serverplaceid=15532962292"
            ),
            Some(LogFact::MerchantAsset { merchant: "Mari".into(), asset_id: "18247165978".into() })
        );
        assert!(matches!(
            parse(
                r#"[FLog::Error] Asset (Animation) "rbxassetid://124417760616278" load failed: Animation failed to load"#
            ),
            Some(LogFact::UnmatchedAsset { .. })
        ));
    }

    #[test]
    fn timestamps() {
        let t = line_timestamp("2026-11-05T21:55:50.374Z,34.374477,8470,6,Info x").unwrap();
        assert_eq!(t.to_rfc3339(), "2026-11-05T21:55:50.374+00:00");
        assert!(line_timestamp("no timestamp here").is_none());
    }
}
