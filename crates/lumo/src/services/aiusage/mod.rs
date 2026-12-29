//! Event-driven AI usage watcher service.
//!
//! Runs a single worker thread ONLY while `ai_usage.enabled` is true and at
//! least one provider is switched on. Blocks on `WaitForMultipleObjects` over
//! `FindFirstChangeNotificationW` handles (one per watched folder of enabled
//! providers), a reconfigure event, and a stop event. No polling timers.

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod provider;
pub mod tail;

use crate::events::{AppEvent, EventSink};
use lumo_core::aiusage::Provider;
use lumo_core::settings::AiUsageSettings;
use provider::{local_snapshot_dir, now_unix, redact_path, LiveReason, UsageProvider};
use std::collections::BTreeMap;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread::JoinHandle;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
};
use windows::Win32::System::Threading::{
    CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, INFINITE,
};

/// Debounce after a directory write burst so multi-line writes coalesce cleanly.
const DEBOUNCE_MS: u32 = 2000;

struct SendHandle(HANDLE);
unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

enum Msg {
    Reconfigure(AiUsageSettings),
    Refresh { provider: Option<Provider>, reason: LiveReason },
    SetResting(bool),
    Stop,
}

/// Detect which provider directories currently exist on this PC (called lazily
/// when Settings opens, never on a timer).
pub fn detect_presence() -> BTreeMap<String, bool> {
    let mut map = BTreeMap::new();
    map.insert(Provider::Codex.id().to_string(), codex::CodexProvider::detected());
    map.insert(Provider::ClaudeCode.id().to_string(), claude::ClaudeProvider::detected());
    map.insert(Provider::Antigravity.id().to_string(), antigravity::AntigravityProvider::detected());
    map
}

/// Return the local folder to open for `provider`'s "Open folder" action.
pub fn provider_folder(provider: Provider) -> Option<PathBuf> {
    match provider {
        Provider::Codex => codex::codex_root().filter(|p| p.exists()),
        Provider::ClaudeCode => claude::claude_root().filter(|p| p.exists()),
        Provider::Antigravity => antigravity::antigravity_dirs().into_iter().next(),
        _ => local_snapshot_dir(),
    }
    .or_else(local_snapshot_dir)
}

