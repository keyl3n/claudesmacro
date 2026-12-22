//! Embed payload builders.

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::config::Ping;
use crate::data::{biomes, merchants};
use crate::util::{fmt_duration, fmt_rarity};

pub const STATUS_GREEN: u32 = 0x4aff65;
pub const STATUS_YELLOW: u32 = 0xfdd835;
pub const STATUS_RED: u32 = 0xff4444;
pub const STATUS_GREY: u32 = 0x9e9e9e;

pub(crate) fn footer() -> Value {
    json!({ "text": format!("{} {}", crate::APP_NAME, crate::APP_VERSION) })
}

/// Discord renders color 0 as "no color", so pure black is sent as 0x010101.
fn color_value(c: Option<u32>) -> Value {
    match c {
        Some(0) => json!(0x010101),
        Some(c) => json!(c),
        None => Value::Null,
    }
}

/// `content` text and `allowed_mentions` for a ping.
pub fn ping_parts(ping: &Ping) -> (String, Value) {
    match ping {
        Ping::None => (String::new(), json!({ "parse": [] })),
        Ping::Everyone => ("@everyone".into(), json!({ "parse": ["everyone"] })),
        Ping::Role(id) => (format!("<@&{id}>"), json!({ "parse": [], "roles": [id] })),
        Ping::User(id) => (format!("<@{id}>"), json!({ "parse": [], "users": [id] })),
    }
}

pub(crate) fn discord_time(at: DateTime<Utc>) -> String {
    let t = at.timestamp();
    format!("<t:{t}:T> (<t:{t}:R>)")
}

fn payload(ping: &Ping, mut embed: Value) -> Value {
    if embed.get("color").map(Value::is_null).unwrap_or(false)
        && let Some(obj) = embed.as_object_mut()
    {
        obj.remove("color");
    }
    let (content, allowed) = ping_parts(ping);
    json!({ "content": content, "embeds": [embed], "allowed_mentions": allowed })
}

pub fn biome_started(biome: &str, at: DateTime<Utc>, link: Option<&str>, ping: &Ping, rare: bool) -> Value {
    let name = biomes::canonical_name(biome);
    let mut desc = format!("**Started:** {}", discord_time(at));
    if let Some(d) = biomes::lookup(&name).and_then(|b| b.duration_s) {
        let ends = at.timestamp() + d as i64;
        desc.push_str(&format!("\n**Ends:** ~<t:{ends}:R>"));
    }
    if let Some(link) = link {
        desc.push_str(&format!("\n**[Join Server]({link})**"));
    }
    let title = if rare { format!("{name} has started! (rare biome)") } else { format!("{name} started") };
    payload(
        ping,
        json!({
            "title": title,
            "description": desc,
            "color": color_value(biomes::color_of(&name)),
            "thumbnail": { "url": biomes::icon_url(&name) },
            "footer": footer(),
            "timestamp": at.to_rfc3339(),
        }),
    )
}

pub fn biome_ended(biome: &str, started: DateTime<Utc>, at: DateTime<Utc>) -> Value {
    let name = biomes::canonical_name(biome);
    let dur = (at - started).num_seconds().max(0) as u64;
    payload(
        &Ping::None,
        json!({
            "title": format!("{name} ended"),
            "description": format!("**Lasted:** {}\n**Ended:** {}", fmt_duration(dur), discord_time(at)),
            "color": color_value(biomes::color_of(&name)),
            "thumbnail": { "url": biomes::icon_url(&name) },
            "footer": footer(),
            "timestamp": at.to_rfc3339(),
        }),
    )
}

pub fn merchant(name: &str, at: DateTime<Utc>, link: Option<&str>, ping: &Ping, via_ocr: bool) -> Value {
    let mut desc = format!("**Detected:** {}", discord_time(at));
    if let Some(link) = link {
        desc.push_str(&format!("\n**[Join Server]({link})**"));
    }
    desc.push_str(if via_ocr { "\n*Detected from chat (OCR)*" } else { "\n*Detected from Roblox logs*" });
    let mut embed = json!({
        "title": format!("{name} has arrived!"),
        "description": desc,
        "color": merchants::embed_color(name),
        "footer": footer(),
        "timestamp": at.to_rfc3339(),
    });
    if via_ocr {
        embed["image"] = json!({ "url": "attachment://screenshot.png" });
    }
    payload(ping, embed)
}

