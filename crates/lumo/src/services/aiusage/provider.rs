//! Provider trait and shared helpers for local-safe AI usage watchers.

use lumo_core::aiusage::{Provider, ProviderSnapshot};
use std::path::{Path, PathBuf};

/// Why a provider is asked whether it wants a refresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveReason {
    PageOpened,
    Activity,
    ResetWake,
    ManualRefresh,
}

impl LiveReason {
    /// Minimum interval (seconds) between reads for this trigger.
    pub fn min_interval_secs(self) -> i64 {
        match self {
            Self::ManualRefresh => 15,
            Self::PageOpened | Self::Activity | Self::ResetWake => 180,
        }
    }
}

/// Pluggable AI usage source. Dropping an implementation immediately releases
/// its file table and any cached state.
pub trait UsageProvider: Send {
    fn kind(&self) -> Provider;
    /// Directories to watch with `FindFirstChangeNotificationW`.
    fn watch_dirs(&self) -> Vec<PathBuf>;
    /// Called after a debounced filesystem change on one of `watch_dirs`.
    fn on_change(&mut self, changed: &[PathBuf]) -> Option<ProviderSnapshot>;
    /// Whether this provider should run `live()` for `reason` at Unix time `now`.
    fn wants_live(&self, why: LiveReason, now: i64) -> bool;
    /// Perform a documented local snapshot refresh if applicable.
    fn live(&mut self) -> Option<ProviderSnapshot>;
    /// Cold-start read when the provider is first switched on.
    fn initial(&mut self) -> Option<ProviderSnapshot>;
}

/// Replace `%USERPROFILE%` / `%LOCALAPPDATA%` prefixes so logs never leak usernames.
pub fn redact_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    for (var, placeholder) in [
        ("USERPROFILE", "%USERPROFILE%"),
        ("LOCALAPPDATA", "%LOCALAPPDATA%"),
        ("APPDATA", "%APPDATA%"),
        ("CODEX_HOME", "%CODEX_HOME%"),
        ("CLAUDE_CONFIG_DIR", "%CLAUDE_CONFIG_DIR%"),
    ] {
        if let Ok(val) = std::env::var(var) {
            if !val.is_empty() && raw.to_ascii_lowercase().starts_with(&val.to_ascii_lowercase()) {
                return format!("{placeholder}{}", &raw[val.len()..]);
            }
        }
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "<path>".into())
}

/// Return current Unix epoch seconds.
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Return the local day key (`YYYY-MM-DD`) via the system local time.
pub fn local_day_key() -> String {
    let dt = crate::clock::local_now();
    format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day)
}

/// Directory where users may optionally place documented local JSON snapshots
/// (`claude.json`, `antigravity.json`) or where pasted snapshots are cached.
pub fn local_snapshot_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Lumo").join("ai-usage"))
}
