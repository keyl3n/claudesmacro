//! Finds the active Roblox client log and tails it.
//!
//! - Candidates: `*_Player_*.log` in the client's log folder, excluding `*CrashHandler*`
//!   (`%LOCALAPPDATA%\Roblox\logs` on Windows, `~/Library/Logs/Roblox` on macOS). Sober on Linux
//!   keeps its own log folder, where every `*.log` is a client log.
//! - Newest = filename session timestamp (`_20261105T215516Z_`), then modification time.
//! - First attach: the last few MB are returned as *backlog* (to seed state silently), then the
//!   tail continues from the end. Files that appear later are read from the start as live lines.
//! - Only complete `\n`-terminated lines are returned; partial lines are carried over.
//! - Truncation (size below offset) reopens the file.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const WARM_START_BYTES: u64 = 2 * 1024 * 1024;
const MAX_READ_PER_POLL: u64 = 8 * 1024 * 1024;
const RESCAN_EVERY: Duration = Duration::from_millis(1500);

/// Where the Roblox client writes its logs.
#[cfg(windows)]
pub fn logs_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("Roblox").join("logs")
}

/// Where the Roblox client writes its logs.
#[cfg(target_os = "macos")]
pub fn logs_dir() -> PathBuf {
    super::home_dir().join("Library").join("Logs").join("Roblox")
}

/// Where Sober writes the Roblox client's logs.
#[cfg(target_os = "linux")]
pub fn logs_dir() -> PathBuf {
    super::sober_data_dir().join("sober_logs")
}

/// Is this file name a client log? Roblox names them `<version>_<time>_Player_<id>_last.log`;
/// Sober's folder holds nothing but client logs, whatever they are called.
pub fn is_client_log(name: &str) -> bool {
    let lower = name.to_lowercase();
    if !lower.ends_with(".log") || lower.contains("crashhandler") {
        return false;
    }
    lower.contains("_player_") || cfg!(target_os = "linux")
}

fn session_stamp(name: &str) -> Option<String> {
    // ..._20261105T215516Z_...
    let bytes = name.as_bytes();
    if bytes.len() < 17 {
        return None;
    }
    for i in 0..=bytes.len() - 17 {
        let s = &bytes[i..i + 17];
        if s[0] == b'_'
            && s[9] == b'T'
            && s[16] == b'Z'
            && s[1..9].iter().all(u8::is_ascii_digit)
            && s[10..16].iter().all(u8::is_ascii_digit)
        {
            return Some(String::from_utf8_lossy(&s[1..16]).into_owned());
        }
    }
    None
}

/// Newest client log in `dir`.
pub fn find_latest_log(dir: &Path) -> Option<PathBuf> {
    newest_logs(dir, 1).pop()
}

/// The newest `n` client logs in `dir`, newest first.
fn newest_logs(dir: &Path, n: usize) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(String, SystemTime, PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        // Sober's `latest.log` may be a link to its newest log, which is in the folder too.
        if !is_client_log(&name) || e.file_type().is_ok_and(|t| t.is_symlink()) {
            continue;
        }
        let mtime = e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        let stamp = session_stamp(&name).unwrap_or_default();
        found.push((stamp, mtime, e.path()));
    }
    found.sort_by(|a, b| (&b.0, b.1).cmp(&(&a.0, a.1)));
    found.into_iter().take(n).map(|f| f.2).collect()
}

/// Does the end of one of the newest logs have a line that `known` accepts? Reads the newest first.
pub fn any_recent_line(dir: &Path, known: impl Fn(&str) -> bool) -> bool {
    newest_logs(dir, 5).iter().any(|path| {
        let Ok(mut file) = File::open(path) else { return false };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let mut end = Vec::new();
        let read = file
            .seek(SeekFrom::Start(len.saturating_sub(WARM_START_BYTES)))
            .and_then(|_| file.take(WARM_START_BYTES).read_to_end(&mut end));
        read.is_ok() && String::from_utf8_lossy(&end).lines().any(&known)
    })
}

