//! Size limits for the files in `<data>/logs/` (0.5.0, review item 14).
//!
//! A game's stdout/stderr go straight into its session log, so a noisy game (Wine debug
//! channels, an engine logging every frame) could fill the disk: 30 logs are kept, and
//! before this none had a size limit.
//!
//! - **Session logs** are capped by the session host ([`spawn_cap`]), so the limit holds
//!   while Choumai is closed too. Over [`SESSION_MAX`], the file is cut down to its header
//!   lines and its last [`SESSION_KEEP`] bytes. The game keeps writing to the same file: it
//!   was opened in append mode, so its next write lands at the new end.
//! - **Reading** a log for a failure message only reads its end ([`tail`]), and tolerates
//!   text that isn't UTF-8 (Japanese games often print Shift-JIS).
//! - **`prefix-tools.log`** starts over when it's past [`TOOLS_MAX`] ([`rotate`]).

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A session log is cut down once it's larger than this.
pub const SESSION_MAX: u64 = 8 * 1024 * 1024;
/// How much of a session log's end survives a cut.
pub const SESSION_KEEP: u64 = 256 * 1024;
/// How much of a log's end is read for a failure message.
pub const TAIL_READ: u64 = 64 * 1024;
/// `prefix-tools.log` starts over past this size.
pub const TOOLS_MAX: u64 = 1024 * 1024;

/// Our own lines in a log start with this.
pub const OURS: &str = "[choumai] ";
/// How much of a log's start is searched for header lines.
const HEAD_READ: u64 = 16 * 1024;
/// How often the session host checks its log.
const CHECK_EVERY: Duration = Duration::from_secs(2);

/// The last `max` bytes of `path` as text, starting at a line start. Bytes that aren't
/// UTF-8 become `�`, so the rest of the text survives. `None` if the file can't be read.
pub fn tail(path: &Path, max: u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(max);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::with_capacity((len - start) as usize);
    f.take(max).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(whole_lines(&bytes, start > 0)).into_owned())
}

/// `bytes` without its first line if that one is cut off (`partial`).
fn whole_lines(bytes: &[u8], partial: bool) -> &[u8] {
    if !partial {
        return bytes;
    }
    match bytes.iter().position(|b| *b == b'\n') {
        Some(i) => &bytes[i + 1..],
        None => &[],
    }
}

/// The header the session host wrote: the leading lines that start with [`OURS`].
fn header(path: &Path) -> Vec<u8> {
    let mut bytes = vec![];
    if let Ok(f) = File::open(path) {
        let _ = f.take(HEAD_READ).read_to_end(&mut bytes);
    }
    let mut end = 0;
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        if !line.starts_with(OURS.as_bytes()) || !line.ends_with(b"\n") {
            break;
        }
        end += line.len();
    }
    bytes.truncate(end);
    bytes
}

/// Cuts `path` down to its header and its last `keep` bytes if it's larger than `max`.
/// Returns whether it was cut. The file stays the same file (processes writing to it in
/// append mode carry on at the new end); what they write during the cut may be lost.
pub fn cap(path: &Path, max: u64, keep: u64) -> std::io::Result<bool> {
    let len = std::fs::metadata(path)?.len();
    if len <= max {
        return Ok(false);
    }
    let head = header(path);
    let mut f = File::open(path)?;
    let start = len.saturating_sub(keep).max(head.len() as u64);
    f.seek(SeekFrom::Start(start))?;
    let mut end = Vec::with_capacity((len - start) as usize);
    f.take(keep).read_to_end(&mut end)?;
    let end = whole_lines(&end, start > head.len() as u64);

    let mut out = OpenOptions::new().append(true).open(path)?;
    out.set_len(0)?;
    out.write_all(&head)?;
    writeln!(
        out,
        "{OURS}log truncated: it grew past {} MB, so only the last {} KB were kept",
        max / (1024 * 1024),
        keep / 1024
    )?;
    out.write_all(end)?;
    Ok(true)
}

/// The session host's log watcher: keeps `path` under [`SESSION_MAX`] for as long as the
/// host lives (the thread ends with the process).
pub fn spawn_cap(path: PathBuf) {
    let _ = std::thread::Builder::new().name("choumai-log-cap".into()).spawn(move || loop {
        std::thread::sleep(CHECK_EVERY);
        let _ = cap(&path, SESSION_MAX, SESSION_KEEP);
    });
}

