//! Follows a Preset's log file for `log_tail`: the last lines first, then each new batch.
//!
//! Starting a Preset again renames its log to `<name>.previous.log` and creates a new file at
//! the same path, so the follower tells a new run by the file's identity changing (or by the
//! file shrinking), finishes the old file, and starts the new one from its first byte.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::Duration;

use leftlit_core::protocol::LogLines;

pub const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// Constraint: bounds the first reply; the UI keeps a few thousand lines at most.
pub const MAX_TAIL_LINES: u32 = 5_000;
/// Goal: find the last lines without reading a log of many megabytes from the start.
const TAIL_WINDOW_BYTES: u64 = 1024 * 1024;

/// Device and inode: a renamed-away log keeps them, the new log at the same path does not.
type FileIdentity = (u64, u64);

pub struct LogFollower {
    path: PathBuf,
    open: Option<OpenLog>,
}

struct OpenLog {
    file: File,
    identity: FileIdentity,
    position: u64,
    /// The bytes after the last line break, waiting for the rest of their line.
    partial: Vec<u8>,
    /// Set for a run that has not sent a line yet; a new log is often still empty when noticed.
    is_new_run_pending: bool,
}

impl LogFollower {
    /// Returns the last `lines` lines of the log; none when the Preset never started. A last line
    /// without a line break waits for its rest while the Preset runs, and counts once it ended.
    pub fn open(path: PathBuf, lines: u32, is_running: bool) -> io::Result<(Self, LogLines)> {
        let mut follower = Self { path, open: None };
        let Some(mut log) = follower.open_current(false)? else {
            return Ok((follower, no_lines()));
        };
        let start = log.file.metadata()?.len().saturating_sub(TAIL_WINDOW_BYTES);
        log.file.seek(SeekFrom::Start(start))?;
        log.position = start;
        let mut bytes = Vec::new();
        log.read_appended(&mut bytes)?;
        // The window may start in the middle of a line; that fragment is not shown.
        let complete = if start > 0 {
            bytes
                .iter()
                .position(|&byte| byte == b'\n')
                .map_or(&[][..], |newline| &bytes[newline + 1..])
        } else {
            &bytes[..]
        };
        let mut all = split_lines(complete, &mut log.partial);
        if !is_running {
            all.extend(log.flush_partial());
        }
        let keep = all.len().min(lines.min(MAX_TAIL_LINES) as usize);
        let tail = all.split_off(all.len() - keep);
        follower.open = Some(log);
        Ok((
            follower,
            LogLines {
                lines: tail,
                is_new_run: false,
            },
        ))
    }

