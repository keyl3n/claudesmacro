//! Deletes old screenshots of problems and reel recordings from the logs folder, which would grow without end. (The
//! daily logs are limited where they're written.)

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Screenshot,
    Reel,
}

/// When the macro made this file, if it's one of its own: `<name>-<time>-<why>.png` or `fishing-reel-<time>`, with a
/// time like `20261222-230537`. Anything else in the folder isn't touched.
fn made_at(name: &str) -> Option<(Kind, &str)> {
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let is_time = |s: &str| {
        s.len() == 15 && s.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() })
    };
    if let Some(time) = name.strip_prefix("fishing-reel-")
        && is_time(time)
    {
        return Some((Kind::Reel, time));
    }
    let stem = name.strip_suffix(".png")?;
    (1..stem.len().saturating_sub(16)).find_map(|i| {
        let (before, rest) = (stem.get(..i)?, stem.get(i..)?);
        let (time, why) = (rest.get(1..16)?, rest.get(16..)?);
        let ok = rest.starts_with('-') && is_time(time) && why.starts_with('-') && plain(before) && plain(&why[1..]);
        ok.then_some((Kind::Screenshot, time))
    })
}

/// The names to delete so that the newest `keep` of this kind are left. 0 keeps all.
fn too_old(names: &[String], kind: Kind, keep: usize) -> Vec<&str> {
    let mut all: Vec<(&str, &str)> = names
        .iter()
        .filter_map(|n| made_at(n).filter(|(k, _)| *k == kind).map(|(_, time)| (time, n.as_str())))
        .collect();
    if keep == 0 || all.len() <= keep {
        return Vec::new();
    }
    all.sort();
    all.truncate(all.len() - keep);
    all.into_iter().map(|(_, n)| n).collect()
}

/// Delete a recording. A folder with anything in it that the macro didn't put there stays.
fn delete_reel(dir: &Path) -> bool {
    let own = |n: &str| n == "readings.txt" || (n.starts_with('f') && n.ends_with(".png"));
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    let files: Vec<_> = entries.flatten().collect();
    if !files.iter().all(|f| own(&f.file_name().to_string_lossy()) && f.file_type().is_ok_and(|t| t.is_file())) {
        return false;
    }
    files.iter().for_each(|f| _ = std::fs::remove_file(f.path()));
    std::fs::remove_dir(dir).is_ok()
}

/// Delete what's too old in `dir`. Returns how many screenshots and recordings that were.
pub fn run(dir: &Path, keep_screenshots: u32, keep_reels: u32) -> (usize, usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return (0, 0) };
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for e in entries.flatten() {
        let Ok(name) = e.file_name().into_string() else { continue };
        match e.file_type() {
            Ok(t) if t.is_file() => files.push(name),
            Ok(t) if t.is_dir() => folders.push(name),
            _ => {}
        }
    }
    let shots = too_old(&files, Kind::Screenshot, keep_screenshots as usize);
    let reels = too_old(&folders, Kind::Reel, keep_reels as usize);
    (
        shots.into_iter().filter(|n| std::fs::remove_file(dir.join(n)).is_ok()).count(),
        reels.into_iter().filter(|n| delete_reel(&dir.join(n))).count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_macros_own_files_count() {
        for name in [
            "fishing-20261222-230537-no-dialog.png",
            "fishing-shop-20261222-230537-not-found.png",
            "merchant-20261222-230537-after-teleport.png",
        ] {
            assert_eq!(made_at(name), Some((Kind::Screenshot, "20261222-230537")), "{name}");
        }
        assert_eq!(made_at("fishing-reel-20261222-230537"), Some((Kind::Reel, "20261222-230537")));
        for name in [
            "macro.2026-12-22.log",
            "notes.txt",
            "my screenshot.png",
            "Screenshot 20261222-230537-x.png",
            "fishing-20261222-230537.png",
            "20261222-230537-a.png",
            "fishing-reel-20261222-230537-keep",
            "fishing-20261222-2305377-no-dialog.png",
            "ähm-20261222-230537-no-dialog.png",
            "",
        ] {
            assert_eq!(made_at(name), None, "{name}");
        }
    }

    #[test]
    fn the_newest_are_kept_and_nothing_else_is_touched() {
        let dir = std::env::temp_dir().join(format!("claudesmacro-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("keep")).unwrap();
        let write = |name: &str| std::fs::write(dir.join(name), b"x").unwrap();
        for day in 1..=30 {
            write(&format!("fishing-202611{day:02}-120000-no-dialog.png"));
            let reel = format!("fishing-reel-202611{day:02}-120000");
            std::fs::create_dir(dir.join(&reel)).unwrap();
            write(&format!("{reel}/f000.png"));
            write(&format!("{reel}/readings.txt"));
        }
        // The oldest recording got a note of the user's.
        write("fishing-reel-20261101-120000/why.txt");
        for name in ["notes.txt", "aura.png", "macro.2026-11-01.log", "keep/fishing-20261101-120000-no-dialog.png"] {
            write(name);
        }
        assert_eq!(run(&dir, 25, 20), (5, 9));
        assert_eq!(run(&dir, 25, 20), (0, 0));
        assert_eq!(run(&dir, 0, 0), (0, 0));
        let exists = |name: &str| dir.join(name).exists();
        assert!(!exists("fishing-20261105-120000-no-dialog.png") && exists("fishing-20261106-120000-no-dialog.png"));
        assert!(!exists("fishing-reel-20261110-120000") && exists("fishing-reel-20261111-120000"));
        assert!(exists("fishing-reel-20261101-120000/f000.png"));
        for name in ["notes.txt", "aura.png", "macro.2026-11-01.log", "keep/fishing-20261101-120000-no-dialog.png"] {
            assert!(exists(name), "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