#[derive(Default, Debug)]
pub struct TailBatch {
    /// Set when the tailer switched to a different log file during this poll.
    pub new_file: Option<PathBuf>,
    /// Old lines read once at first attach (seed state only, do not notify).
    pub backlog: Vec<String>,
    /// New lines.
    pub lines: Vec<String>,
}

pub struct LogTailer {
    dir: PathBuf,
    path: Option<PathBuf>,
    file: Option<File>,
    offset: u64,
    carry: Vec<u8>,
    last_scan: Option<Instant>,
    attached_once: bool,
}

impl LogTailer {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, path: None, file: None, offset: 0, carry: Vec::new(), last_scan: None, attached_once: false }
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn attach(&mut self, path: PathBuf, batch: &mut TailBatch) {
        self.file = None;
        self.carry.clear();
        self.offset = 0;
        let Ok(file) = File::open(&path) else {
            return;
        };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        self.file = Some(file);
        self.path = Some(path.clone());
        batch.new_file = Some(path);
        if !self.attached_once {
            // First attach: read the tail as backlog, then continue from the end.
            self.attached_once = true;
            let start = len.saturating_sub(WARM_START_BYTES);
            self.offset = start;
            let mut lines = Vec::new();
            self.read_new(len, &mut lines);
            if start > 0 && !lines.is_empty() {
                lines.remove(0); // first line is probably partial
            }
            batch.backlog = lines;
        }
    }

    fn read_new(&mut self, len: u64, out: &mut Vec<String>) {
        let Some(file) = self.file.as_mut() else { return };
        if len <= self.offset {
            return;
        }
        let to_read = (len - self.offset).min(MAX_READ_PER_POLL);
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut buf = vec![0u8; to_read as usize];
        let mut read = 0usize;
        while read < buf.len() {
            match file.read(&mut buf[read..]) {
                Ok(0) => break,
                Ok(n) => read += n,
                Err(_) => break,
            }
        }
        buf.truncate(read);
        self.offset += read as u64;
        let mut data = std::mem::take(&mut self.carry);
        data.extend_from_slice(&buf);
        let mut start = 0usize;
        for (i, b) in data.iter().enumerate() {
            if *b == b'\n' {
                let mut line = &data[start..i];
                if line.last() == Some(&b'\r') {
                    line = &line[..line.len() - 1];
                }
                if !line.is_empty() {
                    out.push(String::from_utf8_lossy(line).into_owned());
                }
                start = i + 1;
            }
        }
        self.carry = data[start..].to_vec();
        if self.carry.len() > 1024 * 1024 {
            self.carry.clear(); // absurdly long line; drop it
        }
    }

    /// Is the log at our path another file now (the old one was renamed and a new one started)?
    fn replaced(&self) -> bool {
        #[cfg(unix)]
        if let (Some(path), Some(file)) = (&self.path, &self.file)
            && let (Ok(now), Ok(open)) = (std::fs::metadata(path), file.metadata())
        {
            use std::os::unix::fs::MetadataExt;
            return (now.dev(), now.ino()) != (open.dev(), open.ino());
        }
        false
    }

    /// Check for a newer log and read any new complete lines.
    pub fn poll(&mut self) -> TailBatch {
        let mut batch = TailBatch::default();
        let rescan = self.last_scan.map(|t| t.elapsed() >= RESCAN_EVERY).unwrap_or(true);
        if rescan || self.file.is_none() {
            self.last_scan = Some(Instant::now());
            if let Some(latest) = find_latest_log(&self.dir)
                && (self.path.as_deref() != Some(latest.as_path()) || self.replaced())
            {
                let first = !self.attached_once;
                self.attach(latest, &mut batch);
                if !first {
                    // A log created after we started watching: everything in it is new.
                    let len = self.file.as_ref().and_then(|f| f.metadata().ok()).map(|m| m.len()).unwrap_or(0);
                    self.read_new(len, &mut batch.lines);
                    return batch;
                }
            }
        }
        let len = match self.file.as_ref().and_then(|f| f.metadata().ok()) {
            Some(m) => m.len(),
            None => return batch,
        };
        if len < self.offset {
            // Truncated/replaced: restart from the beginning.
            self.offset = 0;
            self.carry.clear();
        }
        self.read_new(len, &mut batch.lines);
        batch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn stamps() {
        assert_eq!(
            session_stamp("0.745.0.7451137_20261105T215516Z_Player_82EFA_last.log").as_deref(),
            Some("20261105T215516")
        );
        assert_eq!(session_stamp("nothing.log"), None);
    }

    #[test]
    fn tails_complete_lines_and_rotation() {
        let dir = std::env::temp_dir().join(format!("sols-tail-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p1 = dir.join("0.1_20260101T000000Z_Player_AAAA_last.log");
        std::fs::write(&p1, b"old1\nold2\n").unwrap();
        let mut t = LogTailer::new(dir.clone());
        let b = t.poll();
        assert_eq!(b.backlog, vec!["old1", "old2"]);
        assert!(b.lines.is_empty());
        {
            let mut f = std::fs::OpenOptions::new().append(true).open(&p1).unwrap();
            f.write_all(b"new1\npart").unwrap();
        }
        assert_eq!(t.poll().lines, vec!["new1"]);
        {
            let mut f = std::fs::OpenOptions::new().append(true).open(&p1).unwrap();
            f.write_all(b"ial\r\n").unwrap();
        }
        assert_eq!(t.poll().lines, vec!["partial"]);
        // A newer session log appears: read from its start as live lines.
        let p2 = dir.join("0.1_20260102T000000Z_Player_BBBB_last.log");
        std::fs::write(&p2, b"second1\n").unwrap();
        t.last_scan = None;
        let b = t.poll();
        assert_eq!(b.new_file.as_deref(), Some(p2.as_path()));
        assert_eq!(b.lines, vec!["second1"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn looks_for_a_line_in_the_newest_logs() {
        let dir = std::env::temp_dir().join(format!("sols-tail-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!any_recent_line(&dir, |_| true));
        for day in 1..=7 {
            let text = format!("day {day}\n");
            std::fs::write(dir.join(format!("0.1_2026010{day}T000000Z_Player_AAAA_last.log")), text).unwrap();
        }
        assert!(any_recent_line(&dir, |l| l == "day 7"));
        assert!(any_recent_line(&dir, |l| l == "day 3"));
        // Too old.
        assert!(!any_recent_line(&dir, |l| l == "day 2"));
        assert!(find_latest_log(&dir).unwrap().to_string_lossy().contains("20260107"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Sober's folder: dated logs, and maybe a `latest.log` that's a link to the newest or that is
    /// renamed when the next one starts.
    #[cfg(target_os = "linux")]
    #[test]
    fn sober_latest_log() {
        let dir = std::env::temp_dir().join(format!("sols-tail-sober-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dated = dir.join("2026-12-21_10-00-00.log");
        std::fs::write(&dated, b"a\n").unwrap();
        std::os::unix::fs::symlink(&dated, dir.join("latest.log")).unwrap();
        assert_eq!(find_latest_log(&dir).as_deref(), Some(dated.as_path()));
        let _ = std::fs::remove_dir_all(&dir);

        std::fs::create_dir_all(&dir).unwrap();
        let latest = dir.join("latest.log");
        std::fs::write(&latest, b"old\n").unwrap();
        let mut t = LogTailer::new(dir.clone());
        assert_eq!(t.poll().backlog, vec!["old"]);
        let renamed = dir.join("2026-12-21_10-00-00.log");
        std::fs::rename(&latest, &renamed).unwrap();
        let old = SystemTime::now() - Duration::from_secs(60);
        std::fs::File::options().write(true).open(&renamed).unwrap().set_modified(old).unwrap();
        std::fs::write(&latest, b"new1\nnew2\n").unwrap();
        t.last_scan = None;
        let b = t.poll();
        assert_eq!(b.new_file.as_deref(), Some(latest.as_path()));
        assert_eq!(b.lines, vec!["new1", "new2"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
