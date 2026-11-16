//! Process discovery and control: `/proc` on Linux, libproc on macOS, signals on both.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    /// The executable's name (`comm`; Linux cuts it off at 15 characters).
    pub name: String,
}

/// A process, identified by its id. Unix has no handle that pins a process, so a process id
/// reused by an unrelated process would be mistaken for the old one; the callers only keep a
/// handle for a moment.
pub struct ProcessHandle {
    pub pid: u32,
}

impl ProcessHandle {
    pub fn open(pid: u32) -> Option<Self> {
        let h = Self { pid };
        h.is_alive().then_some(h)
    }

    pub fn is_alive(&self) -> bool {
        // Signal 0 only checks that the process exists. EPERM means it does, under another user.
        let exists = unsafe { libc::kill(self.pid as libc::pid_t, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        // A killed process stays in the table (as a zombie) until its parent collects it.
        exists && !os::is_zombie(self.pid)
    }

    pub fn creation_time(&self) -> Option<SystemTime> {
        os::start_time(self.pid)
    }

    pub fn exe_path(&self) -> Option<PathBuf> {
        os::exe_path(self.pid)
    }

    pub fn terminate(&self) -> bool {
        unsafe { libc::kill(self.pid as libc::pid_t, libc::SIGKILL) == 0 }
    }
}

pub fn list_processes() -> Vec<ProcInfo> {
    os::list_processes()
}

/// Seconds (with a fraction) since the Unix epoch as a time.
fn epoch_plus(secs: f64) -> Option<SystemTime> {
    (secs.is_finite() && secs > 0.0).then(|| UNIX_EPOCH + Duration::from_secs_f64(secs))
}

#[cfg(target_os = "linux")]
mod os {
    use super::*;

    /// (state, start time in clock ticks since boot) from the text of `/proc/<pid>/stat`.
    /// The process name (field 2) is in parentheses and may itself contain spaces and
    /// parentheses, so the fields are counted from the last `)`.
    pub(super) fn parse_stat(stat: &str) -> Option<(char, u64)> {
        let rest = &stat[stat.rfind(')')? + 1..];
        let mut fields = rest.split_whitespace();
        let state = fields.next()?.chars().next()?;
        // `state` was field 3; the start time is field 22.
        let start = fields.nth(18)?.parse().ok()?;
        Some((state, start))
    }

    fn stat(pid: u32) -> Option<(char, u64)> {
        parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
    }

    /// Boot time (seconds since the epoch) from `/proc/stat`.
    fn boot_time() -> Option<u64> {
        let text = std::fs::read_to_string("/proc/stat").ok()?;
        text.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()
    }

    pub fn is_zombie(pid: u32) -> bool {
        matches!(stat(pid), Some(('Z' | 'X', _)))
    }

    pub fn start_time(pid: u32) -> Option<SystemTime> {
        let (_, ticks) = stat(pid)?;
        let per_sec = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let per_sec = if per_sec > 0 { per_sec as f64 } else { 100.0 };
        epoch_plus(boot_time()? as f64 + ticks as f64 / per_sec)
    }

    pub fn exe_path(pid: u32) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{pid}/exe")).ok()
    }

    pub fn list_processes() -> Vec<ProcInfo> {
        let Ok(entries) = std::fs::read_dir("/proc") else { return Vec::new() };
        entries
            .flatten()
            .filter_map(|e| {
                let pid: u32 = e.file_name().to_str()?.parse().ok()?;
                let name = std::fs::read_to_string(e.path().join("comm")).ok()?;
                Some(ProcInfo { pid, name: name.trim_end().to_string() })
            })
            .collect()
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn stat_fields() {
            let line = "4242 (so) ber) S 1 4242 4242 0 -1 4194560 1 2 3 4 5 6 7 8 20 0 9 0 123456 1000 10 rest";
            assert_eq!(super::parse_stat(line), Some(('S', 123456)));
            assert_eq!(super::parse_stat("1 (x) Z"), None);
            assert_eq!(super::parse_stat("garbage"), None);
        }
    }
}

#[cfg(target_os = "macos")]
mod os {
    use super::*;
    use std::ffi::c_void;

    fn bsd_info(pid: u32) -> Option<libc::proc_bsdinfo> {
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let got = unsafe {
            libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, &mut info as *mut _ as *mut c_void, size)
        };
        (got == size).then_some(info)
    }

    pub fn is_zombie(pid: u32) -> bool {
        bsd_info(pid).is_some_and(|i| i.pbi_status == libc::SZOMB)
    }

    pub fn start_time(pid: u32) -> Option<SystemTime> {
        let info = bsd_info(pid)?;
        epoch_plus(info.pbi_start_tvsec as f64 + info.pbi_start_tvusec as f64 / 1e6)
    }

    pub fn exe_path(pid: u32) -> Option<PathBuf> {
        let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let n = unsafe { libc::proc_pidpath(pid as libc::c_int, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) };
        (n > 0).then(|| PathBuf::from(String::from_utf8_lossy(&buf[..n as usize]).into_owned()))
    }

    fn name(pid: libc::c_int) -> Option<String> {
        let mut buf = [0u8; 256];
        let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) };
        (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
    }

    pub fn list_processes() -> Vec<ProcInfo> {
        // With no buffer the call returns how many processes there are; leave room for new ones.
        let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
        if count <= 0 {
            return Vec::new();
        }
        let mut pids = vec![0 as libc::c_int; count as usize + 64];
        let bytes = (pids.len() * std::mem::size_of::<libc::c_int>()) as libc::c_int;
        let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr() as *mut c_void, bytes) };
        if got <= 0 {
            return Vec::new();
        }
        pids.truncate((got as usize).min(pids.len()));
        pids.into_iter()
            .filter(|pid| *pid > 0)
            .filter_map(|pid| Some(ProcInfo { pid: pid as u32, name: name(pid)? }))
            .collect()
    }
}
