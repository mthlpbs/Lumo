//! Codex local rollout JSONL provider.
//!
//! Reads only `sessions\YYYY\MM\DD\rollout-*.jsonl` and `archived_sessions\`.
//! Never reads or touches `auth.json`.

use super::provider::{local_day_key, now_unix, LiveReason, UsageProvider};
use super::tail::{JsonlTailer, COLD_START_TAIL_BYTES};
use lumo_core::aiusage::{
    parse_codex_line, Provider, ProviderSnapshot, ProviderStatus, TokenTotals, UsageWindow,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const COLD_START_MAX_FILES: usize = 20;

pub fn codex_root() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("CODEX_HOME") {
        if !home.trim().is_empty() {
            return Some(PathBuf::from(home));
        }
    }
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|p| p.join(".codex"))
}

pub struct CodexProvider {
    root: Option<PathBuf>,
    tailer: JsonlTailer,
    windows: BTreeMap<String, UsageWindow>,
    tokens_today: TokenTotals,
    file_tokens: BTreeMap<PathBuf, TokenTotals>,
    seen_any_file: bool,
}

impl CodexProvider {
    pub fn new() -> Self {
        Self {
            root: codex_root(),
            tailer: JsonlTailer::default(),
            windows: BTreeMap::new(),
            tokens_today: TokenTotals {
                day_key: local_day_key(),
                ..Default::default()
            },
            file_tokens: BTreeMap::new(),
            seen_any_file: false,
        }
    }

    pub fn detected() -> bool {
        codex_root().is_some_and(|p| p.exists())
    }

