//! Everything that talks to Roblox: logs, processes, launching, hosts-file merchant trick, FFlags.

pub mod fflags;
pub mod hosts;
pub mod interpreter;
pub mod launcher;
pub mod links;
pub mod logs;
pub mod parser;
pub mod process;
pub mod replay;

/// Process name of the Roblox client.
#[cfg(windows)]
pub const ROBLOX_EXE: &str = "RobloxPlayerBeta.exe";
#[cfg(target_os = "macos")]
pub const ROBLOX_EXE: &str = "RobloxPlayer";
/// On Linux the client is Sober (<https://sober.vinegarhq.org>), which runs the Roblox client in
/// a Flatpak sandbox.
#[cfg(target_os = "linux")]
pub const ROBLOX_EXE: &str = "sober";

/// Sober's Flatpak application id.
#[cfg(target_os = "linux")]
pub const SOBER_APP_ID: &str = "org.vinegarhq.Sober";

/// The current user's home directory (Linux and macOS).
#[cfg(unix)]
pub(crate) fn home_dir() -> std::path::PathBuf {
    std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("/"))
}

/// Sober's data folder: `~/.var/app/org.vinegarhq.Sober/data/sober`.
#[cfg(target_os = "linux")]
pub(crate) fn sober_data_dir() -> std::path::PathBuf {
    home_dir().join(".var").join("app").join(SOBER_APP_ID).join("data").join("sober")
}
