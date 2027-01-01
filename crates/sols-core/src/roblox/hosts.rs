//! Merchant-detection "hosts trick" (J.JARAM `merchant_fix.py`, classic mode):
//! block `assetdelivery.roblox.com` and clear Roblox's asset cache, so the merchant animation
//! assets fail to download when a merchant spawns and the failure (with the asset id) is logged.
//!
//! Editing the hosts file needs administrator rights: the GUI re-launches itself elevated with
//! `--hosts apply|remove` (see [`crate::platform::elevate`]), which calls [`set_block`].
//!
//! The trick was worked out on the Windows client. The hosts file and the cache are handled the
//! same way on macOS and Linux (Sober's sandbox uses the system's hosts file), but nobody has
//! confirmed that those clients log the failed download the same way.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub const DOMAIN: &str = "assetdelivery.roblox.com";
pub const MARKER_START: &str = "# CLAUDESMACRO MERCHANT FIX START";
pub const MARKER_END: &str = "# CLAUDESMACRO MERCHANT FIX END";

/// Line ending the hosts file is written with.
const EOL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

#[cfg(windows)]
pub fn hosts_path() -> PathBuf {
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("drivers").join("etc").join("hosts")
}

#[cfg(unix)]
pub fn hosts_path() -> PathBuf {
    PathBuf::from("/etc/hosts")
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

/// Is this a line that blocks the domain and nothing else, like the ones in the macro's block?
fn blocks_only_domain(line: &str) -> bool {
    let mut words = line.split_whitespace();
    words.next().is_some_and(|ip| !ip.starts_with('#'))
        && words.next().is_some_and(|host| host.eq_ignore_ascii_case(DOMAIN))
        && words.next().is_none()
}

/// The lines of the hosts file, each with whether it's the macro's: its marks, and the lines for the domain between
/// them. If a mark is missing, because somebody edited the file, those right next to the other one count. Anything else
/// is somebody else's, also inside the block.
fn lines(text: &str) -> Vec<(&str, bool)> {
    let lines: Vec<&str> = text.lines().collect();
    let is = |i: usize, mark: &str| lines[i].trim() == mark;
    let is_mark = |i: usize| is(i, MARKER_START) || is(i, MARKER_END);
    let mut ours: Vec<bool> = (0..lines.len()).map(is_mark).collect();
    let marks: Vec<usize> = (0..lines.len()).filter(|&i| is_mark(i)).collect();
    for (n, &mark) in marks.iter().enumerate() {
        let next = marks.get(n + 1).copied();
        if is(mark, MARKER_START) {
            let whole = next.is_some_and(|i| is(i, MARKER_END));
            for i in mark + 1..next.unwrap_or(lines.len()) {
                if blocks_only_domain(lines[i]) {
                    ours[i] = true;
                } else if !whole {
                    break;
                }
            }
        } else if n == 0 || is(marks[n - 1], MARKER_END) {
            for i in (0..mark).rev().take_while(|&i| blocks_only_domain(lines[i])) {
                ours[i] = true;
            }
        }
    }
    lines.into_iter().zip(ours).collect()
}

pub fn status_of(text: &str) -> HostsStatus {
    let mut status = HostsStatus::default();
    for (line, ours) in lines(text) {
        let t = line.trim();
        if !t.starts_with('#') && t.split_whitespace().skip(1).any(|h| h.eq_ignore_ascii_case(DOMAIN)) {
            if ours { status.ours = true } else { status.other = true }
        }
    }
    status
}

pub fn status() -> HostsStatus {
    read_hosts().map(|(_, t)| status_of(&t)).unwrap_or_default()
}

/// Remove our block from `text` and optionally append a fresh one.
pub fn rewrite(text: &str, enabled: bool) -> String {
    let mut out: Vec<&str> = lines(text).into_iter().filter(|(_, ours)| !ours).map(|(line, _)| line).collect();
    while out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        out.pop();
    }
    let mut s = out.join(EOL);
    if enabled {
        if !s.is_empty() {
            s.push_str(EOL);
            s.push_str(EOL);
        }
        for line in [MARKER_START.to_string(), format!("0.0.0.0 {DOMAIN}"), format!(":: {DOMAIN}")] {
            s.push_str(&line);
            s.push_str(EOL);
        }
        s.push_str(MARKER_END);
    }
    s.push_str(EOL);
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

#[cfg(windows)]
pub fn flush_dns() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("ipconfig.exe").arg("/flushdns").creation_flags(CREATE_NO_WINDOW).status();
}

