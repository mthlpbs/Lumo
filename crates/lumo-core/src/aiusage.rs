//! Pure, OS-independent AI plan-limit tracking, parsers, burn-rate prediction,
//! reset detection, and alert engine.
//!
//! No OS calls, no credential reads, and no network access live here so
//! `cargo test -p lumo-core` exercises everything deterministically.

use crate::settings::AiUsageSettings;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Maximum history samples retained per window cycle.
pub const MAX_HISTORY: usize = 32;
/// Prefer `LiveApi`/`Loopback` over `LocalFile` when observations are within this gap (seconds).
pub const SOURCE_PREFER_SECS: i64 = 120;
/// Percentage drop required to treat a window as having reset early/banked.
pub const RESET_DROP_PCT: f32 = 5.0;
/// Forward jump in `resets_at` (seconds) treated as a new cycle.
pub const RESET_JUMP_SECS: i64 = 60;
/// Considered exhausted once `used_pct` reaches this value.
pub const EXHAUSTED_PCT: f32 = 99.9;

#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Codex,
    ClaudeCode,
    Antigravity,
}

impl Provider {
    pub const ALL: &'static [Provider] = &[
        Provider::Codex,
        Provider::ClaudeCode,
        Provider::Antigravity,
    ];

    /// Stable identifier used in `settings.json`, `data.json`, and maps.
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::ClaudeCode => "claude",
            Self::Antigravity => "antigravity",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "codex" => Some(Self::Codex),
            "claude" | "claude_code" => Some(Self::ClaudeCode),
            "antigravity" | "agy" => Some(Self::Antigravity),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::ClaudeCode => "Claude Code",
            Self::Antigravity => "Antigravity",
        }
    }

    /// Short label for closed-island compact view (`"Cx"`, `"Cl"`, `"Ag"`).
    pub fn short_code(self) -> &'static str {
        match self {
            Self::Codex => "Cx",
            Self::ClaudeCode => "Cl",
            Self::Antigravity => "Ag",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WindowKind {
    FiveHour,
    Weekly,
    Other { minutes: u32 },
}

impl WindowKind {
    /// Classify a window strictly by its length in minutes, never by slot name.
    pub fn from_minutes(minutes: u32) -> Self {
        match minutes {
            300 => Self::FiveHour,
            10_080 => Self::Weekly,
            other => Self::Other { minutes: other },
        }
    }

    pub fn duration_secs(self) -> i64 {
        match self {
            Self::FiveHour => 300 * 60,
            Self::Weekly => 10_080 * 60,
            Self::Other { minutes } => i64::from(minutes) * 60,
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::FiveHour => "5-hour".to_string(),
            Self::Weekly => "weekly".to_string(),
            Self::Other { minutes } => {
                if minutes > 0 && minutes % 1440 == 0 {
                    format!("{}-day", minutes / 1440)
                } else if minutes > 0 && minutes % 60 == 0 {
                    format!("{}-hour", minutes / 60)
                } else {
                    format!("{minutes}-min")
                }
            }
        }
    }

    pub fn short_key(self) -> String {
        match self {
            Self::FiveHour => "5h".into(),
            Self::Weekly => "weekly".into(),
            Self::Other { minutes } => format!("{minutes}m"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    LocalFile,
    LiveApi,
    Loopback,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalFile => "local",
            Self::LiveApi => "live",
            Self::Loopback => "app",
        }
    }

    fn is_live(self) -> bool {
        matches!(self, Self::LiveApi | Self::Loopback)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct WindowId {
    pub provider: Provider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub kind: WindowKind,
}

impl WindowId {
    pub fn new(provider: Provider, group: Option<String>, kind: WindowKind) -> Self {
        Self { provider, group, kind }
    }

    /// Canonical string key safe for JSON object maps.
    pub fn key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.provider.id(),
            self.group.as_deref().unwrap_or(""),
            self.kind.short_key()
        )
    }

    /// Human-readable short description like `"Claude · 5-hour"` or `"Antigravity · Gemini 5-hour"`.
    pub fn display_label(&self) -> String {
        let short_provider = match self.provider {
            Provider::ClaudeCode => "Claude",
            other => other.display_name(),
        };
        if let Some(group) = self.group.as_deref().filter(|s| !s.is_empty()) {
            let short_group = group.strip_suffix(" models").unwrap_or(group);
            format!("{short_provider} · {short_group} {}", self.kind.label())
        } else {
            format!("{short_provider} · {}", self.kind.label())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub provider: Provider,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub kind: WindowKind,
    pub used_pct: f32,
    /// Unix timestamp (seconds) when this window resets, or `0` if unknown.
    #[serde(default)]
    pub resets_at: i64,
    /// Unix timestamp (seconds) when this reading was observed.
    pub observed_at: i64,
    pub source: Source,
}

impl UsageWindow {
    pub fn new(
        provider: Provider,
        group: Option<String>,
        kind: WindowKind,
        used_pct: f32,
        resets_at: i64,
        observed_at: i64,
        source: Source,
    ) -> Self {
        let clamped = if used_pct.is_finite() {
            used_pct.clamp(0.0, 100.0)
        } else {
            0.0
        };
        Self {
            provider,
            group,
            kind,
            used_pct: clamped,
            resets_at,
            observed_at,
            source,
        }
    }

    pub fn id(&self) -> WindowId {
        WindowId::new(self.provider, self.group.clone(), self.kind)
    }

    pub fn remaining_pct(&self) -> f32 {
        (100.0 - self.used_pct).clamp(0.0, 100.0)
    }

    pub fn is_exhausted(&self) -> bool {
        self.used_pct >= EXHAUSTED_PCT
    }
}

/// Token usage total for the current local day.
/// `cached_input` is already included in `input`, so [`TokenTotals::total`] does not double-count it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenTotals {
    #[serde(default)]
    pub input: u64,
    #[serde(default)]
    pub output: u64,
    #[serde(default)]
    pub cached_input: u64,
    #[serde(default)]
    pub day_key: String,
}

impl TokenTotals {
    pub fn total(&self) -> u64 {
        self.input.saturating_add(self.output)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderStatus {
    #[default]
    Ok,
    NotFound,
    NotRunning,
    AuthExpired,
    RateLimited,
    Parse,
    Network,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderSnapshot {
    pub provider: Provider,
    #[serde(default)]
    pub windows: Vec<UsageWindow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_today: Option<TokenTotals>,
    #[serde(default)]
    pub status: ProviderStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_note: Option<String>,
}

impl ProviderSnapshot {
    pub fn empty(provider: Provider, status: ProviderStatus, note: Option<String>) -> Self {
        Self {
            provider,
            windows: Vec::new(),
            plan: None,
            credits: None,
            tokens_today: None,
            status,
            status_note: note,
        }
    }

    pub fn newest_observed_at(&self) -> Option<i64> {
        self.windows.iter().map(|w| w.observed_at).max()
    }
}

// ---------------------------------------------------------------- history & predictions

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryPoint {
    pub observed_at: i64,
    pub used_pct: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub windows: BTreeMap<String, Vec<HistoryPoint>>,
}

impl History {
    pub fn record(&mut self, window: &UsageWindow) {
        let key = window.id().key();
        let points = self.windows.entry(key).or_default();
        if let Some(last) = points.last_mut() {
            // Reset drop clears the cycle history before appending the new point.
            if last.used_pct - window.used_pct > RESET_DROP_PCT {
                points.clear();
            } else if window.observed_at <= last.observed_at {
                // Keep monotonically increasing samples; overwrite identical timestamp.
                if window.observed_at == last.observed_at {
                    last.used_pct = window.used_pct;
                }
                return;
            }
        }
        let points = self.windows.entry(window.id().key()).or_default();
        points.push(HistoryPoint {
            observed_at: window.observed_at,
            used_pct: window.used_pct,
        });
        if points.len() > MAX_HISTORY {
            let drain = points.len() - MAX_HISTORY;
            points.drain(0..drain);
        }
    }

    pub fn clear_window(&mut self, id: &WindowId) {
        self.windows.remove(&id.key());
    }

    pub fn points(&self, id: &WindowId) -> &[HistoryPoint] {
        self.windows.get(&id.key()).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Detect whether `curr` represents a reset relative to `prev` at time `now`.
pub fn is_reset(prev: Option<&UsageWindow>, curr: &UsageWindow, now: i64) -> bool {
    let Some(prev) = prev else { return false };
    if prev.resets_at > 0 && now >= prev.resets_at {
        return true;
    }
    if prev.used_pct - curr.used_pct > RESET_DROP_PCT {
        return true;
    }
    if prev.resets_at > 0 && curr.resets_at > prev.resets_at + RESET_JUMP_SECS {
        return true;
    }
    false
}

/// Share of the window duration elapsed at `now` (0..=100), for the "even usage" pace marker.
pub fn pace_pct(window: &UsageWindow, now: i64) -> Option<f32> {
    if window.resets_at <= 0 {
        return None;
    }
    let dur = window.kind.duration_secs();
    if dur <= 0 {
        return None;
    }
    let start = window.resets_at - dur;
    let elapsed = (now - start) as f64 / dur as f64;
    Some((elapsed * 100.0).clamp(0.0, 100.0) as f32)
}

/// Predict when `window` hits 100% using a linear rate over the last 30–60 minutes.
/// Returns `None` with fewer than 2 recent points, non-positive slope, already exhausted,
/// or when predicted runout falls at or after `resets_at`.
pub fn predict_runout(window: &UsageWindow, history: &History, now: i64) -> Option<i64> {
    if window.is_exhausted() {
        return None;
    }
    let pts = history.points(&window.id());
    if pts.len() < 2 {
        return None;
    }
    let cutoff = now - 60 * 60;
    let recent: Vec<HistoryPoint> = pts
        .iter()
        .copied()
        .filter(|p| p.observed_at >= cutoff && p.observed_at <= now + 60)
        .collect();
    if recent.len() < 2 {
        return None;
    }
    let first = recent.first()?;
    let last = recent.last()?;
    let dt = (last.observed_at - first.observed_at) as f64;
    if dt <= 0.0 {
        return None;
    }
    // Simple least-squares slope when >= 3 points for stability against single-step noise.
    let slope_per_sec = if recent.len() >= 3 {
        let n = recent.len() as f64;
        let t0 = first.observed_at as f64;
        let mut sx = 0.0;
        let mut sy = 0.0;
        let mut sxx = 0.0;
        let mut sxy = 0.0;
        for p in &recent {
            let x = p.observed_at as f64 - t0;
            let y = f64::from(p.used_pct);
            sx += x;
            sy += y;
            sxx += x * x;
            sxy += x * y;
        }
        let denom = n * sxx - sx * sx;
        if denom.abs() < 1e-6 {
            return None;
        }
        (n * sxy - sx * sy) / denom
    } else {
        f64::from(last.used_pct - first.used_pct) / dt
    };

    if !slope_per_sec.is_finite() || slope_per_sec <= 0.0 {
        return None;
    }
    let remaining = f64::from((100.0 - window.used_pct).max(0.0));
    if remaining <= 0.0 {
        return None;
    }
    let secs_left = remaining / slope_per_sec;
    if !secs_left.is_finite() || secs_left <= 0.0 || secs_left > 365.0 * 86_400.0 {
        return None;
    }
    let at = now + secs_left.round() as i64;
    if window.resets_at > 0 && at >= window.resets_at {
        return None;
    }
    Some(at)
}

// ---------------------------------------------------------------- merging

/// Merge `incoming` into `existing` for the same provider.
/// For each `WindowId`, keep the newest `observed_at`, preferring `LiveApi`/`Loopback`
/// over `LocalFile` when observations are within [`SOURCE_PREFER_SECS`].
pub fn merge_snapshot(
    existing: Option<&ProviderSnapshot>,
    incoming: ProviderSnapshot,
) -> ProviderSnapshot {
    let Some(prev) = existing else { return incoming };
    let mut by_id: BTreeMap<String, UsageWindow> = BTreeMap::new();
    for w in &prev.windows {
        by_id.insert(w.id().key(), w.clone());
    }
    for w in incoming.windows {
        let key = w.id().key();
        match by_id.get(&key) {
            Some(old) => {
                let gap = w.observed_at - old.observed_at;
                let replace = if gap.abs() <= SOURCE_PREFER_SECS {
                    if w.source.is_live() && !old.source.is_live() {
                        true
                    } else if !w.source.is_live() && old.source.is_live() {
                        false
                    } else {
                        w.observed_at >= old.observed_at
                    }
                } else {
                    w.observed_at > old.observed_at
                };
                if replace {
                    by_id.insert(key, w);
                }
            }
            None => {
                by_id.insert(key, w);
            }
        }
    }

    let mut windows: Vec<UsageWindow> = by_id.into_values().collect();
    windows.sort_by(|a, b| a.id().cmp(&b.id()));

    let tokens_today = match (prev.tokens_today.as_ref(), incoming.tokens_today.as_ref()) {
        (Some(old), Some(new)) if old.day_key == new.day_key => {
            if new.total() >= old.total() {
                Some(new.clone())
            } else {
                Some(old.clone())
            }
        }
        (_, Some(new)) => Some(new.clone()),
        (Some(old), None) => Some(old.clone()),
        (None, None) => None,
    };

    ProviderSnapshot {
        provider: incoming.provider,
        windows,
        plan: incoming.plan.or_else(|| prev.plan.clone()),
        credits: incoming.credits.or_else(|| prev.credits.clone()),
        tokens_today,
        status: incoming.status,
        status_note: incoming.status_note.or_else(|| {
            if incoming.status == ProviderStatus::Ok {
                None
            } else {
                prev.status_note.clone()
            }
        }),
    }
}

// ---------------------------------------------------------------- alert engine

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Alert {
    Threshold { window: WindowId, pct: u8 },
    RunoutSoon { window: WindowId, at: i64, resets_at: i64 },
    Exhausted { window: WindowId, resets_at: i64 },
    Reset { window: WindowId },
    ResetSoon { window: WindowId, in_secs: i64 },
}

impl Alert {
    pub fn window(&self) -> &WindowId {
        match self {
            Self::Threshold { window, .. }
            | Self::RunoutSoon { window, .. }
            | Self::Exhausted { window, .. }
            | Self::Reset { window }
            | Self::ResetSoon { window, .. } => window,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlertState {
    /// Fired keys formatted as `"<window_key>|<resets_at>|<tag>"`.
    pub fired: BTreeSet<String>,
    /// Per-window hidden cycles (`"<window_key>" -> resets_at`).
    pub hidden_cycles: BTreeMap<String, i64>,
    /// Last seen `resets_at` per window key so advancing cycles re-arm cleanly.
    pub last_cycle: BTreeMap<String, i64>,
    /// Last seen `used_pct` per window key for reset-drop detection.
    pub last_used: BTreeMap<String, f32>,
}

impl AlertState {
    fn fired_key(window: &WindowId, resets_at: i64, tag: &str) -> String {
        format!("{}|{}|{tag}", window.key(), resets_at)
    }

    fn has_fired(&self, window: &WindowId, resets_at: i64, tag: &str) -> bool {
        self.fired.contains(&Self::fired_key(window, resets_at, tag))
    }

    fn mark_fired(&mut self, window: &WindowId, resets_at: i64, tag: &str) {
        let prefix = format!("{}|", window.key());
        // Prune old cycle keys for this window when marking a new cycle.
        let keep_prefix = format!("{}|{resets_at}|", window.key());
        self.fired.retain(|k| !k.starts_with(&prefix) || k.starts_with(&keep_prefix));
        self.fired.insert(Self::fired_key(window, resets_at, tag));
    }

    pub fn hide_for_cycle(&mut self, window: &WindowId, resets_at: i64) {
        self.hidden_cycles.insert(window.key(), resets_at);
    }

    pub fn is_hidden(&self, window: &WindowId, resets_at: i64) -> bool {
        self.hidden_cycles.get(&window.key()) == Some(&resets_at)
    }

    pub fn clear_provider(&mut self, provider: Provider) {
        let prefix = format!("{}:", provider.id());
        self.fired.retain(|k| !k.starts_with(&prefix));
        self.hidden_cycles.retain(|k, _| !k.starts_with(&prefix));
    }
}

/// Evaluate all enabled providers and return any alerts due at `now`.
/// Updates `st` so each alert fires at most once per `(WindowId, resets_at)` cycle.
pub fn evaluate(
    snaps: &[ProviderSnapshot],
    hist: &History,
    st: &mut AlertState,
    cfg: &AiUsageSettings,
    now: i64,
) -> Vec<Alert> {
    let mut alerts = Vec::new();
    if !cfg.enabled {
        return alerts;
    }
    if cfg.snooze_until.is_some_and(|u| now < u) {
        return alerts;
    }

    let mut sorted_thresholds = cfg.thresholds.clone();
    sorted_thresholds.sort_unstable();
    sorted_thresholds.dedup();
    let top_threshold = sorted_thresholds.last().copied().unwrap_or(90);

    for snap in snaps {
        let ps = cfg.provider(snap.provider);
        if !ps.enabled || !ps.notify {
            continue;
        }
        for w in &snap.windows {
            let wid = w.id();
            let key = wid.key();
            let prev_cycle = st.last_cycle.get(&key).copied().unwrap_or(0);
            let prev_used = st.last_used.get(&key).copied();
            let reset_due = w.resets_at > 0 && now >= w.resets_at;
            let reset_drop = prev_used.is_some_and(|old| old - w.used_pct > RESET_DROP_PCT);
            let reset_jump = prev_cycle > 0 && w.resets_at > prev_cycle + RESET_JUMP_SECS;

            if reset_due || reset_drop || reset_jump {
                let cycle_marker = if reset_due { w.resets_at } else { w.resets_at.max(now) };
                if !st.is_hidden(&wid, w.resets_at) && cfg.notify_reset && !st.has_fired(&wid, cycle_marker, "reset") {
                    st.mark_fired(&wid, cycle_marker, "reset");
                    alerts.push(Alert::Reset { window: wid.clone() });
                }
                st.hidden_cycles.remove(&key);
                st.last_cycle.insert(key.clone(), w.resets_at);
                st.last_used.insert(key.clone(), if reset_due { 0.0 } else { w.used_pct });
                if reset_due {
                    continue;
                }
            } else {
                st.last_cycle.insert(key.clone(), w.resets_at);
                st.last_used.insert(key.clone(), w.used_pct);
            }

            if st.is_hidden(&wid, w.resets_at) {
                continue;
            }

            // Exhausted alert suppresses lower threshold alerts in the same tick.
            if w.is_exhausted() {
                if !st.has_fired(&wid, w.resets_at, "exhausted") {
                    st.mark_fired(&wid, w.resets_at, "exhausted");
                    for &pct in &sorted_thresholds {
                        st.mark_fired(&wid, w.resets_at, &format!("t{pct}"));
                    }
                    alerts.push(Alert::Exhausted {
                        window: wid.clone(),
                        resets_at: w.resets_at,
                    });
                }
            } else {
                // Fire highest newly crossed threshold; mark lower ones as seen for this cycle.
                let mut highest_new: Option<u8> = None;
                for &pct in &sorted_thresholds {
                    if w.used_pct >= f32::from(pct) {
                        let tag = format!("t{pct}");
                        if !st.has_fired(&wid, w.resets_at, &tag) {
                            st.mark_fired(&wid, w.resets_at, &tag);
                            highest_new = Some(pct);
                        }
                    }
                }
                if let Some(pct) = highest_new {
                    alerts.push(Alert::Threshold {
                        window: wid.clone(),
                        pct,
                    });
                }

                // Predicted runout warning.
                if cfg.runout_lead_minutes > 0 {
                    if let Some(runout_at) = predict_runout(w, hist, now) {
                        let lead = i64::from(cfg.runout_lead_minutes) * 60;
                        if runout_at > now
                            && runout_at - now <= lead
                            && !st.has_fired(&wid, w.resets_at, "runout")
                        {
                            st.mark_fired(&wid, w.resets_at, "runout");
                            alerts.push(Alert::RunoutSoon {
                                window: wid.clone(),
                                at: runout_at,
                                resets_at: w.resets_at,
                            });
                        }
                    }
                }
            }

            // Reset-soon reminder only while Exhausted or at/above top threshold.
            if cfg.reset_soon_lead_minutes > 0
                && w.resets_at > now
                && (w.is_exhausted() || w.used_pct >= f32::from(top_threshold))
            {
                let in_secs = w.resets_at - now;
                let lead = i64::from(cfg.reset_soon_lead_minutes) * 60;
                if in_secs <= lead && !st.has_fired(&wid, w.resets_at, "reset_soon") {
                    st.mark_fired(&wid, w.resets_at, "reset_soon");
                    alerts.push(Alert::ResetSoon {
                        window: wid.clone(),
                        in_secs,
                    });
                }
            }
        }
    }

    alerts
}

/// Earliest future Unix timestamp (seconds) when a time-only alert may fire.
/// Used to arm a single one-shot timer instead of polling.
pub fn next_wake(
    snaps: &[ProviderSnapshot],
    hist: &History,
    st: &AlertState,
    cfg: &AiUsageSettings,
    now: i64,
) -> Option<i64> {
    if !cfg.enabled {
        return None;
    }
    if let Some(until) = cfg.snooze_until.filter(|&u| u > now) {
        return Some(until);
    }

    let top_threshold = cfg.thresholds.iter().copied().max().unwrap_or(90);
    let mut best: Option<i64> = None;
    let mut consider = |t: i64| {
        if t > now {
            best = Some(best.map_or(t, |b| b.min(t)));
        }
    };

    for snap in snaps {
        let ps = cfg.provider(snap.provider);
        if !ps.enabled || !ps.notify {
            continue;
        }
        for w in &snap.windows {
            let wid = w.id();
            if st.is_hidden(&wid, w.resets_at) {
                continue;
            }
            if w.resets_at > now {
                if cfg.notify_reset && !st.has_fired(&wid, w.resets_at, "reset") {
                    consider(w.resets_at);
                }
                if cfg.reset_soon_lead_minutes > 0
                    && (w.is_exhausted() || w.used_pct >= f32::from(top_threshold))
                    && !st.has_fired(&wid, w.resets_at, "reset_soon")
                {
                    consider(w.resets_at - i64::from(cfg.reset_soon_lead_minutes) * 60);
                }
            }
            if cfg.runout_lead_minutes > 0 && !w.is_exhausted() && !st.has_fired(&wid, w.resets_at, "runout") {
                if let Some(runout_at) = predict_runout(w, hist, now) {
                    consider(runout_at - i64::from(cfg.runout_lead_minutes) * 60);
                }
            }
        }
    }
    best
}

// ---------------------------------------------------------------- persistence

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    /// Latest merged snapshot per provider, keyed by `Provider::id()`.
    pub snapshots: BTreeMap<String, ProviderSnapshot>,
    pub history: History,
    pub alerts: AlertState,
}

impl PersistedState {
    pub fn snapshot(&self, provider: Provider) -> Option<&ProviderSnapshot> {
        self.snapshots.get(provider.id())
    }

    pub fn ordered_snapshots(&self) -> Vec<ProviderSnapshot> {
        Provider::ALL
            .iter()
            .filter_map(|&p| self.snapshots.get(p.id()).cloned())
            .collect()
    }

    /// Merge an incoming snapshot, record history samples, and evaluate alerts.
    pub fn ingest(
        &mut self,
        incoming: ProviderSnapshot,
        cfg: &AiUsageSettings,
        now: i64,
    ) -> Vec<Alert> {
        let provider = incoming.provider;
        let existing = self.snapshots.get(provider.id());
        let merged = merge_snapshot(existing, incoming);
        for w in &merged.windows {
            self.history.record(w);
        }
        self.snapshots.insert(provider.id().to_string(), merged);
        let snaps = self.ordered_snapshots();
        evaluate(&snaps, &self.history, &mut self.alerts, cfg, now)
    }

    /// Evaluate time-only alerts (`Reset`, `ResetSoon`, `RunoutSoon`).
    pub fn evaluate_due(&mut self, cfg: &AiUsageSettings, now: i64) -> Vec<Alert> {
        let snaps = self.ordered_snapshots();
        evaluate(&snaps, &self.history, &mut self.alerts, cfg, now)
    }

    pub fn next_wake(&self, cfg: &AiUsageSettings, now: i64) -> Option<i64> {
        let snaps = self.ordered_snapshots();
        next_wake(&snaps, &self.history, &self.alerts, cfg, now)
    }
}

// ---------------------------------------------------------------- parsers

/// Result of parsing one Codex rollout JSONL line.
#[derive(Clone, Debug, PartialEq)]
pub struct CodexEvent {
    pub windows: Vec<UsageWindow>,
    pub tokens: Option<TokenTotals>,
    pub observed_at: i64,
}

/// Parse one line from a Codex `rollout-*.jsonl` file.
/// Returns `None` for non-`token_count` lines, unknown types, or truncated JSON.
pub fn parse_codex_line(line: &str) -> Option<CodexEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    if val.get("type").and_then(Value::as_str) != Some("event_msg") {
        return None;
    }
    let payload = val.get("payload")?;
    if payload.get("type").and_then(Value::as_str) != Some("token_count") {
        return None;
    }
    let observed_at = val
        .get("timestamp")
        .and_then(parse_timestamp_value)
        .unwrap_or(0);
    let day_key = val
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(|s| s.get(..10))
        .unwrap_or("")
        .to_string();

    let mut windows = Vec::new();
    if let Some(rl) = payload.get("rate_limits").filter(|v| v.is_object()) {
        for slot in ["primary", "secondary"] {
            let Some(node) = rl.get(slot).filter(|v| v.is_object()) else { continue };
            let Some(used) = node.get("used_percent").and_then(Value::as_f64) else { continue };
            let minutes = node
                .get("window_minutes")
                .and_then(Value::as_u64)
                .map(|m| m as u32)
                .unwrap_or(0);
            if minutes == 0 {
                continue;
            }
            let resets_at = node
                .get("resets_at")
                .and_then(parse_timestamp_value)
                .unwrap_or(0);
            windows.push(UsageWindow::new(
                Provider::Codex,
                None,
                WindowKind::from_minutes(minutes),
                used as f32,
                resets_at,
                observed_at,
                Source::LocalFile,
            ));
        }
    }

    let tokens = payload
        .pointer("/info/total_token_usage")
        .filter(|v| v.is_object())
        .map(|u| TokenTotals {
            input: u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0),
            output: u.get("output_tokens").and_then(Value::as_u64).unwrap_or(0),
            cached_input: u.get("cached_input_tokens").and_then(Value::as_u64).unwrap_or(0),
            day_key,
        });

    if windows.is_empty() && tokens.is_none() {
        return None;
    }
    Some(CodexEvent {
        windows,
        tokens,
        observed_at,
    })
}

/// Convenience helper returning just the rate-limit windows from a Codex rollout line.
pub fn parse_codex_line_windows(line: &str) -> Option<Vec<UsageWindow>> {
    let ev = parse_codex_line(line)?;
    (!ev.windows.is_empty()).then_some(ev.windows)
}

/// Parse a Claude plan-limits JSON document (`five_hour`, `seven_day`, plus any extra
/// per-model weekly windows containing `utilization` / `used_percent`).
pub fn parse_claude_usage_json(json: &str, observed_at: i64) -> Vec<UsageWindow> {
    let Ok(val) = serde_json::from_str::<Value>(json.trim()) else {
        return Vec::new();
    };
    let root = val
        .get("rate_limits")
        .filter(|v| v.is_object())
        .unwrap_or(&val);
    let Some(map) = root.as_object() else {
        return Vec::new();
    };

    let mut windows = Vec::new();
    for (k, node) in map {
        if !node.is_object() {
            continue;
        }
        let used = node
            .get("utilization")
            .or_else(|| node.get("used_percent"))
            .or_else(|| node.get("used_percentage"))
            .and_then(Value::as_f64);
        let Some(used) = used else { continue };
        let resets_at = node
            .get("resets_at")
            .or_else(|| node.get("reset_at"))
            .and_then(parse_timestamp_value)
            .unwrap_or(0);

        let (group, kind) = if k == "five_hour" {
            (None, WindowKind::FiveHour)
        } else if k == "seven_day" {
            (None, WindowKind::Weekly)
        } else if let Some(rest) = k.strip_prefix("seven_day_") {
            (Some(title_case_model(rest)), WindowKind::Weekly)
        } else if let Some(rest) = k.strip_prefix("five_hour_") {
            (Some(title_case_model(rest)), WindowKind::FiveHour)
        } else {
            continue;
        };

        windows.push(UsageWindow::new(
            Provider::ClaudeCode,
            group,
            kind,
            used as f32,
            resets_at,
            observed_at,
            Source::LocalFile,
        ));
    }
    windows.sort_by(|a, b| a.id().cmp(&b.id()));
    windows
}

fn title_case_model(s: &str) -> String {
    s.split('_')
        .filter(|p| !p.is_empty())
        .map(|part| {
            let mut ch = part.chars();
            match ch.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse an Antigravity status JSON snapshot (either nested `userStatus` shape or flat `quotas` list).
/// Groups quotas into `"Gemini models"` and `"Claude models"` and infers window length
/// from explicit fields or `resetTime` spacing (never guessing silently when missing).
pub fn parse_antigravity_status(json: &str, observed_at: i64) -> ProviderSnapshot {
    let Ok(val) = serde_json::from_str::<Value>(json.trim()) else {
        return ProviderSnapshot::empty(
            Provider::Antigravity,
            ProviderStatus::Parse,
            Some("Could not parse Antigravity usage snapshot".into()),
        );
    };

    let user = val.get("userStatus").unwrap_or(&val);
    let plan = user
        .pointer("/planStatus/planInfo/planName")
        .or_else(|| user.get("plan"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let prompt_credits = user.pointer("/planStatus/availablePromptCredits").and_then(Value::as_u64);
    let flow_credits = user.pointer("/planStatus/availableFlowCredits").and_then(Value::as_u64);
    let credits = match (prompt_credits, flow_credits) {
        (Some(p), Some(f)) => Some(format!("{p} prompt · {f} flow")),
        (Some(p), None) => Some(format!("{p} prompt credits")),
        (None, Some(f)) => Some(format!("{f} flow credits")),
        (None, None) => user.get("credits").and_then(Value::as_str).map(str::to_string),
    };

    let entries = user
        .pointer("/cascadeModelConfigData/clientModelConfigs")
        .or_else(|| user.get("quotas"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut windows_map: BTreeMap<String, UsageWindow> = BTreeMap::new();
    for entry in entries {
        let label = entry
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let model_id = entry
            .pointer("/modelOrAlias/model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let combined = format!("{label} {model_id}");
        let group = if combined.contains("gemini") {
            "Gemini models".to_string()
        } else {
            "Claude models".to_string()
        };

        let quota = entry.get("quotaInfo").unwrap_or(&entry);
        let used_pct = if let Some(rf) = quota.get("remainingFraction").and_then(Value::as_f64) {
            ((1.0 - rf) * 100.0).clamp(0.0, 100.0) as f32
        } else if let Some(up) = quota.get("usedPercent").or_else(|| quota.get("used_percent")).and_then(Value::as_f64) {
            up.clamp(0.0, 100.0) as f32
        } else {
            continue;
        };
        let resets_at = quota
            .get("resetTime")
            .or_else(|| quota.get("resets_at"))
            .and_then(parse_timestamp_value)
            .unwrap_or(0);

        let kind = if let Some(mins) = quota.get("windowMinutes").or_else(|| quota.get("window_minutes")).and_then(Value::as_u64) {
            WindowKind::from_minutes(mins as u32)
        } else if let Some(secs) = quota.get("windowSeconds").or_else(|| quota.get("window_seconds")).and_then(Value::as_u64) {
            WindowKind::from_minutes((secs / 60).max(1) as u32)
        } else if resets_at > observed_at {
            // Infer from distance to reset: <= 8 hours -> 5-hour pool, > 8 hours -> weekly pool.
            if resets_at - observed_at <= 8 * 3600 {
                WindowKind::FiveHour
            } else {
                WindowKind::Weekly
            }
        } else {
            WindowKind::Weekly
        };

        let w = UsageWindow::new(
            Provider::Antigravity,
            Some(group),
            kind,
            used_pct,
            resets_at,
            observed_at,
            Source::LocalFile,
        );
        let key = w.id().key();
        // Within a shared pool, keep the highest used_pct (most constrained model in the pool).
        match windows_map.get(&key) {
            Some(existing) if existing.used_pct >= w.used_pct => {}
            _ => {
                windows_map.insert(key, w);
            }
        }
    }

    let mut windows: Vec<UsageWindow> = windows_map.into_values().collect();
    windows.sort_by(|a, b| a.id().cmp(&b.id()));
    let status = if windows.is_empty() {
        ProviderStatus::NotRunning
    } else {
        ProviderStatus::Ok
    };

    ProviderSnapshot {
        provider: Provider::Antigravity,
        windows,
        plan,
        credits,
        tokens_today: None,
        status,
        status_note: None,
    }
}

/// Parse pasted `/usage` text copied from Antigravity (`agy`), Codex, or Claude Code.
pub fn parse_pasted_usage(
    text: &str,
    fallback_provider: Option<Provider>,
    now: i64,
) -> Option<ProviderSnapshot> {
    let lower = text.to_ascii_lowercase();
    let provider = if lower.contains("antigravity") || lower.contains("gemini") || lower.contains("agy") {
        Provider::Antigravity
    } else if lower.contains("codex") || lower.contains("openai") {
        Provider::Codex
    } else if lower.contains("claude") || lower.contains("anthropic") {
        Provider::ClaudeCode
    } else {
        fallback_provider?
    };

    let mut windows: BTreeMap<String, UsageWindow> = BTreeMap::new();
    let mut current_group: Option<String> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim().to_ascii_lowercase();
        if line.is_empty() {
            continue;
        }
        if provider == Provider::Antigravity {
            if line.contains("gemini") {
                current_group = Some("Gemini models".into());
            } else if line.contains("claude") || line.contains("other model") {
                current_group = Some("Claude models".into());
            }
        }
        // Check weekly keywords BEFORE "5h" so "resets in 2d 5h" is classified as Weekly.
        let kind = if line.contains("week")
            || line.contains("7-day")
            || line.contains("7 day")
            || line.contains("7d")
            || line.contains("seven")
        {
            Some(WindowKind::Weekly)
        } else if line.contains("5h")
            || line.contains("5-hour")
            || line.contains("5 hour")
            || line.contains("session")
            || line.contains("hourly")
        {
            Some(WindowKind::FiveHour)
        } else {
            None
        };
        let Some(kind) = kind else { continue };
        let Some(pct) = extract_percent(&line) else { continue };
        let used = if line.contains("left") || line.contains("remaining") {
            100.0 - pct
        } else {
            pct
        };
        let resets_at = extract_duration_secs(&line).map(|s| now + s).unwrap_or(0);
        let group = if provider == Provider::Antigravity {
            current_group.clone().or_else(|| Some("Gemini models".into()))
        } else {
            None
        };
        let w = UsageWindow::new(provider, group, kind, used, resets_at, now, Source::LocalFile);
        windows.insert(w.id().key(), w);
    }

    if windows.is_empty() {
        return None;
    }
    Some(ProviderSnapshot {
        provider,
        windows: windows.into_values().collect(),
        plan: None,
        credits: None,
        tokens_today: None,
        status: ProviderStatus::Ok,
        status_note: Some("From pasted /usage".into()),
    })
}

fn extract_percent(line: &str) -> Option<f32> {
    let pct_pos = line.find('%')?;
    let prefix = &line[..pct_pos];
    let start = prefix
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map_or(0, |i| i + 1);
    let num = prefix[start..].trim().parse::<f32>().ok()?;
    (0.0..=100.0).contains(&num).then_some(num)
}

fn extract_duration_secs(line: &str) -> Option<i64> {
    let tail = if let Some(idx) = line.find("in ") {
        &line[idx + 3..]
    } else {
        line
    };
    let mut total: i64 = 0;
    let mut found = false;
    let mut num = String::new();
    for ch in tail.chars() {
        if ch.is_ascii_digit() {
            num.push(ch);
        } else if !num.is_empty() {
            let v = num.parse::<i64>().unwrap_or(0);
            num.clear();
            match ch {
                'd' => {
                    total += v * 86_400;
                    found = true;
                }
                'h' => {
                    total += v * 3_600;
                    found = true;
                }
                'm' => {
                    total += v * 60;
                    found = true;
                }
                _ => {}
            }
        }
    }
    (found && total > 0).then_some(total)
}

// ---------------------------------------------------------------- timestamps & formatting

fn parse_timestamp_value(val: &Value) -> Option<i64> {
    if let Some(n) = val.as_i64() {
        // Treat millisecond epoch timestamps defensively.
        return Some(if n > 100_000_000_000 { n / 1000 } else { n });
    }
    if let Some(s) = val.as_str() {
        return parse_iso8601_utc(s);
    }
    None
}

/// Minimal RFC 3339 / ISO 8601 parser (`YYYY-MM-DDTHH:MM:SS(.frac)?(Z|±HH:MM)` -> Unix seconds).
pub fn parse_iso8601_utc(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b't' && b[10] != b' ') {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let hour: i64 = s[11..13].parse().ok()?;
    let min: i64 = s[14..16].parse().ok()?;
    let sec: i64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }

    let mut rest = &s[19..];
    if rest.starts_with('.') {
        let end = rest[1..]
            .find(|c: char| !c.is_ascii_digit())
            .map_or(rest.len(), |i| i + 1);
        rest = &rest[end..];
    }
    let tz_offset: i64 = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else if (rest.starts_with('+') || rest.starts_with('-')) && rest.len() >= 6 {
        let sign = if rest.starts_with('+') { 1 } else { -1 };
        let th: i64 = rest[1..3].parse().ok()?;
        let tm: i64 = rest[4..6].parse().ok()?;
        sign * (th * 3600 + tm * 60)
    } else {
        return None;
    };

    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + min * 60 + sec - tz_offset)
}

/// Howard Hinnant's civil-to-days algorithm (days since 1970-01-01).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = u64::from(m);
    let d = u64::from(d);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Format a relative duration like `"2 h 14 m"`, `"3 d 4 h"`, or `"10 min"`.
pub fn fmt_duration(secs: i64) -> String {
    if secs <= 0 {
        return "now".into();
    }
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    if days > 0 {
        format!("{days} d {hours} h")
    } else if hours > 0 {
        format!("{hours} h {mins} m")
    } else {
        format!("{} min", mins.max(1))
    }
}

/// Format a Unix timestamp as local-naive `HH:MM` given the local UTC offset in seconds.
pub fn fmt_hhmm(unix: i64, offset_secs: i64) -> String {
    if unix <= 0 {
        return "—".into();
    }
    let day_secs = (unix + offset_secs).rem_euclid(86_400);
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    format!("{h:02}:{m:02}")
}

/// Format token counts compactly (`12.4k`, `1.2M`).
pub fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    const CODEX_FIXTURE: &str = include_str!("../data/aiusage/codex_rollout.jsonl");
    const CLAUDE_FULL: &str = include_str!("../data/aiusage/claude_usage_full.json");
    const CLAUDE_PARTIAL: &str = include_str!("../data/aiusage/claude_usage_partial.json");
    const AG_PRO: &str = include_str!("../data/aiusage/antigravity_pro.json");
    const AG_FREE: &str = include_str!("../data/aiusage/antigravity_free_exhausted.json");

    #[test]
    fn parses_codex_fixture_with_window_minutes_and_skips_bad_lines() {
        let events: Vec<CodexEvent> = CODEX_FIXTURE.lines().filter_map(parse_codex_line).collect();
        // Line 1: session_meta (ignored), Line 2: null rate_limits (tokens only),
        // Line 3: 5h + weekly, Line 4: weekly in primary slot, Line 5: other, Line 6: truncated.
        assert_eq!(events.len(), 3);
        assert!(events[0].windows.is_empty());
        assert_eq!(events[0].tokens.as_ref().unwrap().total(), 13_500); // cached_input not double-counted

        assert_eq!(events[1].windows.len(), 2);
        assert_eq!(events[1].windows[0].kind, WindowKind::FiveHour);
        assert_eq!(events[1].windows[1].kind, WindowKind::Weekly);
        assert_eq!(events[1].tokens.as_ref().unwrap().total(), 20_200);

        // Weekly window placed in `primary` slot MUST still be classified as Weekly.
        assert_eq!(events[2].windows.len(), 1);
        assert_eq!(events[2].windows[0].kind, WindowKind::Weekly);
        assert!((events[2].windows[0].used_pct - 65.0).abs() < 0.01);
    }

    #[test]
    fn window_kind_named_by_minutes() {
        assert_eq!(WindowKind::from_minutes(300).label(), "5-hour");
        assert_eq!(WindowKind::from_minutes(10_080).label(), "weekly");
        assert_eq!(WindowKind::from_minutes(120).label(), "2-hour");
        assert_eq!(WindowKind::from_minutes(4320).label(), "3-day");
        assert_eq!(WindowKind::from_minutes(90).label(), "90-min");
    }

    #[test]
    fn parses_claude_fixtures_including_per_model_windows() {
        let now = parse_iso8601_utc("2026-12-29T12:00:00Z").unwrap();
        let full = parse_claude_usage_json(CLAUDE_FULL, now);
        assert_eq!(full.len(), 3);
        assert!(full.iter().any(|w| w.group.is_none() && w.kind == WindowKind::FiveHour && (w.used_pct - 62.5).abs() < 0.01));
        assert!(full.iter().any(|w| w.group.is_none() && w.kind == WindowKind::Weekly));
        assert!(full.iter().any(|w| w.group.as_deref() == Some("Opus") && w.kind == WindowKind::Weekly));

        let partial = parse_claude_usage_json(CLAUDE_PARTIAL, now);
        assert_eq!(partial.len(), 1);
        assert_eq!(partial[0].kind, WindowKind::FiveHour);
        assert_eq!(partial[0].resets_at, 0);
    }

    #[test]
    fn parses_antigravity_pro_and_free_exhausted_fixtures() {
        let now = parse_iso8601_utc("2026-12-29T12:00:00Z").unwrap();
        let pro = parse_antigravity_status(AG_PRO, now);
        assert_eq!(pro.status, ProviderStatus::Ok);
        assert_eq!(pro.plan.as_deref(), Some("Google AI Pro"));
        assert_eq!(pro.credits.as_deref(), Some("420 prompt · 850 flow"));
        assert_eq!(pro.windows.len(), 4);
        assert!(pro.windows.iter().any(|w| w.group.as_deref() == Some("Gemini models") && w.kind == WindowKind::FiveHour));
        assert!(pro.windows.iter().any(|w| w.group.as_deref() == Some("Claude models") && w.kind == WindowKind::Weekly));

        let free = parse_antigravity_status(AG_FREE, now);
        assert_eq!(free.plan.as_deref(), Some("Free"));
        let gemini = free.windows.iter().find(|w| w.group.as_deref() == Some("Gemini models")).unwrap();
        assert!(gemini.is_exhausted());
        let claude = free.windows.iter().find(|w| w.group.as_deref() == Some("Claude models")).unwrap();
        assert_eq!(claude.resets_at, 0);
        assert!((claude.used_pct - 20.0).abs() < 0.01);
    }

    #[test]
    fn merge_prefers_live_within_two_minutes_and_newer_otherwise() {
        let now = 1_798_540_000;
        let local = ProviderSnapshot {
            provider: Provider::ClaudeCode,
            windows: vec![UsageWindow::new(Provider::ClaudeCode, None, WindowKind::FiveHour, 40.0, now + 3600, now, Source::LocalFile)],
            plan: None,
            credits: None,
            tokens_today: None,
            status: ProviderStatus::Ok,
            status_note: None,
        };
        let live_slightly_older = ProviderSnapshot {
            provider: Provider::ClaudeCode,
            windows: vec![UsageWindow::new(Provider::ClaudeCode, None, WindowKind::FiveHour, 45.0, now + 3600, now - 60, Source::LiveApi)],
            ..ProviderSnapshot::empty(Provider::ClaudeCode, ProviderStatus::Ok, None)
        };
        let merged = merge_snapshot(Some(&local), live_slightly_older);
        assert_eq!(merged.windows[0].source, Source::LiveApi);
        assert!((merged.windows[0].used_pct - 45.0).abs() < 0.01);

        let local_much_newer = ProviderSnapshot {
            provider: Provider::ClaudeCode,
            windows: vec![UsageWindow::new(Provider::ClaudeCode, None, WindowKind::FiveHour, 55.0, now + 3600, now + 300, Source::LocalFile)],
            ..ProviderSnapshot::empty(Provider::ClaudeCode, ProviderStatus::Ok, None)
        };
        let merged2 = merge_snapshot(Some(&merged), local_much_newer);
        assert_eq!(merged2.windows[0].source, Source::LocalFile);
        assert!((merged2.windows[0].used_pct - 55.0).abs() < 0.01);
    }

    #[test]
    fn predict_runout_handles_edge_cases() {
        let now = 10_000;
        let w = UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 80.0, now + 3600, now, Source::LocalFile);
        let mut h = History::default();
        // Fewer than 2 points -> None
        h.record(&UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 80.0, now + 3600, now, Source::LocalFile));
        assert_eq!(predict_runout(&w, &h, now), None);

        // Flat / negative rate -> None
        let mut h_flat = History::default();
        h_flat.record(&UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 80.0, now + 3600, now - 1200, Source::LocalFile));
        h_flat.record(&UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 78.0, now + 3600, now, Source::LocalFile));
        assert_eq!(predict_runout(&w, &h_flat, now), None);

        // Rising fast: +20% in 600s -> +20% remaining hits 100% at now + 600s (< resets_at)
        let mut h_fast = History::default();
        h_fast.record(&UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 60.0, now + 3600, now - 600, Source::LocalFile));
        h_fast.record(&UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 80.0, now + 3600, now, Source::LocalFile));
        assert_eq!(predict_runout(&w, &h_fast, now), Some(now + 600));

        // Slow rise: +1% in 600s -> would hit 100% at now + 12000s (>= resets_at) -> None
        let mut h_slow = History::default();
        h_slow.record(&UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 79.0, now + 3600, now - 600, Source::LocalFile));
        h_slow.record(&UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 80.0, now + 3600, now, Source::LocalFile));
        assert_eq!(predict_runout(&w, &h_slow, now), None);
    }

    #[test]
    fn evaluate_dedups_per_cycle_and_skips_disabled_or_notify_off() {
        let now = 1_798_540_000;
        let mut cfg = AiUsageSettings::default();
        cfg.enabled = true;
        let snap_codex = ProviderSnapshot {
            provider: Provider::Codex,
            windows: vec![UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 92.0, now + 3000, now, Source::LocalFile)],
            ..ProviderSnapshot::empty(Provider::Codex, ProviderStatus::Ok, None)
        };
        let snap_claude = ProviderSnapshot {
            provider: Provider::ClaudeCode,
            windows: vec![UsageWindow::new(Provider::ClaudeCode, None, WindowKind::FiveHour, 95.0, now + 3000, now, Source::LocalFile)],
            ..ProviderSnapshot::empty(Provider::ClaudeCode, ProviderStatus::Ok, None)
        };
        // Turn Claude notify off -> must emit zero alerts and not affect next_wake.
        let mut ps = cfg.provider(Provider::ClaudeCode);
        ps.notify = false;
        cfg.set_provider(Provider::ClaudeCode, ps);

        let mut st = AlertState::default();
        let h = History::default();
        let alerts = evaluate(&[snap_codex.clone(), snap_claude.clone()], &h, &mut st, &cfg, now);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0], Alert::Threshold { window: WindowId::new(Provider::Codex, None, WindowKind::FiveHour), pct: 90 });

        // Re-evaluating same cycle emits nothing.
        assert!(evaluate(&[snap_codex.clone(), snap_claude.clone()], &h, &mut st, &cfg, now + 10).is_empty());

        // Turn Codex off completely -> next_wake becomes None.
        let mut codex_ps = cfg.provider(Provider::Codex);
        codex_ps.enabled = false;
        cfg.set_provider(Provider::Codex, codex_ps);
        assert_eq!(next_wake(&[snap_codex, snap_claude], &h, &st, &cfg, now), None);
    }

    #[test]
    fn reset_detection_covers_early_drop_and_cycle_jump() {
        let now = 20_000;
        let prev = UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 85.0, now + 3600, now - 60, Source::LocalFile);
        let dropped = UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 10.0, now + 3600, now, Source::LocalFile);
        assert!(is_reset(Some(&prev), &dropped, now));

        let jumped = UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 82.0, now + 10_000, now, Source::LocalFile);
        assert!(is_reset(Some(&prev), &jumped, now));

        let expired = UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 85.0, now + 3600, now + 3601, Source::LocalFile);
        assert!(is_reset(Some(&prev), &expired, now + 3601));
    }

    #[test]
    fn hide_for_cycle_and_snooze_suppress_alerts_and_wake() {
        let now = 50_000;
        let mut cfg = AiUsageSettings::default();
        cfg.enabled = true;
        let w = UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 92.0, now + 600, now, Source::LocalFile);
        let snap = ProviderSnapshot {
            provider: Provider::Codex,
            windows: vec![w.clone()],
            ..ProviderSnapshot::empty(Provider::Codex, ProviderStatus::Ok, None)
        };
        let mut st = AlertState::default();
        st.hide_for_cycle(&w.id(), w.resets_at);
        assert!(evaluate(&[snap.clone()], &History::default(), &mut st, &cfg, now).is_empty());
        assert_eq!(next_wake(&[snap.clone()], &History::default(), &st, &cfg, now), None);

        // Next cycle re-arms automatically.
        let w2 = UsageWindow::new(Provider::Codex, None, WindowKind::FiveHour, 80.0, now + 5000, now + 700, Source::LocalFile);
        let snap2 = ProviderSnapshot { provider: Provider::Codex, windows: vec![w2], ..ProviderSnapshot::empty(Provider::Codex, ProviderStatus::Ok, None) };
        let alerts = evaluate(&[snap2], &History::default(), &mut st, &cfg, now + 700);
        assert!(alerts.iter().any(|a| matches!(a, Alert::Reset { .. })));

        // Snooze suppresses alerts until snooze_until.
        cfg.snooze_until = Some(now + 3600);
        assert!(evaluate(&[snap], &History::default(), &mut AlertState::default(), &cfg, now).is_empty());
    }

    #[test]
    fn parse_pasted_usage_does_not_confuse_2d_5h_with_five_hour() {
        let now = 100_000;
        let text = "Antigravity\nGemini 5h limit: 35% used (resets in 2h 10m)\nWeekly limit: 20% used (resets in 2d 5h)\n";
        let snap = parse_pasted_usage(text, None, now).unwrap();
        assert_eq!(snap.provider, Provider::Antigravity);
        assert_eq!(snap.windows.len(), 2);
        let five = snap.windows.iter().find(|w| w.kind == WindowKind::FiveHour).unwrap();
        let week = snap.windows.iter().find(|w| w.kind == WindowKind::Weekly).unwrap();
        assert!((five.used_pct - 35.0).abs() < 0.01);
        assert!((week.used_pct - 20.0).abs() < 0.01);
        assert_eq!(week.resets_at - now, 2 * 86_400 + 5 * 3600);
    }

    #[test]
    fn persisted_state_back_compat_from_empty_json() {
        let p: PersistedState = serde_json::from_str("{}").unwrap();
        assert!(p.snapshots.is_empty());
        assert!(p.history.windows.is_empty());
        assert!(p.alerts.fired.is_empty());
    }
}
