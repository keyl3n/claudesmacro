//! Process discovery and control via ToolHelp32 + process handles (no polling of every process'
//! details like sysinfo does).

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_TIMEOUT};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::core::PWSTR;

use super::ROBLOX_EXE;

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub name: String,
}

pub fn list_processes() -> Vec<ProcInfo> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                out.push(ProcInfo {
                    pid: entry.th32ProcessID,
                    name: String::from_utf16_lossy(&entry.szExeFile[..len]),
                });
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

pub fn find_pids(exe_name: &str) -> Vec<u32> {
    list_processes().into_iter().filter(|p| p.name.eq_ignore_ascii_case(exe_name)).map(|p| p.pid).collect()
}

pub fn roblox_pids() -> Vec<u32> {
    find_pids(ROBLOX_EXE)
}

pub fn roblox_running() -> bool {
    !roblox_pids().is_empty()
}

/// An open handle to a process (closed on drop).
pub struct ProcessHandle {
    handle: HANDLE,
    pub pid: u32,
}

// SAFETY: a process HANDLE is a kernel object handle usable from any thread.
unsafe impl Send for ProcessHandle {}
unsafe impl Sync for ProcessHandle {}

fn filetime_to_system(ft: FILETIME) -> Option<SystemTime> {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    if ticks == 0 {
        return None;
    }
    // 100 ns ticks since 1601-01-01.
    let secs_since_1601 = ticks / 10_000_000;
    let nanos = (ticks % 10_000_000) * 100;
    let unix_secs = secs_since_1601.checked_sub(11_644_473_600)?;
    Some(UNIX_EPOCH + Duration::new(unix_secs, nanos as u32))
}

impl ProcessHandle {
    pub fn open(pid: u32) -> Option<Self> {
        unsafe {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid)
                .ok()
                .or_else(|| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid).ok())
                .map(|handle| Self { handle, pid })
        }
    }

    pub fn is_alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle, 0) == WAIT_TIMEOUT }
    }

    pub fn creation_time(&self) -> Option<SystemTime> {
        let mut c = FILETIME::default();
        let mut e = FILETIME::default();
        let mut k = FILETIME::default();
        let mut u = FILETIME::default();
        unsafe { GetProcessTimes(self.handle, &mut c, &mut e, &mut k, &mut u).ok()? };
        filetime_to_system(c)
    }

    pub fn exe_path(&self) -> Option<PathBuf> {
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        unsafe {
            QueryFullProcessImageNameW(self.handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size).ok()?;
        }
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..size as usize])))
    }

    pub fn terminate(&self) -> bool {
        unsafe { TerminateProcess(self.handle, 1).is_ok() }
    }
}

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Terminate every RobloxPlayerBeta.exe (Fishstrap is left running). Returns how many were killed.
pub fn kill_roblox() -> usize {
    let mut n = 0;
    for pid in roblox_pids() {
        if let Some(h) = ProcessHandle::open(pid)
            && h.terminate()
        {
            n += 1;
        }
    }
    n
}

/// The newest running Roblox client (by creation time).
pub fn newest_roblox() -> Option<ProcessHandle> {
    roblox_pids()
        .into_iter()
        .filter_map(ProcessHandle::open)
        .filter(|h| h.is_alive())
        .max_by_key(|h| h.creation_time().unwrap_or(UNIX_EPOCH))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_conversion() {
        // 2026-11-05T21:55:16Z = 1_793_656_516 unix seconds.
        let unix = 1_793_656_516u64;
        let ticks = (unix + 11_644_473_600) * 10_000_000;
        let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        let t = filetime_to_system(ft).unwrap();
        assert_eq!(t.duration_since(UNIX_EPOCH).unwrap().as_secs(), unix);
    }

    #[test]
    fn lists_own_process() {
        let me = std::process::id();
        assert!(list_processes().iter().any(|p| p.pid == me));
        let h = ProcessHandle::open(me).unwrap();
        assert!(h.is_alive());
        assert!(h.creation_time().is_some());
        assert!(h.exe_path().is_some());
    }
}
