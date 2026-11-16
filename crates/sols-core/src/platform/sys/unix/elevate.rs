//! Run this executable as root with arguments and wait for it — used for hosts-file edits.
//!
//! Linux asks through polkit (`pkexec`), macOS through the system's own administrator prompt
//! (`osascript ... with administrator privileges`).

use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// Quote for a POSIX shell: wrap in single quotes, with each `'` written as `'\''`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Quote for an AppleScript string literal.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) fn applescript_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Re-launch the current exe as root with `args` (split on spaces); returns its exit code.
/// A dismissed password prompt returns an error.
pub fn run_self_elevated(args: &str) -> Result<u32> {
    let exe = std::env::current_exe().context("locating the executable")?;
    let args: Vec<&str> = args.split_whitespace().collect();

    #[cfg(target_os = "macos")]
    let status = {
        let mut shell = shell_quote(&exe.to_string_lossy());
        for a in &args {
            shell.push(' ');
            shell.push_str(&shell_quote(a));
        }
        let script = format!("do shell script {} with administrator privileges", applescript_quote(&shell));
        Command::new("/usr/bin/osascript").args(["-e", &script]).stdout(Stdio::null()).stderr(Stdio::null()).status()
    };
    #[cfg(not(target_os = "macos"))]
    let status = Command::new("pkexec").arg(&exe).args(&args).stdout(Stdio::null()).stderr(Stdio::null()).status();

    let status = match status {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!(
            "no way to ask for administrator permission was found; run this in a terminal instead: sudo {} {}",
            exe.display(),
            args.join(" ")
        ),
        Err(e) => return Err(e).context("asking for administrator permission"),
    };
    match status.code() {
        // pkexec: 126 = the prompt was dismissed, 127 = not authorized / no agent to ask with.
        Some(126 | 127) if cfg!(not(target_os = "macos")) => bail!("administrator permission was not granted"),
        // osascript reports a cancelled prompt (and a failing script) as exit code 1.
        Some(1) if cfg!(target_os = "macos") => bail!("administrator permission was not granted, or the change failed"),
        Some(code) => Ok(code as u32),
        None => bail!("the elevated helper was killed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("/Apps/Claude's Macro"), r"'/Apps/Claude'\''s Macro'");
        assert_eq!(applescript_quote(r#"a "b" \c"#), r#""a \"b\" \\c""#);
    }
}
