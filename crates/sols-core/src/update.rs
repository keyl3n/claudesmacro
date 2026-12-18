//! Updating ClaudesMacro itself from its GitHub releases.
//!
//! 1. [`check`] compares the running version with the published releases.
//! 2. [`download`] gets the new version's file for this system, checks it, and unpacks it into a
//!    folder next to the program.
//! 3. [`Staged::install`] swaps the two. The running program keeps working: its file is only moved.
//! 4. [`Installed::restart`] starts the new version, after the app has closed.
//!
//! The swapped-out version is deleted by the next start ([`clean_up`]), because Windows can't delete
//! a program that is still running.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use reqwest::blocking::Client;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const RELEASES: &str = "https://api.github.com/repos/keyl3n/claudesmacro/releases?per_page=100";
/// Every release's page and files are under this.
const GITHUB: &str = "https://github.com/";

/// How the name of this system's file in a release ends (see `.github/workflows/build.yml`).
#[cfg(windows)]
const FILE_SUFFIX: Option<&str> = Some("-win-x64.exe");
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const FILE_SUFFIX: Option<&str> = Some("-linux-x64.tar.gz");
#[cfg(target_os = "macos")]
const FILE_SUFFIX: Option<&str> = Some("-macos-universal.zip");
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", target_arch = "x86_64"))))]
const FILE_SUFFIX: Option<&str> = None;

/// A release as GitHub describes it.
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    published_at: Option<DateTime<Utc>>,
    assets: Vec<ReleaseFile>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ReleaseFile {
    name: String,
    pub size: u64,
    /// "sha256:..."
    digest: Option<String>,
    browser_download_url: String,
}

/// A newer version than the running one.
#[derive(Clone, Debug)]
pub struct Update {
    pub version: Version,
    pub published: Option<DateTime<Utc>>,
    /// The release's page.
    pub url: String,
    /// What's new in every version after the running one, newest first.
    pub news: Vec<News>,
    /// `None` when the release has nothing for this system.
    pub file: Option<ReleaseFile>,
}

#[derive(Clone, Debug)]
pub struct News {
    pub version: Version,
    pub highlights: Vec<String>,
}

/// The newest release, if it is newer than the running version.
pub fn check(http: &Client) -> Result<Option<Update>> {
    let current = Version::parse(crate::APP_VERSION).context("This program's version couldn't be read")?;
    let response = http.get(RELEASES).header("Accept", "application/vnd.github+json").send().map_err(unreachable)?;
    match response.status().as_u16() {
        200 => {}
        403 | 429 => bail!("GitHub got too many requests from your network. Try again in an hour"),
        code => bail!("GitHub answered with error {code}"),
    }
    let releases: Vec<Release> = response.json().context("GitHub's list of releases couldn't be read")?;
    Ok(find_update(releases, &current, FILE_SUFFIX))
}

fn unreachable(e: reqwest::Error) -> anyhow::Error {
    tracing::warn!("update: {:#}", anyhow!(e));
    anyhow!("GitHub couldn't be reached. Check your internet connection")
}

fn find_update(releases: Vec<Release>, current: &Version, suffix: Option<&str>) -> Option<Update> {
    let mut newer: Vec<(Version, Release)> = releases
        .into_iter()
        .filter(|r| !r.draft && r.html_url.starts_with(GITHUB))
        .filter_map(|r| Some((Version::parse(r.tag_name.trim_start_matches('v')).ok()?, r)))
        // Pre-releases are only offered to someone who already runs one.
        .filter(|(v, r)| v > current && (!current.pre.is_empty() || (!r.prerelease && v.pre.is_empty())))
        .collect();
    newer.sort_by(|(a, _), (b, _)| b.cmp(a));
    let news = newer
        .iter()
        .map(|(v, r)| News { version: v.clone(), highlights: highlights(r.body.as_deref().unwrap_or("")) })
        .collect();
    let (version, release) = newer.into_iter().next()?;
    let file = release
        .assets
        .into_iter()
        .find(|f| suffix.is_some_and(|s| f.name.ends_with(s)) && f.browser_download_url.starts_with(GITHUB));
    Some(Update { version, published: release.published_at, url: release.html_url, news, file })
}