    fn collect_rollouts(dir: &Path, out: &mut Vec<(PathBuf, SystemTime)>, depth: u32) {
        if depth > 4 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                Self::collect_rollouts(&path, out, depth + 1);
            } else if ft.is_file() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.starts_with("rollout-") && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst")) {
                    let modified = entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH);
                    out.push((path, modified));
                }
            }
        }
    }

    fn recent_day_dirs(&self) -> Vec<PathBuf> {
        let Some(root) = &self.root else { return Vec::new() };
        let mut dirs = Vec::new();
        let sessions = root.join("sessions");
        let now = crate::clock::local_now();
        let today = sessions
            .join(format!("{:04}", now.year))
            .join(format!("{:02}", now.month))
            .join(format!("{:02}", now.day));
        if today.exists() {
            dirs.push(today);
        }
        // Include yesterday's directory in case a session spans midnight.
        let (y, m, d) = prev_ymd(now.year, u32::from(now.month), u32::from(now.day));
        let yesterday = sessions
            .join(format!("{y:04}"))
            .join(format!("{m:02}"))
            .join(format!("{d:02}"));
        if yesterday.exists() {
            dirs.push(yesterday);
        }
        let archived = root.join("archived_sessions");
        if archived.exists() {
            dirs.push(archived);
        }
        dirs
    }

    fn ingest_lines(&mut self, path: &Path, lines: Vec<String>) -> bool {
        let today = local_day_key();
        if self.tokens_today.day_key != today {
            self.tokens_today = TokenTotals {
                day_key: today.clone(),
                ..Default::default()
            };
            self.file_tokens.clear();
        }
        let mut changed = false;
        let now = now_unix();
        for line in lines {
            if let Some(ev) = parse_codex_line(&line) {
                for mut w in ev.windows {
                    if w.observed_at <= 0 {
                        w.observed_at = now;
                    }
                    let key = w.id().key();
                    let replace = self
                        .windows
                        .get(&key)
                        .is_none_or(|old| w.observed_at >= old.observed_at);
                    if replace {
                        self.windows.insert(key, w);
                        changed = true;
                    }
                }
                if let Some(tok) = ev.tokens {
                    if tok.day_key == today {
                        self.file_tokens.insert(path.to_path_buf(), tok);
                        self.recompute_tokens_today(&today);
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    fn recompute_tokens_today(&mut self, today: &str) {
        let mut sum = TokenTotals {
            day_key: today.to_string(),
            ..Default::default()
        };
        for tok in self.file_tokens.values() {
            if tok.day_key == today {
                sum.input = sum.input.saturating_add(tok.input);
                sum.output = sum.output.saturating_add(tok.output);
                sum.cached_input = sum.cached_input.saturating_add(tok.cached_input);
            }
        }
        self.tokens_today = sum;
    }

    fn build_snapshot(&self) -> ProviderSnapshot {
        let Some(root) = &self.root else {
            return ProviderSnapshot::empty(
                Provider::Codex,
                ProviderStatus::NotFound,
                Some("Codex not found on this PC".into()),
            );
        };
        if !root.exists() {
            return ProviderSnapshot::empty(
                Provider::Codex,
                ProviderStatus::NotFound,
                Some("Codex not found on this PC".into()),
            );
        }
        let windows: Vec<UsageWindow> = self.windows.values().cloned().collect();
        let tokens_today = (self.tokens_today.total() > 0).then(|| self.tokens_today.clone());
        let (status, note) = if windows.is_empty() {
            (
                ProviderStatus::Ok,
                Some(if self.seen_any_file {
                    "No limits reported yet: run a Codex task".into()
                } else {
                    "No Codex sessions yet: run a Codex task".into()
                }),
            )
        } else {
            (ProviderStatus::Ok, None)
        };
        ProviderSnapshot {
            provider: Provider::Codex,
            windows,
            plan: None,
            credits: None,
            tokens_today,
            status,
            status_note: note,
        }
    }
}

impl UsageProvider for CodexProvider {
    fn kind(&self) -> Provider {
        Provider::Codex
    }

    fn watch_dirs(&self) -> Vec<PathBuf> {
        let Some(root) = &self.root else { return Vec::new() };
        let mut dirs = Vec::new();
        for sub in ["sessions", "archived_sessions"] {
            let p = root.join(sub);
            if p.exists() {
                dirs.push(p);
            }
        }
        if dirs.is_empty() && root.exists() {
            dirs.push(root.clone());
        }
        dirs
    }

    fn on_change(&mut self, changed: &[PathBuf]) -> Option<ProviderSnapshot> {
        let mut files = Vec::new();
        for dir in self.recent_day_dirs() {
            Self::collect_rollouts(&dir, &mut files, 2);
        }
        for path in changed {
            if path.is_file() {
                files.push((path.clone(), SystemTime::UNIX_EPOCH));
            }
        }
        files.sort_by(|a, b| b.1.cmp(&a.1));
        files.dedup_by(|a, b| a.0 == b.0);

        let mut any = false;
        for (path, _) in files.into_iter().take(30) {
            if self.tailer.note_if_zst(&path) {
                continue;
            }
            self.seen_any_file = true;
            let lines = self.tailer.read_new_lines(&path);
            if !lines.is_empty() && self.ingest_lines(&path, lines) {
                any = true;
            }
        }
        any.then(|| self.build_snapshot())
    }

    fn wants_live(&self, _why: LiveReason, _now: i64) -> bool {
        false
    }

    fn live(&mut self) -> Option<ProviderSnapshot> {
        None
    }

    fn initial(&mut self) -> Option<ProviderSnapshot> {
        let root = self.root.clone()?;
        if !root.exists() {
            return Some(self.build_snapshot());
        }
        let mut files = Vec::new();
        let sessions = root.join("sessions");
        if sessions.exists() {
            Self::collect_rollouts(&sessions, &mut files, 4);
        }
        let archived = root.join("archived_sessions");
        if archived.exists() {
            Self::collect_rollouts(&archived, &mut files, 2);
        }
        files.sort_by(|a, b| b.1.cmp(&a.1));
        for (path, _) in files.into_iter().take(COLD_START_MAX_FILES) {
            if self.tailer.note_if_zst(&path) {
                continue;
            }
            self.seen_any_file = true;
            let lines = self.tailer.seed_from_tail(&path, COLD_START_TAIL_BYTES);
            self.ingest_lines(&path, lines);
        }
        Some(self.build_snapshot())
    }
}

fn prev_ymd(y: i32, m: u32, d: u32) -> (i32, u32, u32) {
    if d > 1 {
        return (y, m, d - 1);
    }
    let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    let leap = (py % 4 == 0 && py % 100 != 0) || py % 400 == 0;
    let dim = match pm {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 28,
    };
    (py, pm, dim)
}
