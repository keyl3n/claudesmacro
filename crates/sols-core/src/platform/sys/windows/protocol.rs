//! Finding the program that should open a `roblox://` link and starting it directly.
//!
//! Opening the link through the shell (`ShellExecuteW`) follows the user's default app for the
//! `roblox` link type. Installing Roblox from the Microsoft Store makes the Store app that default,
//! even when the desktop client or a bootstrapper (Bloxstrap, Fishstrap, ...) is installed and is
//! what the browser uses for `roblox-player:` links. So the handler is looked up here: the
//! registered command for `roblox` / `roblox-player` links (skipping Store apps), then known
//! bootstrapper installs, then the desktop client itself.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::core::{HSTRING, PCWSTR};

/// Bootstrappers that install to `%LOCALAPPDATA%\<name>\<name>.exe` and take `-player "<link>"`.
const BOOTSTRAPPERS: &[&str] = &["Fishstrap", "Bloxstrap", "Voidstrap"];

/// A program that opens Roblox links: its exe and a command-line template where `%1` is the link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handler {
    pub exe: PathBuf,
    /// Arguments after the exe, with `%1` where the link goes.
    pub args: String,
    /// Where it was found, for the log.
    pub source: String,
}

impl Handler {
    /// Short name for the log, e.g. "Fishstrap" or "Roblox".
    pub fn name(&self) -> String {
        let stem = self.exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if stem.eq_ignore_ascii_case("RobloxPlayerBeta") || stem.eq_ignore_ascii_case("RobloxPlayerLauncher") {
            "Roblox".into()
        } else {
            stem
        }
    }

    fn command_line_args(&self, url: &str) -> String {
        if self.args.contains("%1") {
            self.args.replace("%1", url)
        } else {
            format!("{} \"{url}\"", self.args).trim().to_string()
        }
    }
}

/// Read a string value from the registry (`None` for the key's default value).
fn reg_value(root: HKEY, subkey: &str, value: Option<&str>) -> Option<String> {
    let key = HSTRING::from(subkey);
    let name = value.map(HSTRING::from);
    let name_ptr = name.as_ref().map(|n| PCWSTR(n.as_ptr())).unwrap_or(PCWSTR::null());
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            root,
            &key,
            name_ptr,
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if r.is_err() {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]).trim_end_matches('\0').trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Split a registered `shell\open\command` into exe and arguments.
pub fn split_command(cmd: &str) -> Option<(PathBuf, String)> {
    let cmd = cmd.trim();
    let (exe, rest) = if let Some(stripped) = cmd.strip_prefix('"') {
        let end = stripped.find('"')?;
        (&stripped[..end], &stripped[end + 1..])
    } else {
        // Unquoted: take everything up to ".exe" so a path with spaces still works.
        let lower = cmd.to_lowercase();
        let end = lower.find(".exe").map(|i| i + 4).unwrap_or_else(|| cmd.find(' ').unwrap_or(cmd.len()));
        (&cmd[..end], &cmd[end..])
    };
    let exe = exe.trim();
    if exe.is_empty() {
        return None;
    }
    Some((PathBuf::from(exe), rest.trim().to_string()))
}

/// Store (packaged) apps live under WindowsApps and can't be started by path; skip them.
fn is_store_app(exe: &Path) -> bool {
    exe.to_string_lossy().to_lowercase().contains("\\windowsapps\\")
}

fn usable(exe: &Path) -> bool {
    !is_store_app(exe) && exe.is_file()
}

fn handler_from_class(class: &str) -> Option<Handler> {
    if class.to_lowercase().starts_with("appx") {
        return None;
    }
    let cmd = reg_value(HKEY_CLASSES_ROOT, &format!("{class}\\shell\\open\\command"), None)?;
    let (exe, args) = split_command(&cmd)?;
    usable(&exe).then(|| Handler { exe, args, source: format!("registered handler for {class}") })
}

/// Registered handlers, best first: the user's default app for `roblox-player` links (what the
/// browser opens), then the `roblox` and `roblox-player` link registrations themselves.
fn registered_handlers() -> Vec<Handler> {
    let mut classes = Vec::new();
    for scheme in ["roblox-player", "roblox"] {
        if let Some(progid) = reg_value(
            HKEY_CURRENT_USER,
            &format!("Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\{scheme}\\UserChoice"),
            Some("ProgId"),
        ) {
            classes.push(progid);
        }
    }
    classes.push("roblox".into());
    classes.push("roblox-player".into());
    let mut out: Vec<Handler> = Vec::new();
    for class in classes {
        if let Some(h) = handler_from_class(&class)
            && !out.iter().any(|o| o.exe == h.exe)
        {
            out.push(h);
        }
    }
    out
}