/// Moves `path` to `<path>.old` (replacing an earlier one) if it's larger than `max`, so
/// the next writer starts a new file. Returns whether it was moved.
pub fn rotate(path: &Path, max: u64) -> bool {
    match std::fs::metadata(path) {
        Ok(m) if m.len() > max => {
            let mut old = path.as_os_str().to_owned();
            old.push(".old");
            std::fs::rename(path, old).is_ok()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noisy(lines: std::ops::Range<usize>) -> String {
        lines.map(|i| format!("game output line {i}\n")).collect()
    }

    #[test]
    fn cap_keeps_the_header_and_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("session-1.log");
        let head = "[choumai] /games/x/game.sh []\n[choumai] cwd /games/x\n[choumai] DISPLAY=:0\n";
        std::fs::write(&log, format!("{head}{}", noisy(0..10_000))).unwrap();
        let before = std::fs::metadata(&log).unwrap().len();

        // Under the limit: untouched.
        assert!(!cap(&log, before, 4096).unwrap());
        assert_eq!(std::fs::metadata(&log).unwrap().len(), before);

        assert!(cap(&log, 100_000, 4096).unwrap());
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.len() < 100_000 && text.len() as u64 <= head.len() as u64 + 4096 + 200, "{}", text.len());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(&lines[..3], &head.lines().collect::<Vec<_>>()[..]);
        assert!(lines[3].starts_with("[choumai] log truncated"), "{}", lines[3]);
        assert!(lines[4].starts_with("game output line "), "a whole line, not a cut one: {}", lines[4]);
        assert_eq!(*lines.last().unwrap(), "game output line 9999");
        // Small again: the next check leaves it alone.
        assert!(!cap(&log, 100_000, 4096).unwrap());
    }

    /// The game's own handle (append mode, opened before the cut) keeps working: its next
    /// write lands at the new end, and the file doesn't jump back to its old size.
    #[test]
    fn a_writer_carries_on_after_the_cut() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("session-2.log");
        let mut game = OpenOptions::new().create(true).append(true).open(&log).unwrap();
        game.write_all(noisy(0..10_000).as_bytes()).unwrap();
        assert!(cap(&log, 100_000, 4096).unwrap());
        game.write_all(b"after the cut\n").unwrap();
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.ends_with("game output line 9999\nafter the cut\n"));
        assert!(text.len() < 6000, "{}", text.len());
    }

    #[test]
    fn cap_without_a_header_or_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("session-3.log");
        assert!(cap(&log, 10, 10).is_err(), "no file: an error the caller ignores");
        // One endless line: nothing whole to keep but the note.
        std::fs::write(&log, "x".repeat(50_000)).unwrap();
        assert!(cap(&log, 10_000, 1000).unwrap());
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.starts_with("[choumai] log truncated") && text.lines().count() == 1, "{text}");
    }

    #[test]
    fn tail_reads_only_the_end_and_tolerates_other_encodings() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("a.log");
        std::fs::write(&log, noisy(0..10_000)).unwrap();
        let t = tail(&log, 100).unwrap();
        assert!(t.len() <= 100 && t.starts_with("game output line ") && t.ends_with("game output line 9999\n"), "{t}");
        // A short file comes back whole.
        std::fs::write(&log, "one\ntwo\n").unwrap();
        assert_eq!(tail(&log, 100).unwrap(), "one\ntwo\n");
        // Shift-JIS bytes don't lose the rest.
        std::fs::write(&log, b"\x83G\x83\x89\x81[\nplain\n").unwrap();
        assert!(tail(&log, 100).unwrap().ends_with("\nplain\n"));
        assert_eq!(tail(&dir.path().join("missing.log"), 100), None);
    }

    #[test]
    fn rotate_starts_a_new_file_past_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("prefix-tools.log");
        assert!(!rotate(&log, 10), "no file yet");
        std::fs::write(&log, "short").unwrap();
        assert!(!rotate(&log, 10));
        std::fs::write(&log, "longer than ten bytes").unwrap();
        assert!(rotate(&log, 10));
        assert!(!log.exists());
        assert_eq!(std::fs::read_to_string(dir.path().join("prefix-tools.log.old")).unwrap(), "longer than ten bytes");
    }
}
