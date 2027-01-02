//! Private server link parsing and `roblox://` deep links (EndSol `_build_reconnect_deep_links`).
//!
//! The desktop clients join a private server from `roblox://placeID=..&linkCode=..`. Sober runs
//! Roblox's Android app, which takes `roblox://experiences/start?placeId=..&linkCode=..` (the form
//! every Sober launcher builds) and opens its home screen for the desktop form. Both take
//! `roblox://navigation/share_links?code=..&type=Server` for a share link.

use regex::Regex;

use crate::data::SOLS_PLACE_ID;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// `privateServerLinkCode=` / `linkCode=` style.
    Private,
    /// `roblox.com/share?code=...&type=Server` style.
    Share,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerLink {
    pub place_id: u64,
    pub code: String,
    pub kind: LinkKind,
    /// The raw link if it was already a `roblox://` deep link.
    pub raw_deep_link: Option<String>,
}

fn query_value(link: &str, name: &str) -> Option<String> {
    let re = Regex::new(&format!(r"(?i)[?&]{name}=([^&#\s]+)")).ok()?;
    re.captures(link).map(|c| c[1].to_string())
}

/// Parse a private-server link. Accepts:
/// - `https://www.roblox.com/games/15532962292/Sols-RNG?privateServerLinkCode=XXXX`
/// - `https://www.roblox.com/share?code=XXXX&type=Server`
/// - `roblox://placeID=15532962292&linkCode=XXXX`, `roblox://navigation/share_links?code=XXXX&type=Server`
pub fn parse_link(link: &str) -> Option<ServerLink> {
    let link = link.trim();
    if link.is_empty() {
        return None;
    }
    let lower = link.to_lowercase();
    let place_id = Regex::new(r"(?i)/games/(\d+)")
        .ok()
        .and_then(|re| re.captures(link))
        .or_else(|| Regex::new(r"(?i)placeid=(\d+)").ok().and_then(|re| re.captures(link)))
        .and_then(|c| c[1].parse().ok())
        .unwrap_or(SOLS_PLACE_ID);
    let raw_deep_link = lower.starts_with("roblox://").then(|| link.to_string());

    if let Some(code) = query_value(link, "privateServerLinkCode")
        .or_else(|| query_value(link, "linkCode"))
        .or_else(|| Regex::new(r"(?i)linkCode=([^&#\s]+)").ok()?.captures(link).map(|c| c[1].to_string()))
    {
        return Some(ServerLink { place_id, code, kind: LinkKind::Private, raw_deep_link });
    }
    if let Some(code) = query_value(link, "code") {
        let type_ok = query_value(link, "type").map(|t| t.eq_ignore_ascii_case("server")).unwrap_or(true);
        let shareish = lower.contains("/share") || lower.contains("share_links") || lower.contains("share-links");
        if type_ok && (shareish || raw_deep_link.is_some()) {
            return Some(ServerLink { place_id, code, kind: LinkKind::Share, raw_deep_link });
        }
    }
    None
}

/// Deep links to try, in order: explicit `roblox://` input first, then the form for the kind of link,
/// then the others as fallbacks.
pub fn deep_links(link: &str) -> Vec<String> {
    links_for(link, cfg!(target_os = "linux"))
}

/// Can Roblox be started into a server with this link?
pub fn is_valid(link: &str) -> bool {
    parse_link(link).is_some()
}

fn links_for(link: &str, sober: bool) -> Vec<String> {
    let Some(parsed) = parse_link(link) else {
        return Vec::new();
    };
    let share = format!("roblox://navigation/share_links?code={}&type=Server", parsed.code);
    let desktop = format!("roblox://placeID={}&linkCode={}", parsed.place_id, parsed.code);
    let android = format!("roblox://experiences/start?placeId={}&linkCode={}", parsed.place_id, parsed.code);
    let mut out: Vec<String> = parsed.raw_deep_link.clone().into_iter().collect();
    match (parsed.kind, sober) {
        (LinkKind::Private, false) => out.extend([desktop, share]),
        (LinkKind::Share, false) => out.extend([share, desktop]),
        (LinkKind::Private, true) => out.extend([android, share, desktop]),
        (LinkKind::Share, true) => out.extend([share, android]),
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|url| seen.insert(url.clone()));
    out
}

/// Link to show in Discord messages: the user's link if it is an https link, else a web join link.
pub fn webhook_link(link: &str) -> Option<String> {
    let trimmed = link.trim();
    if trimmed.to_lowercase().starts_with("http") {
        return Some(trimmed.to_string());
    }
    let parsed = parse_link(trimmed)?;
    Some(match parsed.kind {
        LinkKind::Private => {
            format!("https://www.roblox.com/games/{}/join?privateServerLinkCode={}", parsed.place_id, parsed.code)
        }
        LinkKind::Share => format!("https://www.roblox.com/share?code={}&type=Server", parsed.code),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_link() {
        let l = "https://www.roblox.com/games/15532962292/Sols-RNG?privateServerLinkCode=12345678901234567890";
        let p = parse_link(l).unwrap();
        assert_eq!(p.kind, LinkKind::Private);
        assert_eq!(p.code, "12345678901234567890");
        assert_eq!(
            links_for(l, false),
            vec![
                "roblox://placeID=15532962292&linkCode=12345678901234567890".to_string(),
                "roblox://navigation/share_links?code=12345678901234567890&type=Server".to_string(),
            ]
        );
        assert_eq!(webhook_link(l).as_deref(), Some(l));
    }

    #[test]
    fn share_link() {
        let l = "https://www.roblox.com/share?code=abcDEF123&type=Server";
        let p = parse_link(l).unwrap();
        assert_eq!(p.kind, LinkKind::Share);
        assert_eq!(p.code, "abcDEF123");
        assert_eq!(deep_links(l)[0], "roblox://navigation/share_links?code=abcDEF123&type=Server");
    }

    #[test]
    fn sober_forms() {
        let l = "https://www.roblox.com/games/15532962292/Sols-RNG?privateServerLinkCode=123";
        assert_eq!(
            links_for(l, true),
            vec![
                "roblox://experiences/start?placeId=15532962292&linkCode=123".to_string(),
                "roblox://navigation/share_links?code=123&type=Server".to_string(),
                "roblox://placeID=15532962292&linkCode=123".to_string(),
            ]
        );
        let share = "https://www.roblox.com/share?code=abc&type=Server";
        assert_eq!(links_for(share, true)[0], "roblox://navigation/share_links?code=abc&type=Server");
        // A deep link the user gave goes first, and isn't tried twice.
        let raw = "roblox://experiences/start?placeId=15532962292&linkCode=123";
        assert_eq!(links_for(raw, true), links_for(l, true));
        assert_eq!(links_for(raw, false)[0], raw);
        assert_eq!(links_for(raw, false).len(), 3);
    }

    #[test]
    fn deep_link_input_and_garbage() {
        let l = "roblox://placeID=15532962292&linkCode=XYZ";
        assert_eq!(links_for(l, false)[0], l);
        assert_eq!(links_for(l, true)[0], l);
        assert!(parse_link("hello").is_none());
        assert!(parse_link("").is_none());
        assert!(parse_link("https://www.roblox.com/share?code=abc&type=Profile").is_none());
    }
}
