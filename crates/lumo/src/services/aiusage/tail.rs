//! Shared append-only JSONL tailer with bounded file tracking, partial-line
//! buffering, one-time `.jsonl.zst` skip logs, and cold-start backward reads.

use super::provider::redact_path;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Maximum files tracked per provider so memory stays bounded.
pub const MAX_TRACKED_FILES: usize = 50;
/// Maximum bytes read from the end of a file during cold start.
pub const COLD_START_TAIL_BYTES: u64 = 256 * 1024;
/// Maximum bytes processed in a single incremental read.
const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug)]
struct TrackedFile {
    len: u64,
    offset: u64,
    partial: String,
    modified: SystemTime,
    logged_parse_err: bool,
}

#[derive(Default)]
pub struct JsonlTailer {
    files: HashMap<PathBuf, TrackedFile>,
    skipped_zst: HashSet<PathBuf>,
}

impl JsonlTailer {
    pub fn clear(&mut self) {
        self.files.clear();
        self.skipped_zst.clear();
    }

    pub fn tracked_len(&self) -> usize {
        self.files.len()
    }

    /// Log `.jsonl.zst` once per file so v1 skips compressed archives cleanly.
    pub fn note_if_zst(&mut self, path: &Path) -> bool {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.ends_with(".jsonl.zst") {
            if self.skipped_zst.insert(path.to_path_buf()) {
                crate::pinfo!("aiusage: skipping compressed archive {}", redact_path(path));
            }
            return true;
        }
        false
    }

    /// Read newly appended complete lines from `path`.
    /// Any trailing line without `\n` is held until its newline arrives.
    pub fn read_new_lines(&mut self, path: &Path) -> Vec<String> {
        if self.note_if_zst(path) {
            return Vec::new();
        }
        let Ok(meta) = fs::metadata(path) else { return Vec::new() };
        let len = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);

        let entry = self.files.entry(path.to_path_buf()).or_insert_with(|| TrackedFile {
            len: 0,
            offset: 0,
            partial: String::new(),
            modified,
            logged_parse_err: false,
        });
        entry.modified = modified;

        // Handle truncation / file replacement.
        if len < entry.offset {
            entry.offset = 0;
            entry.partial.clear();
        }
        if len == entry.offset {
            entry.len = len;
            return Vec::new();
        }

        let to_read = (len - entry.offset).min(MAX_READ_BYTES);
        let Ok(mut file) = File::open(path) else { return Vec::new() };
        if file.seek(SeekFrom::Start(entry.offset)).is_err() {
            return Vec::new();
        }
        let mut buf = vec![0u8; to_read as usize];
        let Ok(read) = file.read(&mut buf) else { return Vec::new() };
        if read == 0 {
            return Vec::new();
        }
        buf.truncate(read);
        entry.offset += read as u64;
        entry.len = len;

        let text = String::from_utf8_lossy(&buf);
        entry.partial.push_str(&text);

        let mut out = Vec::new();
        while let Some(nl) = entry.partial.find('\n') {
            let line = entry.partial[..nl].trim_end_matches('\r').to_string();
            entry.partial.drain(..=nl);
            if !line.trim().is_empty() {
                out.push(line);
            }
        }

        self.evict_old();
        out
    }

    /// Cold-start helper: read up to `tail_bytes` from the end of `path`,
    /// skip the likely-truncated first line when seeking mid-file, return complete lines,
    /// and record the current EOF offset so subsequent calls read only new bytes.
    pub fn seed_from_tail(&mut self, path: &Path, tail_bytes: u64) -> Vec<String> {
        if self.note_if_zst(path) {
            return Vec::new();
        }
        let Ok(meta) = fs::metadata(path) else { return Vec::new() };
        let len = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let start = len.saturating_sub(tail_bytes);

        let Ok(mut file) = File::open(path) else { return Vec::new() };
        if file.seek(SeekFrom::Start(start)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        if file.read_to_end(&mut buf).is_err() {
            return Vec::new();
        }

        let text = String::from_utf8_lossy(&buf);
        let slice = if start > 0 {
            match text.find('\n') {
                Some(idx) => &text[idx + 1..],
                None => "",
            }
        } else {
            &text
        };

        let mut lines = Vec::new();
        let mut partial = String::new();
        let ends_with_nl = slice.ends_with('\n');
        let mut iter = slice.split('\n').peekable();
        while let Some(raw) = iter.next() {
            let is_last = iter.peek().is_none();
            if is_last && !ends_with_nl {
                partial = raw.to_string();
            } else {
                let line = raw.trim_end_matches('\r');
                if !line.trim().is_empty() {
                    lines.push(line.to_string());
                }
            }
        }

        self.files.insert(
            path.to_path_buf(),
            TrackedFile {
                len,
                offset: len,
                partial,
                modified,
                logged_parse_err: false,
            },
        );
        self.evict_old();
        lines
    }

    /// Log a parse failure at most once per tracked file.
    pub fn log_parse_error_once(&mut self, path: &Path, reason: &str) {
        if let Some(entry) = self.files.get_mut(path) {
            if !entry.logged_parse_err {
                entry.logged_parse_err = true;
                crate::pwarn!("aiusage: parse error in {} ({reason})", redact_path(path));
            }
        }
    }

    fn evict_old(&mut self) {
        if self.files.len() <= MAX_TRACKED_FILES {
            return;
        }
        let mut items: Vec<(PathBuf, SystemTime)> = self
            .files
            .iter()
            .map(|(p, t)| (p.clone(), t.modified))
            .collect();
        items.sort_by_key(|(_, m)| *m);
        let drop_count = items.len().saturating_sub(MAX_TRACKED_FILES);
        for (path, _) in items.into_iter().take(drop_count) {
            self.files.remove(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn buffers_partial_lines_until_newline_arrives() {
        let dir = std::env::temp_dir().join(format!("lumo-tail-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("rollout-1.jsonl");
        fs::write(&file, "{\"a\":1}\n{\"b\":").unwrap();

        let mut tailer = JsonlTailer::default();
        let first = tailer.read_new_lines(&file);
        assert_eq!(first, vec!["{\"a\":1}"]);

        let mut f = fs::OpenOptions::new().append(true).open(&file).unwrap();
        f.write_all(b"2}\n").unwrap();
        let second = tailer.read_new_lines(&file);
        assert_eq!(second, vec!["{\"b\":2}"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn caps_tracked_files_at_fifty() {
        let dir = std::env::temp_dir().join(format!("lumo-tail-cap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut tailer = JsonlTailer::default();
        for i in 0..60 {
            let p = dir.join(format!("rollout-{i:02}.jsonl"));
            fs::write(&p, "{\"ok\":true}\n").unwrap();
            let _ = tailer.read_new_lines(&p);
        }
        assert!(tailer.tracked_len() <= MAX_TRACKED_FILES);
        let _ = fs::remove_dir_all(&dir);
    }
}