/// The headlines of a release's notes. Those are a section of `changelogs.md`: a list whose main
/// entries start in bold, with details after the first sentence and in indented entries.
fn highlights(notes: &str) -> Vec<String> {
    let entries: Vec<&str> =
        notes.lines().filter_map(|l| l.strip_prefix("- ").or_else(|| l.strip_prefix("* "))).collect();
    let bold: Vec<&str> = entries.iter().copied().filter(|e| e.starts_with("**")).collect();
    let lines = if !bold.is_empty() {
        bold
    } else if !entries.is_empty() {
        entries
    } else {
        notes.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).take(3).collect()
    };
    lines.into_iter().map(first_sentence).filter(|s| !s.is_empty()).collect()
}

/// The first sentence as plain text, without the period.
fn first_sentence(markdown: &str) -> String {
    let text = markdown.replace("**", "").replace('`', "");
    let end = text
        .match_indices(['.', '!', '?'])
        .find(|(i, _)| {
            let word = text[..*i].rsplit([' ', '(']).next().unwrap_or("");
            // "e.g. " and "i.e. " don't end a sentence.
            text[i + 1..].starts_with(' ') && !matches!(word, "e.g" | "i.e" | "vs")
        })
        .map_or(text.len(), |(i, _)| i + 1);
    text[..end].trim().trim_end_matches(['.', ':']).to_string()
}

/// How far a download is, and the way to stop it.
#[derive(Default)]
pub struct Progress {
    done: AtomicU64,
    cancelled: AtomicBool,
}

impl Progress {
    /// Bytes downloaded so far.
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

/// A download that runs in the background.
pub struct Download {
    pub progress: Arc<Progress>,
    pub result: Receiver<Result<Staged, String>>,
}

/// A downloaded, checked and unpacked version that isn't in use yet.
#[derive(Debug)]
pub struct Staged {
    version: Version,
    /// What gets replaced.
    target: PathBuf,
    /// This download's own folder.
    dir: PathBuf,
    /// The new version, in `dir`.
    new: PathBuf,
}

/// The new version is in place; it runs from the next start on.
#[derive(Debug)]
pub struct Installed {
    pub version: Version,
    target: PathBuf,
    dir: PathBuf,
}

/// What an update replaces: the program, or on macOS the whole app bundle.
fn target() -> Result<PathBuf> {
    let exe = crate::util::exe_path().context("The program's own file wasn't found")?;
    #[cfg(target_os = "macos")]
    return exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
        .context("This copy isn't a ClaudesMacro.app, so it can't be replaced");
    #[cfg(not(target_os = "macos"))]
    Ok(exe.to_path_buf())
}

/// Where downloads are unpacked: next to the program, so that putting one in place is only a rename.
fn update_dir(target: &Path) -> PathBuf {
    target.with_file_name(".claudesmacro-update")
}

/// Download, check and unpack an update.
pub fn download(http: &Client, update: &Update, progress: &Progress) -> Result<Staged> {
    let file = update.file.as_ref().context("This release has no download for your system")?;
    let target = target()?;
    // A cancelled download may still be stopping, so each one gets its own folder.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!("{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let dir = update_dir(&target).join(name);
    std::fs::create_dir_all(&dir).with_context(|| {
        let folder = target.parent().unwrap_or(&target).display();
        format!("ClaudesMacro can't write to its own folder ({folder})")
    })?;
    let packed = dir.join("download");
    let new = fetch(http, file, &packed, progress).and_then(|()| unpack(&packed, &dir));
    match new {
        Ok(new) => Ok(Staged { version: update.version.clone(), target, dir, new }),
        Err(e) => {
            discard(&dir);
            Err(e)
        }
    }
}

/// Download `file` to `to` and compare it with the size and checksum GitHub has for it.
fn fetch(http: &Client, file: &ReleaseFile, to: &Path, progress: &Progress) -> Result<()> {
    let mut response = http.get(&file.browser_download_url).send().map_err(unreachable)?;
    if !response.status().is_success() {
        bail!("GitHub answered the download with error {}", response.status().as_u16());
    }
    let mut out = File::create(to).context("The download couldn't be saved")?;
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if progress.cancelled.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        let n = response.read(&mut buf).context("The download was interrupted")?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > file.size {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).context("The download couldn't be saved")?;
        progress.done.store(size, Ordering::Relaxed);
    }
    out.sync_all().context("The download couldn't be saved")?;
    if size != file.size {
        bail!("The download has the wrong size");
    }
    if let Some(want) = file.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !got.eq_ignore_ascii_case(want) {
            bail!("The download is damaged (its checksum doesn't match)");
        }
    }
    Ok(())
}

