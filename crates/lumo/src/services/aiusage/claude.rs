//! Claude Code local activity/tokens provider + optional local JSON snapshot.
//!
//! Never reads `.credentials.json` and never calls undocumented endpoints.

use super::provider::{local_day_key, local_snapshot_dir, now_unix, LiveReason, UsageProvider};
use super::tail::{JsonlTailer, COLD_START_TAIL_BYTES};
use lumo_core::aiusage::{
    parse_claude_usage_json, Provider, ProviderSnapshot, ProviderStatus, TokenTotals, UsageWindow,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const MAX_COLD_FILES: usize = 12;

pub fn claude_root() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("CLAUDE_CONFIG_DIR") {
        if !dir.trim().is_empty() {
            return Some(PathBuf::from(dir));
        }
    }
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|p| p.join(".claude"))
}

pub struct ClaudeProvider {
    root: Option<PathBuf>,
    snapshot_path: Option<PathBuf>,
    tailer: JsonlTailer,
    windows: Vec<UsageWindow>,
    tokens_today: TokenTotals,
    seen_activity: bool,
    last_snapshot_mtime: Option<SystemTime>,
    last_live: i64,
    live_pref: bool,
}

impl ClaudeProvider {
    pub fn new(live_pref: bool) -> Self {
        Self {
            root: claude_root(),
            snapshot_path: local_snapshot_dir().map(|d| d.join("claude.json")),
            tailer: JsonlTailer::default(),
            windows: Vec::new(),
            tokens_today: TokenTotals {
                day_key: local_day_key(),
                ..Default::default()
            },
            seen_activity: false,
            last_snapshot_mtime: None,
            last_live: 0,
            live_pref,
        }
    }

    pub fn detected() -> bool {
        claude_root().is_some_and(|p| p.exists())
    }

    fn collect_project_jsonl(dir: &Path, out: &mut Vec<(PathBuf, SystemTime)>, depth: u32) {
        if depth > 4 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                Self::collect_project_jsonl(&path, out, depth + 1);
            } else if ft.is_file() && path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                let modified = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                out.push((path, modified));
            }
        }
    }

    fn ingest_activity_lines(&mut self, lines: &[String]) -> bool {
        let today = local_day_key();
        if self.tokens_today.day_key != today {
            self.tokens_today = TokenTotals {
                day_key: today.clone(),
                ..Default::default()
            };
        }
        let mut changed = false;
        for line in lines {
            let Ok(val) = serde_json::from_str::<Value>(line) else { continue };
            self.seen_activity = true;
            if let Some(usage) = val.pointer("/message/usage").filter(|v| v.is_object()) {
                let ts_day = val
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(|s| s.get(..10))
                    .unwrap_or("");
                if ts_day.is_empty() || ts_day == today {
                    let inp = usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                    let out = usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                    let cached = usage
                        .get("cache_read_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    self.tokens_today.input = self.tokens_today.input.saturating_add(inp);
                    self.tokens_today.output = self.tokens_today.output.saturating_add(out);
                    self.tokens_today.cached_input =
                        self.tokens_today.cached_input.saturating_add(cached);
                    changed = true;
                }
            }
        }
        changed
    }

    fn try_read_local_snapshot(&mut self, force: bool) -> bool {
        let Some(path) = self.snapshot_path.clone() else { return false };
        let Ok(meta) = fs::metadata(&path) else { return false };
        let mtime = meta.modified().ok();
        if !force && mtime.is_some() && mtime == self.last_snapshot_mtime {
            return false;
        }
        let Ok(text) = fs::read_to_string(&path) else { return false };
        let obs = mtime
            .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or_else(now_unix);
        let parsed = parse_claude_usage_json(&text, obs);
        if parsed.is_empty() {
            return false;
        }
        let mut by_id = BTreeMap::new();
        for w in parsed {
            by_id.insert(w.id().key(), w);
        }
        self.windows = by_id.into_values().collect();
        self.last_snapshot_mtime = mtime;
        true
    }

    fn build_snapshot(&self) -> ProviderSnapshot {
        let exists = self.root.as_ref().is_some_and(|p| p.exists());
        let has_snap = !self.windows.is_empty();
        if !exists && !has_snap {
            return ProviderSnapshot::empty(
                Provider::ClaudeCode,
                ProviderStatus::NotFound,
                Some("Claude Code not found on this PC".into()),
            );
        }
        let tokens_today = (self.tokens_today.total() > 0).then(|| self.tokens_today.clone());
        let note = if has_snap {
            None
        } else if self.live_pref {
            Some("Local-only mode: paste /usage or add claude.json for limits".into())
        } else if self.seen_activity {
            Some("Activity tracked · paste /usage for plan limits".into())
        } else {
            Some("No plan snapshot yet: paste /usage or add claude.json".into())
        };
        ProviderSnapshot {
            provider: Provider::ClaudeCode,
            windows: self.windows.clone(),
            plan: None,
            credits: None,
            tokens_today,
            status: ProviderStatus::Ok,
            status_note: note,
        }
    }
}

impl UsageProvider for ClaudeProvider {
    fn kind(&self) -> Provider {
        Provider::ClaudeCode
    }

    fn watch_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if let Some(root) = &self.root {
            let projects = root.join("projects");
            if projects.exists() {
                dirs.push(projects);
            } else if root.exists() {
                dirs.push(root.clone());
            }
        }
        if let Some(snap_dir) = local_snapshot_dir() {
            if snap_dir.exists() {
                dirs.push(snap_dir);
            }
        }
        dirs
    }

    fn on_change(&mut self, _changed: &[PathBuf]) -> Option<ProviderSnapshot> {
        let mut changed = self.try_read_local_snapshot(false);
        if let Some(projects) = self.root.as_ref().map(|r| r.join("projects")).filter(|p| p.exists()) {
            let mut files = Vec::new();
            Self::collect_project_jsonl(&projects, &mut files, 4);
            files.sort_by(|a, b| b.1.cmp(&a.1));
            for (path, _) in files.into_iter().take(12) {
                let lines = self.tailer.read_new_lines(&path);
                if !lines.is_empty() && self.ingest_activity_lines(&lines) {
                    changed = true;
                }
            }
        }
        changed.then(|| self.build_snapshot())
    }

    fn wants_live(&self, why: LiveReason, now: i64) -> bool {
        now - self.last_live >= why.min_interval_secs()
    }

    fn live(&mut self) -> Option<ProviderSnapshot> {
        self.last_live = now_unix();
        self.try_read_local_snapshot(true);
        Some(self.build_snapshot())
    }

    fn initial(&mut self) -> Option<ProviderSnapshot> {
        self.try_read_local_snapshot(true);
        if let Some(projects) = self.root.as_ref().map(|r| r.join("projects")).filter(|p| p.exists()) {
            let mut files = Vec::new();
            Self::collect_project_jsonl(&projects, &mut files, 4);
            files.sort_by(|a, b| b.1.cmp(&a.1));
            for (path, _) in files.into_iter().take(MAX_COLD_FILES) {
                let lines = self.tailer.seed_from_tail(&path, COLD_START_TAIL_BYTES);
                self.ingest_activity_lines(&lines);
            }
        }
        Some(self.build_snapshot())
    }
}
