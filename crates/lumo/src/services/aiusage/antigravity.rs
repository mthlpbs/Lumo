//! Google Antigravity local folder-change activity signal + documented local snapshot.
//!
//! Never opens `conversations\*.db`, never probes `language_server_windows_x64.exe`
//! over loopback, never extracts CSRF tokens, and never touches OAuth tokens.

use super::provider::{local_snapshot_dir, now_unix, LiveReason, UsageProvider};
use lumo_core::aiusage::{
    parse_antigravity_status, Provider, ProviderSnapshot, ProviderStatus,
};
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

pub fn antigravity_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for sub in ["antigravity", "antigravity-cli"] {
            let p = home.join(".gemini").join(sub);
            if p.exists() {
                dirs.push(p);
            }
        }
    }
    dirs
}

pub struct AntigravityProvider {
    dirs: Vec<PathBuf>,
    snapshot_path: Option<PathBuf>,
    last_snapshot: Option<ProviderSnapshot>,
    last_snapshot_mtime: Option<SystemTime>,
    last_live: i64,
}

impl AntigravityProvider {
    pub fn new() -> Self {
        Self {
            dirs: antigravity_dirs(),
            snapshot_path: local_snapshot_dir().map(|d| d.join("antigravity.json")),
            last_snapshot: None,
            last_snapshot_mtime: None,
            last_live: 0,
        }
    }

    pub fn detected() -> bool {
        !antigravity_dirs().is_empty()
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
        let snap = parse_antigravity_status(&text, obs);
        if !snap.windows.is_empty() {
            self.last_snapshot = Some(snap);
            self.last_snapshot_mtime = mtime;
            return true;
        }
        false
    }

    fn build_snapshot(&self) -> ProviderSnapshot {
        if let Some(snap) = &self.last_snapshot {
            return snap.clone();
        }
        if self.dirs.is_empty() {
            return ProviderSnapshot::empty(
                Provider::Antigravity,
                ProviderStatus::NotFound,
                Some("Antigravity not found on this PC".into()),
            );
        }
        let cli_only = self
            .dirs
            .iter()
            .all(|d| d.file_name().and_then(|n| n.to_str()) == Some("antigravity-cli"));
        let note = if cli_only {
            "Antigravity CLI: check /usage and paste".into()
        } else {
            "Open Antigravity, run /usage & paste to update".into()
        };
        ProviderSnapshot::empty(Provider::Antigravity, ProviderStatus::NotRunning, Some(note))
    }
}

impl UsageProvider for AntigravityProvider {
    fn kind(&self) -> Provider {
        Provider::Antigravity
    }

    fn watch_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = self.dirs.clone();
        if let Some(snap_dir) = local_snapshot_dir() {
            if snap_dir.exists() {
                dirs.push(snap_dir);
            }
        }
        dirs
    }

    fn on_change(&mut self, _changed: &[PathBuf]) -> Option<ProviderSnapshot> {
        self.try_read_local_snapshot(false)
            .then(|| self.build_snapshot())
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
        Some(self.build_snapshot())
    }
}