pub fn aura(
    display: &str,
    rarity: Option<u64>,
    biome: Option<&str>,
    at: DateTime<Utc>,
    ping: &Ping,
    with_image: bool,
) -> Value {
    let mut desc = String::new();
    match rarity {
        Some(r) => desc.push_str(&format!("**Rarity:** {}", fmt_rarity(r))),
        None => desc.push_str("**Rarity:** unknown"),
    }
    if let Some(b) = biome {
        desc.push_str(&format!("\n**Biome:** {}", biomes::canonical_name(b)));
    }
    desc.push_str(&format!("\n**Equipped:** {}", discord_time(at)));
    let mut embed = json!({
        "title": format!("Aura rolled: {display}"),
        "description": desc,
        "color": 0xffffff,
        "footer": footer(),
        "timestamp": at.to_rfc3339(),
    });
    if with_image {
        embed["image"] = json!({ "url": "attachment://screenshot.png" });
    }
    payload(ping, embed)
}

pub fn status(title: &str, description: &str, color: u32, with_image: bool) -> Value {
    let mut embed = json!({
        "title": title,
        "description": description,
        "color": color,
        "footer": footer(),
        "timestamp": Utc::now().to_rfc3339(),
    });
    if with_image {
        embed["image"] = json!({ "url": "attachment://screenshot.png" });
    }
    payload(&Ping::None, embed)
}

/// Eden's message in the chat. `with_image`: a picture of the chat is attached.
pub fn eden(at: DateTime<Utc>, ping: &Ping, with_image: bool) -> Value {
    let leaves = at.timestamp() + 30 * 60;
    let mut embed = json!({
        "title": "Eden has appeared in The Limbo!",
        "description": format!("**Detected:** {}\n**Leaves:** ~<t:{leaves}:R>\n*Detected from chat (OCR)*", discord_time(at)),
        "color": 0x6a4dff,
        "footer": footer(),
        "timestamp": at.to_rfc3339(),
    });
    if with_image {
        embed["image"] = json!({ "url": "attachment://screenshot.png" });
    }
    payload(ping, embed)
}

/// `fields`: (title, text). Discord takes at most 1024 characters per text.
pub fn summary(title: &str, description: &str, fields: &[(&str, String)]) -> Value {
    let field = |(name, text): &(&str, String)| {
        let mut value: String = text.chars().take(1024).collect();
        if value.len() < text.len() {
            value = value.chars().take(1021).collect::<String>() + "...";
        }
        json!({ "name": name, "value": value, "inline": false })
    };
    payload(
        &Ping::None,
        json!({
            "title": title,
            "description": description,
            "color": STATUS_GREY,
            "fields": fields.iter().map(field).collect::<Vec<_>>(),
            "footer": footer(),
            "timestamp": Utc::now().to_rfc3339(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> DateTime<Utc> {
        DateTime::from_timestamp(1_793_656_516, 0).unwrap()
    }

    #[test]
    fn biome_payload_with_link_and_everyone() {
        let v = biome_started("GLITCHED", t(), Some("https://example.com/link"), &Ping::Everyone, true);
        assert_eq!(v["content"], "@everyone");
        assert_eq!(v["allowed_mentions"]["parse"][0], "everyone");
        let e = &v["embeds"][0];
        assert_eq!(e["color"], 0x65ff65);
        assert_eq!(e["thumbnail"]["url"], "https://keylens-website.web.app/biomes/GLITCHED.png");
        assert!(e["description"].as_str().unwrap().contains("[Join Server](https://example.com/link)"));
        assert!(e["title"].as_str().unwrap().starts_with("Glitched"));
    }

    #[test]
    fn role_ping_and_null_color() {
        let v = biome_started("NORMAL", t(), None, &Ping::Role("42".into()), false);
        assert_eq!(v["content"], "<@&42>");
        assert_eq!(v["allowed_mentions"]["roles"][0], "42");
        assert!(v["embeds"][0].get("color").is_none());
        let v = biome_started("NULL", t(), None, &Ping::User("7".into()), false);
        assert_eq!(v["embeds"][0]["color"], 0x010101);
        assert_eq!(v["content"], "<@7>");
    }

    #[test]
    fn merchant_and_aura() {
        let v = merchant("Jester", t(), None, &Ping::None, false);
        assert_eq!(v["embeds"][0]["color"], 0xA352FF);
        assert_eq!(v["content"], "");
        let v = aura("Gaze", Some(977_000_000), Some("GRAVEYARD"), t(), &Ping::None, false);
        assert!(v["embeds"][0]["description"].as_str().unwrap().contains("1 in 977,000,000"));
    }
}