/// The Windows release is the program itself.
#[cfg(windows)]
fn unpack(packed: &Path, _dir: &Path) -> Result<PathBuf> {
    Ok(packed.to_path_buf())
}

#[cfg(unix)]
fn unpack(packed: &Path, dir: &Path) -> Result<PathBuf> {
    use std::process::Command;
    // `ditto` also restores what the app's signature covers.
    #[cfg(target_os = "macos")]
    let (mut command, inside) = (Command::new("/usr/bin/ditto"), "ClaudesMacro.app");
    #[cfg(target_os = "macos")]
    command.args(["-x", "-k"]).arg(packed).arg(dir);
    #[cfg(not(target_os = "macos"))]
    let (mut command, inside) = (Command::new("tar"), "ClaudesMacro/ClaudesMacro");
    #[cfg(not(target_os = "macos"))]
    command.arg("-xzf").arg(packed).arg("-C").arg(dir);
    let out = command.output().context("The download couldn't be unpacked")?;
    if !out.status.success() {
        bail!("The download couldn't be unpacked: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let new = dir.join(inside);
    if !new.exists() {
        bail!("The download doesn't contain {inside}");
    }
    Ok(new)
}

/// Delete a download's folder, and the folder around it if nothing else is in there.
fn discard(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    if let Some(parent) = dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

/// Virus scanners open new files for a moment, and Windows refuses to rename a file while they do.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = if cfg!(windows) { 10 } else { 1 };
    loop {
        tries -= 1;
        match std::fs::rename(from, to) {
            Err(e) if tries > 0 && e.kind() != std::io::ErrorKind::NotFound => {
                tracing::debug!("renaming {} failed, trying again: {e}", from.display());
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

impl Staged {
    /// Put the new version where the running one is. When that fails, everything is as it was before.
    pub fn install(self) -> Result<Installed> {
        let result = swap(&self.target, &self.new, &self.dir.join("previous"));
        if let Err(e) = result {
            // Not when the old version is still in there because it couldn't be moved back.
            if self.target.exists() {
                discard(&self.dir);
            }
            return Err(e);
        }
        Ok(Installed { version: self.version, target: self.target, dir: self.dir })
    }
}

/// Move `target` to `previous` and `new` to `target`; undo the first when the second fails.
fn swap(target: &Path, new: &Path, previous: &Path) -> Result<()> {
    rename(target, previous).with_context(|| format!("{} can't be replaced", target.display()))?;
    if let Err(e) = rename(new, target) {
        rename(previous, target)
            .with_context(|| format!("The old version couldn't be moved back. It's at {}", previous.display()))?;
        return Err(e).with_context(|| format!("{} can't be replaced", target.display()));
    }
    Ok(())
}

impl Installed {
    /// Start the new version. Only call this when the app has closed and released its
    /// single-instance lock. If the new version doesn't start, the old one is put back and started.
    pub fn restart(self) {
        let Err(e) = launch(&self.target) else { return };
        tracing::error!("update: v{} doesn't start, going back: {e:#}", self.version);
        match swap(&self.target, &self.dir.join("previous"), &self.dir.join("failed")) {
            Ok(()) => {
                if let Err(e) = launch(&self.target) {
                    tracing::error!("update: the old version doesn't start either: {e:#}");
                }
            }
            Err(e) => tracing::error!("update: {e:#}"),
        }
    }
}

fn launch(target: &Path) -> Result<()> {
    // Opened the way Finder does it, so the permissions belong to the app.
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("/usr/bin/open").arg("-n").arg(target).status()?;
        if !status.success() {
            bail!("open failed ({status})");
        }
    }
    #[cfg(not(target_os = "macos"))]
    std::process::Command::new(target).spawn()?;
    Ok(())
}

/// Delete what earlier updates left next to the program. Blocks while the previous version, which
/// started this one, is still closing.
pub fn clean_up() {
    if let Ok(target) = target() {
        clean_up_dir(&update_dir(&target), Duration::from_secs(20));
    }
}

fn clean_up_dir(dir: &Path, wait: Duration) {
    // Only what's there now: a download may start meanwhile.
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let give_up = std::time::Instant::now() + wait;
    for path in entries.flatten().map(|e| e.path()) {
        while let Err(e) = std::fs::remove_dir_all(&path) {
            if !path.exists() {
                break;
            }
            if std::time::Instant::now() >= give_up {
                tracing::warn!("update: {} couldn't be deleted: {e}", path.display());
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    let _ = std::fs::remove_dir(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn release(tag: &str, notes: &str) -> Release {
        let file = |suffix: &str| ReleaseFile {
            name: format!("ClaudesMacro-{tag}{suffix}"),
            size: 3,
            digest: None,
            browser_download_url: format!("{GITHUB}keyl3n/claudesmacro/releases/download/{tag}/file{suffix}"),
        };
        Release {
            tag_name: tag.into(),
            html_url: format!("{GITHUB}keyl3n/claudesmacro/releases/tag/{tag}"),
            body: Some(notes.into()),
            draft: false,
            prerelease: tag.contains('-'),
            published_at: None,
            assets: vec![file("-linux-x64.tar.gz"), file("-macos-universal.zip"), file("-win-x64.exe")],
        }
    }

    fn update_for(current: &str, tags: &[&str]) -> Option<Update> {
        let releases = tags.iter().map(|t| release(t, "- **Something.** More")).collect();
        find_update(releases, &Version::parse(current).unwrap(), Some("-win-x64.exe"))
    }

    fn news(u: &Update) -> Vec<String> {
        u.news.iter().map(|n| n.version.to_string()).collect()
    }

    #[test]
    fn finds_the_newest_release_and_everything_since() {
        let u = update_for("1.0.0", &["v0.8.6", "v1.9.0", "v1.10.0", "v1.0.0", "v1.0.1", "nightly"]).unwrap();
        assert_eq!(u.version, Version::new(1, 10, 0));
        assert_eq!(news(&u), ["1.10.0", "1.9.0", "1.0.1"]);
        assert!(u.url.ends_with("/tag/v1.10.0"));
        assert!(u.file.unwrap().browser_download_url.ends_with("/v1.10.0/file-win-x64.exe"));

        assert!(update_for("1.10.0", &["v1.10.0", "v1.9.0"]).is_none());
        assert!(update_for("2.0.0", &["v1.10.0"]).is_none());
        assert!(update_for("1.0.0", &[]).is_none());
    }

    #[test]
    fn pre_releases_are_only_for_those_who_run_one() {
        assert!(update_for("1.0.0", &["v1.0.0", "v1.1.0-beta.1"]).is_none());
        assert_eq!(news(&update_for("1.0.0", &["v1.2.0", "v1.1.0-beta.1"]).unwrap()), ["1.2.0"]);
        assert_eq!(news(&update_for("1.0.0-alpha", &["v1.0.0"]).unwrap()), ["1.0.0"]);
        assert_eq!(news(&update_for("1.0.0-alpha", &["v1.0.0-beta", "v0.8.6"]).unwrap()), ["1.0.0-beta"]);
        // Marked as a pre-release by hand, without a suffix in its version.
        let mut by_hand = release("v1.1.0", "");
        by_hand.prerelease = true;
        assert!(find_update(vec![by_hand], &Version::new(1, 0, 0), None).is_none());
    }

    #[test]
    fn skips_drafts_and_copes_without_a_file() {
        let mut draft = release("v3.0.0", "");
        draft.draft = true;
        let mut empty = release("v2.0.0", "");
        empty.assets.clear();
        let u = find_update(vec![draft, empty], &Version::new(1, 0, 0), Some("-win-x64.exe")).unwrap();
        assert_eq!(u.version, Version::new(2, 0, 0));
        assert!(u.file.is_none());
        let u = find_update(vec![release("v2.0.0", "")], &Version::new(1, 0, 0), None).unwrap();
        assert!(u.file.is_none());
    }

    #[test]
    fn reads_highlights() {
        let notes = "- **Merchants work, and Mari no longer gets \"Who are you?\".** Two bugs:\n\
                     \x20 - **Not this one.** It's a detail\n\
                     - **Interval items can be reordered** the same way (e.g. Void Coins), by dragging. Each keeps its timer\n\
                     - **There's a menu** with things you need:\n\
                     - Small print\n\
                     - **`/inventory`** is new in v0.8.0";
        assert_eq!(
            highlights(notes),
            [
                "Merchants work, and Mari no longer gets \"Who are you?\"",
                "Interval items can be reordered the same way (e.g. Void Coins), by dragging",
                "There's a menu with things you need",
                "/inventory is new in v0.8.0",
            ]
        );
        assert_eq!(highlights("- First. More\r\n- Second"), ["First", "Second"]);
        assert_eq!(highlights("# Title\n\nJust text. More text"), ["Just text"]);
        assert!(highlights("").is_empty());
    }

    /// Every version this project has released shows something in the update window.
    #[test]
    fn every_changelog_entry_has_highlights() {
        for section in include_str!("../../../changelogs.md").split("\n## ").skip(1) {
            let (version, notes) = section.split_once('\n').unwrap();
            let found = highlights(notes);
            assert!(!found.is_empty(), "{version}");
            assert!(found.iter().all(|h| !h.contains("**") && h.len() < 400), "{version}: {found:#?}");
        }
    }

    /// Serves `body` once and returns the file description for it.
    fn serve(body: &'static [u8], claimed_size: u64, digest: Option<String>) -> ReleaseFile {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let _ = stream.read(&mut [0u8; 2048]);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body);
        });
        ReleaseFile { name: "file".into(), size: claimed_size, digest, browser_download_url: url }
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sols-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn checks_the_download() {
        let dir = temp("fetch");
        let to = dir.join("download");
        let http = Client::new();
        let sha = |s: &str| Some(format!("sha256:{s}"));
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let get =
            |file: ReleaseFile, progress: &Progress| fetch(&http, &file, &to, progress).map_err(|e| e.to_string());

        let progress = Progress::default();
        get(serve(b"abc", 3, sha(abc)), &progress).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"abc");
        assert_eq!(progress.done(), 3);
        get(serve(b"abc", 3, None), &progress).unwrap();

        assert!(get(serve(b"abd", 3, sha(abc)), &progress).unwrap_err().contains("damaged"));
        assert!(get(serve(b"abc", 4, sha(abc)), &progress).unwrap_err().contains("size"));
        assert!(get(serve(b"abc", 2, sha(abc)), &progress).unwrap_err().contains("size"));
        progress.cancel();
        assert_eq!(get(serve(b"abc", 3, sha(abc)), &progress).unwrap_err(), "cancelled");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn swaps_the_program_and_cleans_up() {
        let root = temp("swap");
        let target = root.join("ClaudesMacro.exe");
        let staged = |n: u32, new: Option<&str>| {
            let dir = update_dir(&target).join(n.to_string());
            std::fs::create_dir_all(&dir).unwrap();
            if let Some(text) = new {
                std::fs::write(dir.join("download"), text).unwrap();
            }
            Staged { version: Version::new(2, 0, 0), target: target.clone(), new: dir.join("download"), dir }
        };
        std::fs::write(&target, "old").unwrap();

        // The new file vanished (a virus scanner took it): the old program is back, nothing is left over.
        assert!(staged(0, None).install().is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "old");
        assert!(!update_dir(&target).exists());

        let installed = staged(1, Some("new")).install().unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(installed.dir.join("previous")).unwrap(), "old");

        clean_up_dir(&update_dir(&target), Duration::ZERO);
        assert!(!update_dir(&target).exists());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
