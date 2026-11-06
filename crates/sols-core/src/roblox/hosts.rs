//! Merchant-detection "hosts trick" (J.JARAM `merchant_fix.py`, classic mode):
//! block `assetdelivery.roblox.com` and clear Roblox's asset cache, so the merchant animation
//! assets fail to download when a merchant spawns and the failure (with the asset id) is logged.
//!
//! Editing the hosts file needs administrator rights: the GUI re-launches itself elevated with
//! `--hosts apply|remove` (see [`crate::platform::elevate`]), which calls [`set_block`].

use std::path::PathBuf;

use anyhow::{Context, Result};

pub const DOMAIN: &str = "assetdelivery.roblox.com";
pub const MARKER_START: &str = "# CLAUDESMACRO MERCHANT FIX START";
pub const MARKER_END: &str = "# CLAUDESMACRO MERCHANT FIX END";

pub fn hosts_path() -> PathBuf {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("drivers").join("etc").join("hosts")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostsStatus {
    /// Our marked block is present.
    pub ours: bool,
    /// Some other (non-comment) line already blocks the domain.
    pub other: bool,
}

impl HostsStatus {
    pub fn active(&self) -> bool {
        self.ours || self.other
    }
}

fn read_hosts() -> Result<(bool, String)> {
    let bytes = std::fs::read(hosts_path()).context("reading the hosts file")?;
    let (bom, body) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => (true, rest),
        None => (false, &bytes[..]),
    };
    Ok((bom, String::from_utf8_lossy(body).into_owned()))
}

pub fn status_of(text: &str) -> HostsStatus {
    let ours = text.contains(MARKER_START) && text.contains(MARKER_END);
    let mut inside = false;
    let mut other = false;
    for line in text.lines() {
        let t = line.trim();
        if t == MARKER_START {
            inside = true;
            continue;
        }
        if t == MARKER_END {
            inside = false;
            continue;
        }
        if inside || t.starts_with('#') {
            continue;
        }
        if t.split_whitespace().skip(1).any(|h| h.eq_ignore_ascii_case(DOMAIN)) {
            other = true;
        }
    }
    HostsStatus { ours, other }
}

pub fn status() -> HostsStatus {
    read_hosts().map(|(_, t)| status_of(&t)).unwrap_or_default()
}

/// Remove our block from `text` and optionally append a fresh one.
pub fn rewrite(text: &str, enabled: bool) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if t == MARKER_START {
            inside = true;
            continue;
        }
        if t == MARKER_END {
            inside = false;
            continue;
        }
        if !inside {
            out.push(line);
        }
    }
    while out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        out.pop();
    }
    let mut s = out.join("\r\n");
    if enabled {
        if !s.is_empty() {
            s.push_str("\r\n\r\n");
        }
        s.push_str(MARKER_START);
        s.push_str("\r\n0.0.0.0 ");
        s.push_str(DOMAIN);
        s.push_str("\r\n:: ");
        s.push_str(DOMAIN);
        s.push_str("\r\n");
        s.push_str(MARKER_END);
    }
    s.push_str("\r\n");
    s
}

/// Apply or remove the block (requires admin). Backs up the original hosts file once.
pub fn set_block(enabled: bool) -> Result<()> {
    let path = hosts_path();
    let (bom, text) = read_hosts()?;
    let backup = path.with_file_name("hosts.claudesmacro.bak");
    if !backup.exists() {
        std::fs::copy(&path, &backup).context("backing up the hosts file")?;
    }
    let new_text = rewrite(&text, enabled);
    let mut bytes = Vec::with_capacity(new_text.len() + 3);
    if bom {
        bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    bytes.extend_from_slice(new_text.as_bytes());
    std::fs::write(&path, bytes).context("writing the hosts file (administrator rights required)")?;
    flush_dns();
    Ok(())
}

pub fn flush_dns() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("ipconfig.exe").arg("/flushdns").creation_flags(CREATE_NO_WINDOW).status();
}

/// Delete Roblox's persistent asset cache (`%LOCALAPPDATA%\Roblox\rbx-storage\*` and
/// `rbx-storage.db*`). Roblox must be closed. Returns the number of entries removed.
pub fn clear_rbx_storage() -> Result<usize> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).context("LOCALAPPDATA not set")?;
    let roblox = base.join("Roblox");
    let mut removed = 0;
    let storage = roblox.join("rbx-storage");
    if let Ok(entries) = std::fs::read_dir(&storage) {
        for e in entries.flatten() {
            let p = e.path();
            let ok = if p.is_dir() { std::fs::remove_dir_all(&p).is_ok() } else { std::fs::remove_file(&p).is_ok() };
            if ok {
                removed += 1;
            }
        }
    }
    for name in ["rbx-storage.db", "rbx-storage.db-wal", "rbx-storage.db-shm"] {
        if std::fs::remove_file(roblox.join(name)).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_adds_and_removes_block() {
        let original = "# comment\r\n127.0.0.1 localhost\r\n";
        let on = rewrite(original, true);
        assert!(status_of(&on).ours);
        assert!(!status_of(&on).other);
        assert!(on.contains("0.0.0.0 assetdelivery.roblox.com"));
        let off = rewrite(&on, false);
        assert_eq!(off, "# comment\r\n127.0.0.1 localhost\r\n");
        assert!(!status_of(&off).active());
        // Re-applying does not duplicate the block.
        assert_eq!(rewrite(&on, true).matches(MARKER_START).count(), 1);
        // Foreign entries are detected.
        assert!(status_of("0.0.0.0 assetdelivery.roblox.com\n").other);
        assert!(!status_of("# 0.0.0.0 assetdelivery.roblox.com\n").other);
    }
}