/// Best effort: a system without one of these tools has no cache of that kind to flush.
#[cfg(unix)]
pub fn flush_dns() {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let commands: &[&[&str]] = &[&["dscacheutil", "-flushcache"], &["killall", "-HUP", "mDNSResponder"]];
    #[cfg(not(target_os = "macos"))]
    let commands: &[&[&str]] = &[&["resolvectl", "flush-caches"]];
    for cmd in commands {
        let _ = Command::new(cmd[0]).args(&cmd[1..]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

/// Folders that hold Roblox's `rbx-storage` asset cache.
#[cfg(windows)]
fn storage_roots() -> Result<Vec<PathBuf>> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).context("LOCALAPPDATA not set")?;
    Ok(vec![base.join("Roblox")])
}

/// Folders that hold Roblox's `rbx-storage` asset cache. Where exactly the macOS client and Sober
/// keep it isn't documented, so their data folders are searched for it.
#[cfg(unix)]
fn storage_roots() -> Result<Vec<PathBuf>> {
    #[cfg(target_os = "macos")]
    let base = super::home_dir().join("Library").join("Roblox");
    #[cfg(not(target_os = "macos"))]
    let base = super::home_dir().join(".var").join("app").join(super::SOBER_APP_ID);
    let mut roots = Vec::new();
    find_storage(&base, 6, &mut roots);
    if roots.is_empty() {
        anyhow::bail!("no rbx-storage folder was found in {}", base.display());
    }
    Ok(roots)
}

/// Collect the folders in `dir` (at most `depth` levels down) that contain `rbx-storage`.
#[cfg_attr(windows, allow(dead_code))]
fn find_storage(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let entries: Vec<_> = entries.flatten().collect();
    if entries.iter().any(|e| e.file_name().to_string_lossy().starts_with("rbx-storage")) {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    for e in entries {
        // `file_type` does not follow symlinks, so a link can't lead the search out of the folder.
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            find_storage(&e.path(), depth - 1, out);
        }
    }
}

/// Delete Roblox's persistent asset cache (`rbx-storage\*` and `rbx-storage.db*`; on Windows they
/// are in `%LOCALAPPDATA%\Roblox`). Roblox must be closed. Returns the number of entries removed.
pub fn clear_rbx_storage() -> Result<usize> {
    Ok(storage_roots()?.iter().map(|roblox| clear_storage_in(roblox)).sum())
}

fn clear_storage_in(roblox: &Path) -> usize {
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
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_adds_and_removes_block() {
        let original = format!("# comment{EOL}127.0.0.1 localhost{EOL}");
        let on = rewrite(&original, true);
        assert!(status_of(&on).ours);
        assert!(!status_of(&on).other);
        assert!(on.contains("0.0.0.0 assetdelivery.roblox.com"));
        let off = rewrite(&on, false);
        assert_eq!(off, original);
        assert!(!status_of(&off).active());
        // Re-applying does not duplicate the block.
        assert_eq!(rewrite(&on, true).matches(MARKER_START).count(), 1);
        // Foreign entries are detected.
        assert!(status_of("0.0.0.0 assetdelivery.roblox.com\n").other);
        assert!(!status_of("# 0.0.0.0 assetdelivery.roblox.com\n").other);
    }

    /// Somebody edited the file by hand. Their entries have to survive, whatever became of the marks.
    #[test]
    fn a_damaged_block_takes_nothing_else_with_it() {
        let file = |lines: &[&str]| lines.iter().map(|l| format!("{l}{EOL}")).collect::<String>();
        let (v4, v6) = ("0.0.0.0 assetdelivery.roblox.com", ":: assetdelivery.roblox.com");
        let (own, nas) = ("127.0.0.1 localhost", "192.168.1.5 nas.local");
        let clean = file(&[own, nas]);
        for damaged in [
            // No end mark, no start mark, a start mark of its own before the whole block.
            file(&[own, MARKER_START, v4, v6, nas]),
            file(&[own, v4, v6, MARKER_END, nas]),
            file(&[own, MARKER_START, v4, v6, nas, MARKER_START, v4, v6, MARKER_END]),
            // An entry was put into the block.
            file(&[own, MARKER_START, v4, nas, v6, MARKER_END]),
        ] {
            assert_eq!(status_of(&damaged), HostsStatus { ours: true, other: false }, "{damaged}");
            assert_eq!(rewrite(&damaged, false), clean, "{damaged}");
            let on = rewrite(&damaged, true);
            assert_eq!(on, rewrite(&clean, true), "{damaged}");
            assert_eq!(rewrite(&on, false), clean);
        }
        // A line for the domain that isn't next to a mark was there before the macro.
        let theirs = file(&[v4, own, MARKER_START, v4, v6, nas]);
        assert_eq!(rewrite(&theirs, false), file(&[v4, own, nas]));
        assert_eq!(status_of(&theirs), HostsStatus { ours: true, other: true });
    }

    #[test]
    fn finds_and_clears_the_cache() {
        let dir = std::env::temp_dir().join(format!("sols-storage-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let roblox = dir.join("a").join("b");
        std::fs::create_dir_all(roblox.join("rbx-storage").join("ab")).unwrap();
        std::fs::write(roblox.join("rbx-storage").join("ab").join("cdef"), b"x").unwrap();
        std::fs::write(roblox.join("rbx-storage.db"), b"x").unwrap();
        std::fs::write(roblox.join("keep.txt"), b"x").unwrap();
        let mut roots = Vec::new();
        find_storage(&dir, 6, &mut roots);
        assert_eq!(roots, vec![roblox.clone()]);
        let mut shallow = Vec::new();
        find_storage(&dir, 1, &mut shallow);
        assert!(shallow.is_empty());
        assert_eq!(clear_storage_in(&roblox), 2);
        assert!(roblox.join("keep.txt").exists());
        assert!(roblox.join("rbx-storage").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
