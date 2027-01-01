//! Small shared helpers: data directory, atomic file writes, time formatting.

use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::de::DeserializeOwned;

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

/// A file the macro saved earlier.
pub enum Saved<T> {
    Read(T),
    /// There's none yet.
    Missing,
    /// It's there but can't be read. It was put aside (see [`take_broken_files`]), so saving doesn't destroy it.
    Broken,
}

impl<T: Default> Saved<T> {
    pub fn or_default(self) -> T {
        match self {
            Saved::Read(v) => v,
            _ => T::default(),
        }
    }
}

#[derive(Default)]
struct Broken {
    /// What to tell the user.
    messages: Vec<String>,
    /// Files that couldn't be put aside either. They're never written to.
    keep: Vec<PathBuf>,
}

static BROKEN: Mutex<Broken> = Mutex::new(Broken { messages: Vec::new(), keep: Vec::new() });

/// Messages about files that couldn't be read since the last call.
pub fn take_broken_files() -> Vec<String> {
    std::mem::take(&mut BROKEN.lock().messages)
}

/// Read a JSON file. One that's damaged is renamed to `<name>.broken-<time>`.
pub fn load_saved<T: DeserializeOwned>(path: &Path) -> Saved<T> {
    let mut tries = 0;
    let why = loop {
        match std::fs::read_to_string(path) {
            // Some editors put a byte order mark in front.
            Ok(text) => match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
                Ok(v) => return Saved::Read(v),
                Err(e) => break e.to_string(),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Saved::Missing,
            // Another program, such as a backup, may have it open for a moment.
            Err(_) if tries < 3 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => break e.to_string(),
        }
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut broken = BROKEN.lock();
    if broken.keep.iter().any(|p| p == path) {
        return Saved::Broken;
    }
    let aside = path.with_file_name(format!("{name}.broken-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    let message = if std::fs::rename(path, &aside).is_ok() {
        let aside = aside.display();
        format!("{name} couldn't be read ({why}), so the macro starts without it. The damaged file is kept as {aside}.")
    } else {
        broken.keep.push(path.to_path_buf());
        format!(
            "{} couldn't be read ({why}), so the macro goes on without it, and doesn't save to it until it's started \
             again.",
            path.display()
        )
    };
    broken.messages.push(message);
    Saved::Broken
}

/// Write a file atomically: write to `<path>.tmp`, flush, then rename over the target.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if BROKEN.lock().keep.iter().any(|p| p == path) {
        return Err(std::io::Error::other("the file there couldn't be read, so it isn't overwritten"));
    }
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

/// Run `f` until it returns, and start it again after a crash: soon after the first one, later and later if it keeps
/// crashing. `crashed` hears how often that happened in the last hour, and how long the wait is.
pub fn keep_running(pause: impl Fn(usize) -> Duration, crashed: impl Fn(usize, Duration), f: impl Fn()) {
    let mut crashes: Vec<Instant> = Vec::new();
    while std::panic::catch_unwind(AssertUnwindSafe(&f)).is_err() {
        crashes.retain(|t| t.elapsed() < Duration::from_secs(60 * 60));
        crashes.push(Instant::now());
        let wait = pause(crashes.len());
        crashed(crashes.len(), wait);
        std::thread::sleep(wait);
    }
}

/// The wait after the nth crash within an hour.
pub fn crash_pause(n: usize) -> Duration {
    Duration::from_secs([5, 30, 2 * 60].get(n.saturating_sub(1)).copied().unwrap_or(10 * 60))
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
    fn a_crashed_part_starts_again() {
        use std::cell::{Cell, RefCell};
        let (runs, heard) = (Cell::new(0), RefCell::new(Vec::new()));
        let pause = |n: usize| Duration::from_millis(n as u64);
        keep_running(
            pause,
            |n, wait| heard.borrow_mut().push((n, wait)),
            || {
                runs.set(runs.get() + 1);
                assert!(runs.get() > 2, "crash {}", runs.get());
            },
        );
        assert_eq!(runs.get(), 3);
        assert_eq!(*heard.borrow(), [(1, pause(1)), (2, pause(2))]);
        assert_eq!([1, 2, 3, 4, 50].map(|n| crash_pause(n).as_secs()), [5, 30, 120, 600, 600]);
    }

    #[test]
    fn a_damaged_file_is_put_aside() {
        let dir = std::env::temp_dir().join(format!("claudesmacro-saved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.json");
        assert!(matches!(load_saved::<Vec<u32>>(&path), Saved::Missing));
        atomic_write(&path, "\u{feff}[1, 2]".as_bytes()).unwrap();
        assert_eq!(load_saved::<Vec<u32>>(&path).or_default(), [1, 2]);
        atomic_write(&path, b"[1, 2").unwrap();
        assert!(matches!(load_saved::<Vec<u32>>(&path), Saved::Broken));
        // What the macro saves from now on doesn't touch the old one.
        atomic_write(&path, b"[3]").unwrap();
        assert_eq!(load_saved::<Vec<u32>>(&path).or_default(), [3]);
        let kept: Vec<PathBuf> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).filter(|p| *p != path).collect();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].file_name().unwrap().to_string_lossy().starts_with("config.json.broken-"));
        assert_eq!(std::fs::read(&kept[0]).unwrap(), b"[1, 2");
        let told = take_broken_files();
        assert!(told.iter().any(|m| m.contains("config.json.broken-")), "{told:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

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