    /// Lines written since the last call, in order; a new run's lines come in a batch of their
    /// own marked `is_new_run`.
    pub fn read_new(&mut self) -> io::Result<Vec<LogLines>> {
        let current = match fs::metadata(&self.path) {
            Ok(metadata) => Some((identity_of(&metadata), metadata.len())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let mut batches = Vec::new();
        let Some(log) = self.open.as_mut() else {
            if current.is_some()
                && let Some(mut log) = self.open_current(true)?
            {
                batches.push(log.take_new_lines()?);
                self.open = Some(log);
            }
            return Ok(non_empty(batches));
        };
        let is_same_file = current.is_some_and(|(identity, _)| identity == log.identity);
        let is_truncated = current.is_some_and(|(_, length)| is_same_file && length < log.position);
        if is_truncated {
            log.file.seek(SeekFrom::Start(0))?;
            log.position = 0;
            log.partial.clear();
            log.is_new_run_pending = true;
            batches.push(log.take_new_lines()?);
            return Ok(non_empty(batches));
        }
        // The previous file still holds whatever was written before it was renamed away.
        let mut remaining = log.take_new_lines()?;
        let is_replaced = current.is_some() && !is_same_file;
        if is_replaced {
            remaining.lines.extend(log.flush_partial());
        }
        batches.push(remaining);
        if is_replaced && let Some(mut next) = self.open_current(true)? {
            batches.push(next.take_new_lines()?);
            self.open = Some(next);
        }
        Ok(non_empty(batches))
    }

    fn open_current(&self, is_new_run: bool) -> io::Result<Option<OpenLog>> {
        match File::open(&self.path) {
            Ok(file) => {
                let identity = identity_of(&file.metadata()?);
                Ok(Some(OpenLog {
                    file,
                    identity,
                    position: 0,
                    partial: Vec::new(),
                    is_new_run_pending: is_new_run,
                }))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl OpenLog {
    fn read_appended(&mut self, bytes: &mut Vec<u8>) -> io::Result<()> {
        let read = self.file.read_to_end(bytes)?;
        self.position += read as u64;
        Ok(())
    }

    fn take_new_lines(&mut self) -> io::Result<LogLines> {
        let mut bytes = Vec::new();
        self.read_appended(&mut bytes)?;
        let lines = split_lines(&bytes, &mut self.partial);
        let is_new_run = self.is_new_run_pending;
        if !lines.is_empty() {
            self.is_new_run_pending = false;
        }
        Ok(LogLines { lines, is_new_run })
    }

    /// An ended run's last line, when it ended without a line break.
    fn flush_partial(&mut self) -> Option<String> {
        (!self.partial.is_empty()).then(|| decode_line(&std::mem::take(&mut self.partial)))
    }
}

/// Splits `bytes` after the pending `partial` into complete lines and leaves the unfinished
/// rest in `partial`.
fn split_lines(bytes: &[u8], partial: &mut Vec<u8>) -> Vec<String> {
    partial.extend_from_slice(bytes);
    let Some(last_newline) = partial.iter().rposition(|&byte| byte == b'\n') else {
        return Vec::new();
    };
    let rest = partial.split_off(last_newline + 1);
    let complete = std::mem::replace(partial, rest);
    complete[..complete.len() - 1]
        .split(|&byte| byte == b'\n')
        .map(decode_line)
        .collect()
}

fn decode_line(bytes: &[u8]) -> String {
    let line = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    String::from_utf8_lossy(line).into_owned()
}

fn identity_of(metadata: &fs::Metadata) -> FileIdentity {
    (metadata.dev(), metadata.ino())
}

fn no_lines() -> LogLines {
    LogLines {
        lines: Vec::new(),
        is_new_run: false,
    }
}

fn non_empty(batches: Vec<LogLines>) -> Vec<LogLines> {
    batches
        .into_iter()
        .filter(|batch| !batch.lines.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    struct Log {
        _folder: tempfile::TempDir,
        path: PathBuf,
    }

    impl Log {
        fn new(content: &str) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("web.log");
            fs::write(&path, content).unwrap();
            Self {
                _folder: folder,
                path,
            }
        }

        fn append(&self, text: &str) {
            let mut file = fs::OpenOptions::new()
                .append(true)
                .open(&self.path)
                .unwrap();
            file.write_all(text.as_bytes()).unwrap();
        }

        /// What the Agent does when the Preset starts again.
        fn start_new_run(&self, content: &str) {
            fs::rename(&self.path, self.path.with_extension("previous.log")).unwrap();
            fs::write(&self.path, content).unwrap();
        }
    }

    fn lines(batch: &LogLines) -> Vec<&str> {
        batch.lines.iter().map(String::as_str).collect()
    }

    #[test]
    fn first_reply_holds_only_the_last_complete_lines() {
        let log = Log::new("one\ntwo\nthree\nhalf");

        let (_, first) = LogFollower::open(log.path.clone(), 2, true).unwrap();

        assert_eq!(lines(&first), ["two", "three"]);
    }

    #[test]
    fn first_reply_for_an_ended_run_holds_its_last_line_without_a_break() {
        let log = Log::new("one\ntwo\nfatal: no config");

        let (mut follower, first) = LogFollower::open(log.path.clone(), 2, false).unwrap();

        assert_eq!(lines(&first), ["two", "fatal: no config"]);
        assert!(follower.read_new().unwrap().is_empty());
    }

    #[test]
    fn a_line_is_sent_once_its_break_arrives() {
        let log = Log::new("one\nha");
        let (mut follower, _) = LogFollower::open(log.path.clone(), 10, true).unwrap();

        log.append("lf\r\ntwo\n");
        let batches = follower.read_new().unwrap();

        assert_eq!(batches.len(), 1);
        assert_eq!(lines(&batches[0]), ["half", "two"]);
        assert!(follower.read_new().unwrap().is_empty());
    }

    #[test]
    fn a_new_run_finishes_the_old_file_then_starts_the_new_one() {
        let log = Log::new("old\n");
        let (mut follower, _) = LogFollower::open(log.path.clone(), 10, true).unwrap();
        log.append("last words\nno break");

        log.start_new_run("fresh\n");
        let batches = follower.read_new().unwrap();

        assert_eq!(batches.len(), 2);
        assert_eq!(lines(&batches[0]), ["last words", "no break"]);
        assert!(!batches[0].is_new_run);
        assert_eq!(lines(&batches[1]), ["fresh"]);
        assert!(batches[1].is_new_run);
    }

    #[test]
    fn a_new_run_still_empty_when_noticed_marks_its_first_lines() {
        let log = Log::new("old\n");
        let (mut follower, _) = LogFollower::open(log.path.clone(), 10, true).unwrap();

        log.start_new_run("");
        let while_empty = follower.read_new().unwrap();
        log.append("booting\n");
        let batches = follower.read_new().unwrap();
        log.append("ready\n");
        let later = follower.read_new().unwrap();

        assert!(while_empty.is_empty());
        assert_eq!(lines(&batches[0]), ["booting"]);
        assert!(batches[0].is_new_run);
        assert!(!later[0].is_new_run);
    }

    #[test]
    fn a_log_that_appears_later_is_followed_from_its_start() {
        let log = Log::new("");
        fs::remove_file(&log.path).unwrap();
        let (mut follower, first) = LogFollower::open(log.path.clone(), 10, true).unwrap();
        assert!(first.lines.is_empty());

        fs::write(&log.path, "booting\n").unwrap();
        let batches = follower.read_new().unwrap();

        assert_eq!(lines(&batches[0]), ["booting"]);
    }

    #[test]
    fn a_truncated_log_is_read_again_from_the_start() {
        let log = Log::new("a long first line\n");
        let (mut follower, _) = LogFollower::open(log.path.clone(), 10, true).unwrap();

        fs::write(&log.path, "short\n").unwrap();
        let batches = follower.read_new().unwrap();

        assert_eq!(lines(&batches[0]), ["short"]);
        assert!(batches[0].is_new_run);
    }
}
