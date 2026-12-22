//! Permission to use the input devices.
//!
//! `/dev/uinput` and `/dev/input/event*` belong to root. A udev rule hands them to whoever is
//! logged in at the computer (`uaccess`, as with sound cards and game controllers), so the macro
//! itself never runs as root. It is written by this program started with `--input-access apply`,
//! through the system's password prompt.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// `uaccess` is acted on in `73-seat-late.rules`, so the name has to sort before that.
const RULE_FILE: &str = "etc/udev/rules.d/70-claudesmacro-input.rules";

const RULE: &str = r#"# Lets the user logged in at this computer use ClaudesMacro on Wayland: the first rule is for
# pressing keys and moving the mouse, the second one for its hotkeys. Every program of that user
# can then do the same. Delete this file and restart the computer to take it back.
KERNEL=="uinput", SUBSYSTEM=="misc", OPTIONS+="static_node=uinput", TAG+="uaccess"
KERNEL=="event*", SUBSYSTEM=="input", TAG+="uaccess"
"#;

pub fn is_installed() -> bool {
    Path::new("/").join(RULE_FILE).exists()
}

fn write_rule(root: &Path, on: bool) -> io::Result<()> {
    let path = root.join(RULE_FILE);
    if on {
        std::fs::create_dir_all(path.parent().expect("the rule file is in a folder"))?;
        return std::fs::write(path, RULE);
    }
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The elevated helper. `mode` is "apply" or "remove"; returns the process exit code.
pub fn run_helper(mode: &str) -> i32 {
    let on = match mode {
        "apply" => true,
        "remove" => false,
        _ => return 2,
    };
    if let Err(e) = write_rule(Path::new("/"), on) {
        eprintln!("/{RULE_FILE}: {e}");
        return 1;
    }
    let run = |program: &str, args: &[&str]| {
        let done = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).status();
        if !done.is_ok_and(|s| s.success()) {
            eprintln!("{program} {} failed", args.join(" "));
        }
    };
    if on {
        run("modprobe", &["uinput"]);
    }
    // Apply it to the devices that are already there.
    run("udevadm", &["control", "--reload"]);
    run("udevadm", &["trigger", "--subsystem-match=input", "--subsystem-match=misc"]);
    run("udevadm", &["settle", "--timeout=5"]);
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_removes_the_rule() {
        let root = std::env::temp_dir().join(format!("claudesmacro-udev-{}", std::process::id()));
        write_rule(&root, false).unwrap(); // nothing there yet
        write_rule(&root, true).unwrap();
        let text = std::fs::read_to_string(root.join(RULE_FILE)).unwrap();
        assert_eq!(text.lines().filter(|l| l.contains(r#"TAG+="uaccess""#)).count(), 2);
        write_rule(&root, false).unwrap();
        assert!(!root.join(RULE_FILE).exists());
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(run_helper("nonsense"), 2);
    }
}
