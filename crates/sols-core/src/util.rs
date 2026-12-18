//! Small shared helpers: data directory, atomic file writes, time formatting.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// The running executable. Looked up once: an update moves this file away while the app still runs,
/// and Linux would then answer with the new place.
pub fn exe_path() -> Option<&'static Path> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| std::env::current_exe().ok()).as_deref()
}

/// Directory containing the running executable (falls back to the current directory).
pub fn exe_dir() -> PathBuf {
    exe_path().and_then(Path::parent).unwrap_or(Path::new(".")).to_path_buf()
}

static DATA_DIR_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

/// Override the data directory (used by tests).
pub fn set_data_dir(path: PathBuf) {
    let _ = DATA_DIR_OVERRIDE.set(path);
}

/// Where settings, stats, paths and logs go when nothing overrides it: `<exe dir>/data`.
///
/// A macOS app bundle is the exception. The bundle is signed and macOS may run a downloaded app
/// from a read-only copy, so its data lives in `~/Library/Application Support/ClaudesMacro`.
fn default_data_dir() -> PathBuf {
    let exe = exe_dir();
    #[cfg(target_os = "macos")]
    if exe.ancestors().any(|p| p.extension().is_some_and(|e| e == "app"))
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join("Library").join("Application Support").join(crate::APP_NAME);
    }
    exe.join("data")
}

/// The data directory (see [`default_data_dir`]), created on demand.
pub fn data_dir() -> PathBuf {
    let dir = DATA_DIR_OVERRIDE.get().cloned().unwrap_or_else(default_data_dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// A sub-directory of the data directory, created on demand.
pub fn data_subdir(name: &str) -> PathBuf {
    let dir = data_dir().join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Write a file atomically: write to `<path>.tmp`, flush, then rename over the target.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// Seconds since the Unix epoch.
pub fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Milliseconds since the Unix epoch.
pub fn unix_now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// "1h 02m 03s" / "2m 05s" / "7s".
pub fn fmt_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m {s:02}s")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

/// Lowercase and keep only ASCII alphanumerics (used for fuzzy-safe name comparisons).
pub fn norm_key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Format a rarity like "1 in 1,234,567".
pub fn fmt_rarity(n: u64) -> String {
    format!("1 in {}", group_thousands(n))
}

pub fn group_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(fmt_duration(7), "7s");
        assert_eq!(fmt_duration(125), "2m 05s");
        assert_eq!(fmt_duration(3723), "1h 02m 03s");
    }

    #[test]
    fn keys_and_numbers() {
        assert_eq!(norm_key(":Flushed:_Pumpkinity"), "flushedpumpkinity");
        assert_eq!(norm_key("Flushed : Pumpkinity"), "flushedpumpkinity");
        assert_eq!(group_thousands(1234567), "1,234,567");
        assert_eq!(fmt_rarity(999), "1 in 999");
    }
}
