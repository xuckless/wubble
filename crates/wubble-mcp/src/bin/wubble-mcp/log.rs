//! The activity log's file (`wubble_mcp::activity`): appended to as each call ends, beside the browser's socket, and
//! trimmed as the relay starts. A log that cannot be written is no reason to fail a call.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use wubble_mcp::activity::{Entry, FILE, trimmed};

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

pub struct Log(Option<PathBuf>);

impl Log {
    /// The log in the directory of `socket` (none: no browser to find, no log); older lines past the cap go.
    pub fn open(socket: Option<&Path>) -> Log {
        let path = socket.and_then(Path::parent).map(|d| d.join(FILE));
        if let Some(path) = &path
            && let Some(kept) = std::fs::read_to_string(path)
                .ok()
                .as_deref()
                .and_then(trimmed)
        {
            // replaced whole: another relay appending meanwhile loses at most its last line
            let tmp = path.with_extension("jsonl.tmp");
            if std::fs::write(&tmp, kept).is_ok() {
                _ = std::fs::rename(&tmp, path);
            }
        }
        Log(path)
    }

    pub fn append(&self, entry: &Entry) {
        let Some(path) = &self.0 else { return };
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // the owner's alone, as the socket is
            options.mode(0o600);
        }
        if let Ok(mut file) = options.open(path) {
            _ = file.write_all(entry.line().as_bytes());
        }
    }
}