/// Bootstrappers installed in their default folder (in case their link registration is gone).
fn installed_bootstrappers() -> Vec<Handler> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    BOOTSTRAPPERS
        .iter()
        .map(|name| local.join(name).join(format!("{name}.exe")))
        .filter(|exe| usable(exe))
        .map(|exe| Handler { exe, args: "-player \"%1\"".into(), source: "installed bootstrapper".into() })
        .collect()
}

/// The desktop Roblox client: the newest `Versions\*\RobloxPlayerBeta.exe`.
fn installed_client() -> Option<Handler> {
    let mut roots = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Roblox").join("Versions"));
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(pf) = std::env::var_os(var) {
            roots.push(PathBuf::from(pf).join("Roblox").join("Versions"));
        }
    }
    roots
        .iter()
        .filter_map(|root| std::fs::read_dir(root).ok())
        .flatten()
        .flatten()
        .map(|e| e.path().join("RobloxPlayerBeta.exe"))
        .filter(|exe| usable(exe))
        .max_by_key(|exe| exe.metadata().and_then(|m| m.modified()).ok())
        .map(|exe| Handler { exe, args: "\"%1\"".into(), source: "installed Roblox client".into() })
}

/// Every program that could open a Roblox link, best first.
pub fn roblox_handlers() -> Vec<Handler> {
    let mut out = registered_handlers();
    for h in installed_bootstrappers().into_iter().chain(installed_client()) {
        if !out.iter().any(|o| o.exe == h.exe) {
            out.push(h);
        }
    }
    out
}

/// Open a `roblox://` link with the desktop client or bootstrapper (never the Store app).
/// Returns the name of the program used.
pub fn open_roblox_link(url: &str) -> Result<String> {
    let handlers = roblox_handlers();
    if handlers.is_empty() {
        bail!("no Roblox client or bootstrapper (Bloxstrap, Fishstrap, ...) found; install Roblox from roblox.com");
    }
    let mut last_err = None;
    for h in &handlers {
        let args = h.command_line_args(url);
        let mut cmd = Command::new(&h.exe);
        cmd.raw_arg(&args);
        if let Some(dir) = h.exe.parent() {
            cmd.current_dir(dir);
        }
        match cmd.spawn().with_context(|| format!("starting {}", h.exe.display())) {
            Ok(_) => return Ok(format!("{} ({})", h.name(), h.source)),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_quoted_and_unquoted() {
        assert_eq!(
            split_command(r#""C:\Users\A\AppData\Local\Fishstrap\Fishstrap.exe" -player "%1""#),
            Some((PathBuf::from(r"C:\Users\A\AppData\Local\Fishstrap\Fishstrap.exe"), r#"-player "%1""#.into()))
        );
        assert_eq!(
            split_command(r"C:\Program Files (x86)\Roblox\Versions\v1\RobloxPlayerBeta.exe %1"),
            Some((PathBuf::from(r"C:\Program Files (x86)\Roblox\Versions\v1\RobloxPlayerBeta.exe"), "%1".into()))
        );
    }

    #[test]
    fn link_goes_into_args() {
        let h = Handler { exe: PathBuf::from("x.exe"), args: r#"-player "%1""#.into(), source: String::new() };
        assert_eq!(h.command_line_args("roblox://a&b"), r#"-player "roblox://a&b""#);
        let h = Handler { exe: PathBuf::from("x.exe"), args: String::new(), source: String::new() };
        assert_eq!(h.command_line_args("roblox://a"), r#""roblox://a""#);
        assert!(is_store_app(Path::new(r"C:\Program Files\WindowsApps\ROBLOX\RobloxPlayerBeta.exe")));
    }

    /// Prints what this machine would use (run with --nocapture --ignored).
    #[test]
    #[ignore]
    fn show_handlers() {
        for h in roblox_handlers() {
            println!("{} | {} | {} | {}", h.name(), h.source, h.exe.display(), h.args);
        }
    }
}
