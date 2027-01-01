//! OCR with the Tesseract command-line program (Linux and macOS).
//!
//! Each read starts `tesseract`, sends it the image as a PNG on stdin and reads the text from
//! stdout. That takes a tenth of a second or so, which is fine: the macro reads text a few times
//! per action, never in a tight loop.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};

/// The largest width and height to send. Tesseract takes up to 32,767, but the time it needs grows with the size.
pub fn max_size() -> u32 {
    10_000
}

pub struct Engine {
    program: PathBuf,
}

/// Where Tesseract may be. An app started from the macOS Finder doesn't get the shell's `PATH`,
/// so the Homebrew and MacPorts folders are tried by name.
const CANDIDATES: &[&str] = &[
    "tesseract",
    "/opt/homebrew/bin/tesseract",
    "/usr/local/bin/tesseract",
    "/opt/local/bin/tesseract",
    "/usr/bin/tesseract",
];

const NOT_INSTALLED: &str = if cfg!(target_os = "macos") {
    "Tesseract OCR is not installed (run: brew install tesseract)."
} else {
    "Tesseract OCR is not installed (install your distribution's tesseract package, e.g. tesseract-ocr)."
};

fn runs(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Tesseract's output as lines of text: it ends pages with a form feed and pads with blank lines.
pub(super) fn clean(output: &str) -> String {
    output
        .lines()
        .map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{c}'))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

impl Engine {
    pub fn create() -> Result<Engine> {
        let program = CANDIDATES.iter().find(|p| runs(p)).ok_or_else(|| anyhow!(NOT_INSTALLED))?;
        let engine = Engine { program: PathBuf::from(program) };
        let langs = Command::new(&engine.program).arg("--list-langs").stderr(Stdio::null()).output();
        if let Ok(out) = langs
            && !String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim() == "eng")
        {
            bail!("Tesseract has no English language data (install the tesseract 'eng' language pack).");
        }
        Ok(engine)
    }

    /// Text in a BGRA image, one line per text line. The image is already grayscale (see
    /// `preprocess`), so one channel is all there is to send.
    pub fn recognize(&self, w: u32, h: u32, bgra: &[u8]) -> Result<String> {
        let gray: Vec<u8> = bgra.chunks_exact(4).map(|p| p[0]).collect();
        let img = image::GrayImage::from_raw(w, h, gray).ok_or_else(|| anyhow!("bad image size"))?;
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).context("encoding the image")?;
        // --psm 6: one uniform block of text, which also reads a single line or word.
        let mut child = Command::new(&self.program)
            .args(["stdin", "stdout", "--psm", "6", "-l", "eng"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("starting tesseract")?;
        // Tesseract reads all of stdin before it writes anything, so writing first can't deadlock.
        let sent = child.stdin.take().map(|mut stdin| stdin.write_all(&png.into_inner()));
        let out = child.wait_with_output().context("running tesseract")?;
        if !out.status.success() {
            bail!("tesseract failed ({})", out.status);
        }
        if let Some(Err(e)) = sent {
            bail!("sending the image to tesseract: {e}");
        }
        Ok(clean(&String::from_utf8_lossy(&out.stdout)))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cleans_output() {
        assert_eq!(super::clean("  Lucky Potion \n\n x25\n\u{c}"), "Lucky Potion\nx25");
        assert_eq!(super::clean("\u{c}"), "");
    }
}