/// Write a pasted `/usage` JSON snapshot into `%LOCALAPPDATA%\Lumo\ai-usage`
/// when desired so external tooling can also inspect it. Never stores tokens.
pub fn ensure_snapshot_dir() -> Option<PathBuf> {
    let dir = local_snapshot_dir()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

pub struct AiUsageService {
    tx: Sender<Msg>,
    wake: SendHandle,
    stop: SendHandle,
    thread: Option<JoinHandle<()>>,
    resting: Arc<AtomicBool>,
}

impl AiUsageService {
    /// Start the watcher only when the master switch is on and at least one
    /// provider is enabled.
    pub fn start(sink: EventSink, cfg: AiUsageSettings, resting: bool) -> Option<Self> {
        if !cfg.enabled || cfg.active().next().is_none() {
            return None;
        }
        let wake = unsafe { CreateEventW(None, false, false, None).ok()? };
        let stop = unsafe { CreateEventW(None, true, false, None).ok()? };
        let wake_worker = wake.0 as isize;
        let stop_worker = stop.0 as isize;
        let (tx, rx) = mpsc::channel();
        let rest_flag = Arc::new(AtomicBool::new(resting));
        let rest_worker = rest_flag.clone();

        let thread = std::thread::Builder::new()
            .name("lumo-aiusage".into())
            .spawn(move || {
                let wake_h = HANDLE(wake_worker as *mut core::ffi::c_void);
                let stop_h = HANDLE(stop_worker as *mut core::ffi::c_void);
                worker_loop(sink, cfg, rx, wake_h, stop_h, rest_worker);
            })
            .ok()?;

        crate::pinfo!("aiusage: watcher started");
        Some(Self {
            tx,
            wake: SendHandle(wake),
            stop: SendHandle(stop),
            thread: Some(thread),
            resting: rest_flag,
        })
    }

    pub fn reconfigure(&self, cfg: AiUsageSettings) {
        let _ = self.tx.send(Msg::Reconfigure(cfg));
        unsafe {
            let _ = SetEvent(self.wake.0);
        }
    }

    pub fn refresh(&self, provider: Option<Provider>, reason: LiveReason) {
        let _ = self.tx.send(Msg::Refresh { provider, reason });
        unsafe {
            let _ = SetEvent(self.wake.0);
        }
    }

    /// Pause filesystem handling and refreshes while locked, display-off, or
    /// battery saver is active. Drains queued changes upon resume.
    pub fn set_resting(&self, resting: bool) {
        let prev = self.resting.swap(resting, Ordering::Relaxed);
        if prev != resting {
            let _ = self.tx.send(Msg::SetResting(resting));
            unsafe {
                let _ = SetEvent(self.wake.0);
            }
        }
    }

    pub fn stop(mut self) {
        let _ = self.tx.send(Msg::Stop);
        unsafe {
            let _ = SetEvent(self.stop.0);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe {
            let _ = CloseHandle(self.wake.0);
            let _ = CloseHandle(self.stop.0);
        }
        crate::pinfo!("aiusage: watcher stopped");
    }
}

impl Drop for AiUsageService {
    fn drop(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = self.tx.send(Msg::Stop);
            unsafe {
                let _ = SetEvent(self.stop.0);
            }
            let _ = t.join();
            unsafe {
                let _ = CloseHandle(self.wake.0);
                let _ = CloseHandle(self.stop.0);
            }
        }
    }
}

struct WatchEntry {
    handle: HANDLE,
    dir: PathBuf,
    provider: Provider,
}

fn build_providers(cfg: &AiUsageSettings) -> Vec<Box<dyn UsageProvider>> {
    let mut out: Vec<Box<dyn UsageProvider>> = Vec::new();
    if !cfg.enabled {
        return out;
    }
    for p in cfg.active() {
        let boxed: Box<dyn UsageProvider> = match p {
            Provider::Codex => Box::new(codex::CodexProvider::new()),
            Provider::ClaudeCode => Box::new(claude::ClaudeProvider::new(cfg.provider(p).live)),
            Provider::Antigravity => Box::new(antigravity::AntigravityProvider::new()),
            _ => continue,
        };
        out.push(boxed);
    }
    out
}

fn open_watches(providers: &[Box<dyn UsageProvider>]) -> Vec<WatchEntry> {
    let mut watches = Vec::new();
    let flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
    // WaitForMultipleObjects supports at most MAXIMUM_WAIT_OBJECTS (64); reserve 2 for stop/wake.
    for prov in providers {
        for dir in prov.watch_dirs() {
            if watches.len() >= 60 {
                break;
            }
            if !dir.exists() {
                continue;
            }
            if let Some(h) = find_first_change(&dir, flags) {
                watches.push(WatchEntry {
                    handle: h,
                    dir,
                    provider: prov.kind(),
                });
            }
        }
    }
    watches
}

fn close_watches(watches: &mut Vec<WatchEntry>) {
    for w in watches.drain(..) {
        unsafe {
            let _ = FindCloseChangeNotification(w.handle);
        }
    }
}

fn find_first_change(dir: &Path, flags: windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE) -> Option<HANDLE> {
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    match unsafe { FindFirstChangeNotificationW(PCWSTR(wide.as_ptr()), true, flags) } {
        Ok(h) if !h.is_invalid() => Some(h),
        _ => {
            crate::pwarn!("aiusage: could not watch {}", redact_path(dir));
            None
        }
    }
}

fn worker_loop(
    sink: EventSink,
    initial_cfg: AiUsageSettings,
    rx: Receiver<Msg>,
    wake_h: HANDLE,
    stop_h: HANDLE,
    resting: Arc<AtomicBool>,
) {
    let mut providers = build_providers(&initial_cfg);
    if !resting.load(Ordering::Relaxed) {
        for prov in &mut providers {
            if let Some(snap) = prov.initial() {
                sink.send(AppEvent::AiUsage(snap));
            }
        }
    }
    let mut watches = open_watches(&providers);
    let mut dirty_providers: Vec<Provider> = Vec::new();
    let mut pending_while_resting = false;

    loop {
        let mut handles = Vec::with_capacity(2 + watches.len());
        handles.push(stop_h);
        handles.push(wake_h);
        for w in &watches {
            handles.push(w.handle);
        }

        let wait_ms = if !dirty_providers.is_empty() && !resting.load(Ordering::Relaxed) {
            DEBOUNCE_MS
        } else {
            INFINITE
        };

        let res = unsafe { WaitForMultipleObjects(&handles, false, wait_ms) };
        if res == WAIT_FAILED {
            break;
        }
        if res == WAIT_OBJECT_0 {
            break; // Stop event
        }

        if res.0 == WAIT_OBJECT_0.0.wrapping_add(1) || res == WAIT_TIMEOUT {
            // Drain all pending control messages.
            let mut should_stop = false;
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Stop => should_stop = true,
                    Msg::Reconfigure(cfg) => {
                        close_watches(&mut watches);
                        dirty_providers.clear();
                        providers = build_providers(&cfg);
                        if providers.is_empty() {
                            should_stop = true;
                        } else {
                            if !resting.load(Ordering::Relaxed) {
                                for prov in &mut providers {
                                    if let Some(snap) = prov.initial() {
                                        sink.send(AppEvent::AiUsage(snap));
                                    }
                                }
                            }
                            watches = open_watches(&providers);
                        }
                    }
                    Msg::SetResting(is_resting) => {
                        if !is_resting && pending_while_resting {
                            pending_while_resting = false;
                            for prov in &mut providers {
                                if let Some(snap) = prov.on_change(&[]) {
                                    sink.send(AppEvent::AiUsage(snap));
                                }
                            }
                        }
                    }
                    Msg::Refresh { provider, reason } => {
                        if resting.load(Ordering::Relaxed) {
                            pending_while_resting = true;
                            continue;
                        }
                        let now = now_unix();
                        for prov in &mut providers {
                            if provider.is_some() && provider != Some(prov.kind()) {
                                continue;
                            }
                            if prov.wants_live(reason, now) {
                                let snap = prov.live().or_else(|| prov.on_change(&[]));
                                if let Some(s) = snap {
                                    sink.send(AppEvent::AiUsage(s));
                                }
                            } else if reason == LiveReason::ManualRefresh {
                                if let Some(s) = prov.on_change(&[]) {
                                    sink.send(AppEvent::AiUsage(s));
                                }
                            }
                        }
                    }
                }
            }
            if should_stop {
                break;
            }
            if res == WAIT_TIMEOUT && !dirty_providers.is_empty() && !resting.load(Ordering::Relaxed) {
                let batch = std::mem::take(&mut dirty_providers);
                for kind in batch {
                    if let Some(prov) = providers.iter_mut().find(|p| p.kind() == kind) {
                        let dirs: Vec<PathBuf> = watches
                            .iter()
                            .filter(|w| w.provider == kind)
                            .map(|w| w.dir.clone())
                            .collect();
                        if let Some(snap) = prov.on_change(&dirs) {
                            sink.send(AppEvent::AiUsage(snap));
                        }
                    }
                }
            }
            unsafe {
                let _ = ResetEvent(wake_h);
            }
            continue;
        }

        // Folder notification fired.
        let idx = res.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if let Some(w) = watches.get(idx - 2) {
            let kind = w.provider;
            let _ = unsafe { FindNextChangeNotification(w.handle) };
            // Ignore changes while locked/display-off/battery-saver; drain on resume.
            if resting.load(Ordering::Relaxed) {
                pending_while_resting = true;
            } else if !dirty_providers.contains(&kind) {
                dirty_providers.push(kind);
            }
        }
    }

    close_watches(&mut watches);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Threading::GetCurrentThread;

    #[link(name = "kernel32")]
    extern "system" {
        fn QueryThreadCycleTime(thread: HANDLE, cycle_time: *mut u64) -> i32;
    }

    #[test]
    fn start_returns_none_when_disabled_or_no_providers() {
        let (tx, _rx) = mpsc::channel();
        let sink = EventSink::new(tx, crate::events::SendHwnd(0));
        let mut cfg = AiUsageSettings::default();
        assert!(AiUsageService::start(sink.clone(), cfg.clone(), false).is_none());

        cfg.enabled = true;
        for &p in Provider::ALL {
            let mut ps = cfg.provider(p);
            ps.enabled = false;
            cfg.set_provider(p, ps);
        }
        assert!(AiUsageService::start(sink, cfg, false).is_none());
    }

    #[test]
    fn idle_watcher_cpu_cycles() {
        let dir = std::env::temp_dir().join(format!("lumo-aiusage-cycles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let watch = find_first_change(&dir, flags).unwrap();
        let stop = unsafe { CreateEventW(None, true, false, None).unwrap() };
        let stop_raw = stop.0 as isize;
        let watch_raw = watch.0 as isize;
        let (tx, rx) = mpsc::channel::<u64>();

        let handle = std::thread::spawn(move || {
            let mut before = 0u64;
            let mut after = 0u64;
            let handles = [
                HANDLE(stop_raw as *mut core::ffi::c_void),
                HANDLE(watch_raw as *mut core::ffi::c_void),
            ];
            unsafe {
                let _ = QueryThreadCycleTime(GetCurrentThread(), &mut before);
                let _ = WaitForMultipleObjects(&handles, false, 1000);
                let _ = QueryThreadCycleTime(GetCurrentThread(), &mut after);
            }
            let _ = tx.send(after.saturating_sub(before));
        });

        std::thread::sleep(std::time::Duration::from_millis(1100));
        unsafe {
            let _ = SetEvent(stop);
        }
        handle.join().unwrap();
        let cycles = rx.recv().unwrap();
        unsafe {
            let _ = FindCloseChangeNotification(watch);
            let _ = CloseHandle(stop);
        }
        let _ = std::fs::remove_dir_all(&dir);
        println!("idle_watcher_cpu_cycles (1s blocked wait): {cycles} cycles");
        assert!(cycles < 20_000_000, "idle blocked wait used unexpectedly many cycles: {cycles}");
    }
}
