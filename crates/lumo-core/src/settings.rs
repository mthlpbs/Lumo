//! User settings, stored as JSON next to the data store.

use crate::pomodoro::PomodoroConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum ClockFont { #[default] System, Rounded, Mono, Serif }
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum ClockColor {
    #[default]
    #[serde(alias = "windows_accent")]
    White,
    Blue,
    Mint,
    Rose,
    Gold,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusLightColor { #[default] WindowsAccent, Blue, Mint, Rose, Gold, Violet }
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum ClosedView { #[default] Time, Performance, Network, Ai }
impl ClosedView {
    pub fn step(self,forward:bool)->Self{self.step_with_ai(forward,false)}
    pub fn step_with_ai(self,forward:bool,show_ai:bool)->Self{
        let all: &[Self] = if show_ai {
            &[Self::Time, Self::Performance, Self::Network, Self::Ai]
        } else {
            &[Self::Time, Self::Performance, Self::Network]
        };
        let n = all.len();
        let i = all.iter().position(|x|*x==self).unwrap_or(0);
        all[(i + if forward { 1 } else { n - 1 }) % n]
    }
    pub fn monitors(self)->bool{matches!(self,Self::Performance|Self::Network)}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdleStyle {
    /// Small pill with a clock and battery ring.
    Clock,
    /// Small blank pill.
    Minimal,
    /// A friendly pair of blinking eyes.
    Eyes,
    /// Nothing visible until the cursor reaches the top edge.
    Hidden,
    /// A wider pill like a status bar: the date and time, the volume and
    /// the battery (the Pill style; the other styles show the clock).
    Status,
}

/// Shape and layout of the island. Pages and live activities work the same in every style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// The island attached flush to the top screen edge.
    #[default]
    #[serde(alias = "oyen", alias = "glass")]
    Classic,
    /// Pill: the island floats a little below the top edge as a capsule,
    /// with its own layouts: the time and battery at rest, the song while
    /// music plays, a rounded card when it opens.
    Pill,
}

/// Color scheme of the island, independent of [`Style`] and [`Effect`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Auto,
}

/// Surface material / backdrop effect of the island, independent of [`Style`]
/// and [`Theme`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Solid pure surface (#000000 in Dark, #F4F4F6 in Light), no blur or border.
    #[default]
    #[serde(alias = "pure", alias = "pure_black")]
    Default,
    /// Windows 11 Mica wallpaper-tinted material.
    Mica,
    /// macOS-style translucent frosted glass with subtle light rim and sheen.
    #[serde(alias = "glass", alias = "acrylic")]
    Glassmorphism,
    LiquidCrystal,
}

impl Effect {
    pub const ALL: [Self; 4] = [Self::Default, Self::Mica, Self::Glassmorphism, Self::LiquidCrystal];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Mica => "Mica",
            Self::Glassmorphism => "Glassmorphism",
            Self::LiquidCrystal => "Liquid Crystal",
        }
    }
}

/// Legacy + current values accepted under `"theme"` when reading settings.json.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawTheme {
    Dark,
    Light,
    Auto,
    // Retired/legacy values migrated safely to (Theme, Effect):
    PureBlack,
    Mica,
    Glassmorphism,
    Acrylic,
    Classic,
    Pill,
    Oyen,
    Glass,
}

fn resolve_style_theme_effect(
    style: Option<Style>,
    raw_theme: Option<RawTheme>,
    effect: Option<Effect>,
) -> (Style, Theme, Effect) {
    match (style, raw_theme, effect) {
        (s, Some(RawTheme::Dark), e) => (s.unwrap_or_default(), Theme::Dark, e.unwrap_or_default()),
        (s, Some(RawTheme::Light), e) => (s.unwrap_or_default(), Theme::Light, e.unwrap_or_default()),
        (s, Some(RawTheme::Auto), e) => (s.unwrap_or_default(), Theme::Auto, e.unwrap_or_default()),
        (s, Some(RawTheme::Mica), e) => (s.unwrap_or_default(), Theme::Dark, e.unwrap_or(Effect::Mica)),
        (s, Some(RawTheme::Glassmorphism), e) => (s.unwrap_or_default(), Theme::Dark, e.unwrap_or(Effect::Glassmorphism)),
        (None, Some(RawTheme::Pill), e) => (Style::Pill, Theme::Dark, e.unwrap_or_default()),
        (s, Some(RawTheme::PureBlack | RawTheme::Acrylic | RawTheme::Classic | RawTheme::Pill | RawTheme::Oyen | RawTheme::Glass), e) => {
            (s.unwrap_or_default(), Theme::Dark, e.unwrap_or_default())
        }
        (s, None, e) => (s.unwrap_or_default(), Theme::Dark, e.unwrap_or_default()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorChoice {
    Primary,
    /// The monitor under the cursor when Lumo starts.
    Cursor,
}

/// Bumped when defaults change in a way existing files should pick up.
pub const SETTINGS_VERSION: u32 = 12;

fn version_zero() -> u32 {
    0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaximizedRule {
    Show,
    Hide,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderSettings {
    pub enabled: bool,
    pub notify: bool,
    /// Claude Code only: optional live read preference (off by default).
    pub live: bool,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self { enabled: true, notify: true, live: false }
    }
}

/// Per-provider settings keyed by `Provider::id()`. Unknown provider IDs from
/// newer Lumo versions are preserved intact across load/save cycles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProviderSettingsMap(pub BTreeMap<String, ProviderSettings>);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiUsageSettings {
    pub enabled: bool,
    pub providers: ProviderSettingsMap,
    pub thresholds: Vec<u8>,
    pub runout_lead_minutes: u16,
    pub notify_reset: bool,
    pub reset_soon_lead_minutes: u16,
    pub chime: bool,
    pub compact_view: bool,
    pub snooze_until: Option<i64>,
}

impl Default for AiUsageSettings {
    fn default() -> Self {
        let mut map = BTreeMap::new();
        for p in crate::aiusage::Provider::ALL {
            map.insert(p.id().to_string(), ProviderSettings::default());
        }
        Self {
            enabled: false,
            providers: ProviderSettingsMap(map),
            thresholds: vec![75, 90],
            runout_lead_minutes: 20,
            notify_reset: true,
            reset_soon_lead_minutes: 10,
            chime: false,
            compact_view: false,
            snooze_until: None,
        }
    }
}

impl AiUsageSettings {
    pub fn provider(&self, p: crate::aiusage::Provider) -> ProviderSettings {
        self.providers.0.get(p.id()).cloned().unwrap_or_default()
    }

    pub fn set_provider(&mut self, p: crate::aiusage::Provider, ps: ProviderSettings) {
        self.providers.0.insert(p.id().to_string(), ps);
    }

    pub fn active(&self) -> impl Iterator<Item = crate::aiusage::Provider> + '_ {
        crate::aiusage::Provider::ALL
            .iter()
            .copied()
            .filter(|&p| self.enabled && self.provider(p).enabled)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EyeSettings {
    pub enabled: bool,
    pub minutes: u32,
    pub seconds: u32,
    pub long_after: u32,
    pub long_minutes: u32,
    pub pause_video: bool,
    pub sound_start: bool,
    pub sound_rest: bool,
    pub sound_long: bool,
}
impl Default for EyeSettings {
    fn default() -> Self {
        Self { enabled:false, minutes:20, seconds:20, long_after:120, long_minutes:15,
            pause_video:true, sound_start:false, sound_rest:false, sound_long:false }
    }
}

macro_rules! define_settings {
    (
        $(
            $(#[$meta:meta])*
            pub $field:ident : $ty:ty,
        )*
    ) => {
        #[derive(Clone, Debug, PartialEq, Serialize)]
        pub struct Settings {
            pub style: Style,
            pub theme: Theme,
            pub effect: Effect,
            $(
                $(#[$meta])*
                pub $field: $ty,
            )*
        }

        #[derive(Deserialize)]
        #[serde(default)]
        struct SettingsWire {
            style: Option<Style>,
            theme: Option<RawTheme>,
            effect: Option<Effect>,
            $(
                $(#[$meta])*
                $field: $ty,
            )*
        }

        impl Default for SettingsWire {
            fn default() -> Self {
                let d = Settings::default();
                Self {
                    style: None,
                    theme: None,
                    effect: None,
                    $(
                        $field: d.$field,
                    )*
                }
            }
        }

        impl<'de> Deserialize<'de> for Settings {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                let wire = SettingsWire::deserialize(deserializer)?;
                let (style, theme, effect) = resolve_style_theme_effect(wire.style, wire.theme, wire.effect);
                Ok(Self {
                    style,
                    theme,
                    effect,
                    $(
                        $field: wire.$field,
                    )*
                })
            }
        }
    };
}

define_settings! {
    pub eyes: EyeSettings,
    pub ai_usage: AiUsageSettings,
    /// Missing in files written before versioning (treated as 0).
    #[serde(default = "version_zero")]
    pub settings_version: u32,
    pub idle_style: IdleStyle,
    pub use_24h: bool,
    pub clock_font: ClockFont,
    pub clock_color: ClockColor,
    pub closed_scroll: bool,
    /// Click is the default; hover expansion is explicitly enabled in Settings.
    pub open_on_hover: bool,
    /// Delay before hover expands the island.
    pub hover_delay_ms: u32,
    /// Grace period after the cursor leaves before collapsing (0 = the
    /// island starts closing on the next frame).
    pub collapse_delay_ms: u32,
    /// Width of the expanded island in DIPs (bigger = roomier pages).
    pub expanded_width: f32,
    pub hide_in_fullscreen: bool,
    /// Keep the top edge clear over maximized windows. Individual apps can override this.
    pub hide_over_maximized: bool,
    /// Lowercase executable paths, so rules survive app/window title changes.
    pub maximized_apps: BTreeMap<String, MaximizedRule>,
    /// Step aside over maximized windows: the resting island turned into the
    /// Hidden look's invisible strip while an app window reached the top of
    /// the screen under it. 0.2.4 and 0.2.5 did it by default and it read as
    /// the island vanishing, so it's gone from the menu and Settings and
    /// always off (`sanitized`); the Hidden idle look is the way to keep the
    /// top edge clear. The key stays so files from those versions still load.
    pub step_aside: bool,
    pub monitor: MonitorChoice,
    pub show_media_activity: bool,
    /// Animate the equalizer bars with the playing system audio (WASAPI loopback).
    pub music_visualizer: bool,
    pub lyrics: bool,
    /// Show the inline lyrics column in expanded Music.
    pub music_lyrics: bool,
    /// Wheel over the expanded player: up is previous, down is next.
    pub music_scroll_tracks: bool,
    /// Only the closed island; the Music page still shows lyrics.
    pub island_lyrics: bool,
    /// Show the album art thumbnail on the closed island while lyrics are shown.
    pub island_lyrics_art: bool,
    /// Show the pop-out lyrics button when the current song has lyrics.
    pub lyrics_popup_button: bool,
    /// Last manually resized lyrics window size, in DIPs.
    pub lyrics_popup_width: f32,
    pub lyrics_popup_height: f32,
    /// Local music tries sidecars, then LRCLIB; music services use LRCLIB directly.
    pub local_lyrics: bool,
    /// Empty uses Windows' Music known folder, including a redirected location.
    pub music_directory: String,
    /// Save LRCLIB results only after a Music or download folder is configured.
    pub lyrics_auto_save: bool,
    /// Empty saves beside music in the configured Music folder.
    pub lyrics_download_directory: String,
    /// Romanized pronunciation under Korean and Chinese lyrics.
    pub lyrics_pronunciation: bool,
    /// Highlight synced lyrics word by word (karaoke sweep) when available.
    pub lyrics_word_by_word: bool,
    /// Shift synced lyrics: positive shows each line earlier (ms).
    pub lyrics_offset_ms: i32,
    pub hud_volume: bool,
    pub hud_power: bool,
    pub hud_bluetooth: bool,
    pub clipboard_history: bool,
    pub sounds: bool,
    /// Empty saves incoming Phone Drop files directly in Windows Downloads.
    pub phone_download_directory: String,
    /// A finite, on-demand spotlight when a focus session finishes.
    pub focus_spotlight: bool,
    pub focus_spotlight_color: FocusLightColor,
    /// Page shown first when expanding ("media", "focus", "shelf", "tasks", "clipboard").
    pub start_page: String,
    /// Remember the last page instead of `start_page`.
    pub remember_page: bool,
    pub pomodoro: PomodoroConfig,
    /// Retired background sampling preference. Old profiles load it as false;
    /// readers now run only for a visible System, compact or game view.
    pub system_history: bool,
    /// Add-ons switched on, by id (`lumo_core::addons`). Ids this version
    /// doesn't know are kept, so a newer Lumo's choices survive a save.
    pub addons: BTreeMap<String, bool>,
    /// Show over games: while a full-screen app is in front, the island
    /// shows its frame rate, the GPU's load and temperature and the CPU's
    /// load. Turning it on also keeps the island on top of full-screen apps.
    pub game_stats: bool,
    /// Show over games, readout only for a few seconds (when the game comes
    /// to the front, when the frame rate drops sharply, on Alt+Shift+F),
    /// then the island hides and Windows sends the game's frames straight to
    /// the screen. Off (the default), the readout stays while the game is in
    /// front. Its own name: the corner test build wrote `game_readout`
    /// ("peek" as its default) into the files of the people who tried it.
    pub game_peek: bool,
    /// Tell me about new versions: read the update file a couple of minutes
    /// after start and then twice a day (docs/updates.md), and say on the
    /// island once when a new version is out.
    pub update_check: bool,
    /// Download verified updates and install them on the next launch.
    pub automatic_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            settings_version: SETTINGS_VERSION,
            style: Style::Classic,
            theme: Theme::Dark,
            effect: Effect::Default,
            idle_style: IdleStyle::Clock,
            use_24h: true,
            clock_font: ClockFont::default(),
            clock_color: ClockColor::default(),
            closed_scroll: true,
            open_on_hover: false,
            hover_delay_ms: 220,
            collapse_delay_ms: 0,
            expanded_width: 620.0,
            hide_in_fullscreen: true,
            hide_over_maximized: true,
            maximized_apps: BTreeMap::new(),
            step_aside: false,
            monitor: MonitorChoice::Primary,
            show_media_activity: true,
            music_visualizer: true,
            lyrics: true,
            music_lyrics: true,
            music_scroll_tracks: true,
            island_lyrics: true,
            island_lyrics_art: true,
            lyrics_popup_button: true,
            lyrics_popup_width: 430.0,
            lyrics_popup_height: 640.0,
            local_lyrics: false,
            music_directory: String::new(),
            lyrics_auto_save: true,
            lyrics_download_directory: String::new(),
            lyrics_pronunciation: true,
            lyrics_word_by_word: true,
            lyrics_offset_ms: 0,
            hud_volume: true,
            hud_power: true,
            hud_bluetooth: true,
            clipboard_history: false,
            sounds: true,
            phone_download_directory: String::new(),
            focus_spotlight: false,
            focus_spotlight_color: FocusLightColor::default(),
            start_page: "media".into(),
            remember_page: true,
            eyes: EyeSettings::default(),
            ai_usage: AiUsageSettings::default(),
            pomodoro: PomodoroConfig::default(),
            system_history: false,
            addons: BTreeMap::new(),
            game_stats: false,
            game_peek: false,
            update_check: false,
            automatic_updates: false,
        }
    }
}

impl Settings {
    pub fn keeps_app_visible(&self, executable: &str) -> bool {
        self.maximized_apps.get(executable) == Some(&MaximizedRule::Show)
    }

    pub fn keep_app_visible(&mut self, executable: String, keep: bool) {
        if keep {
            self.maximized_apps.insert(executable, MaximizedRule::Show);
        } else {
            self.maximized_apps.remove(&executable);
        }
    }

    pub fn hide_for_maximized_app(&self, executable: &str) -> bool {
        match self.maximized_apps.get(executable) {
            Some(MaximizedRule::Show) => false,
            Some(MaximizedRule::Hide) => true,
            None => self.hide_over_maximized,
        }
    }
}

impl Settings {
    /// Show over games needs the island on top of full-screen apps, so the
    /// two follow each other: turning the readout on picks Stay on top, and
    /// picking Hide afterwards turns the readout off. `before` is the state
    /// the change started from.
    pub fn pair_game_stats(&mut self, before: &Settings) {
        if !(self.game_stats && self.hide_in_fullscreen) {
            return;
        }
        if before.game_stats && !before.hide_in_fullscreen {
            self.game_stats = false;
        } else {
            self.hide_in_fullscreen = false;
        }
    }

    /// Is the add-on `id` switched on?
    /// Clipboard history and AI usage keep their master switches on typed fields.
    pub fn addon_on(&self, id: &str) -> bool {
        if id == crate::addons::CLIPBOARD_HISTORY.id {
            return self.clipboard_history;
        }
        if id == crate::addons::AI_USAGE.id {
            return self.ai_usage.enabled;
        }
        self.addons.get(id).copied().unwrap_or(false)
    }

    pub fn set_addon(&mut self, id: &str, on: bool) {
        if id == crate::addons::CLIPBOARD_HISTORY.id {
            self.clipboard_history = on;
            return;
        }
        if id == crate::addons::AI_USAGE.id {
            self.ai_usage.enabled = on;
            return;
        }
        self.addons.insert(id.to_string(), on);
    }

    /// Whether the person has never set this add-on preference.
    pub fn addon_unset(&self, id: &str) -> bool {
        !self.addons.contains_key(id)
    }

    /// Clamp values a user may have hand-edited into nonsense.
    pub fn sanitized(mut self) -> Self {
        // Retired background sampling: readers sleep whenever no visible view needs them.
        self.system_history=false;
        // Retired calendar pages open Music when restoring older preferences.
        if matches!(self.start_page.trim().to_ascii_lowercase().as_str(), "today" | "calendar" | "calendars" | "ai") {
            self.start_page = "media".into();
        }
        // Retired add-ons must never restart from an older settings file.
        self.addons.retain(|id, _| !matches!(id.as_str(), "sholat" | "ja" | "health" | "money" | "oyenza" | "ai-usage" | "ai"));
        // The former master switch now controls the closed island only.
        self.island_lyrics &= self.lyrics;
        self.lyrics = true;
        if self.idle_style == IdleStyle::Eyes {
            self.idle_style = IdleStyle::Clock;
        }
        // Only untouched old defaults move.
        // v2: hover opens after a 220 ms dwell (140 ms caught pointers on
        // their way to browser tabs).
        if self.settings_version < 2 && self.hover_delay_ms == 140 {
            self.hover_delay_ms = 220;
        }
        // v3: the island closes as soon as the pointer leaves it (the old
        // 380 ms grace read as lag; coming back while it closes reopens it).
        if self.settings_version < 3 && self.collapse_delay_ms == 380 {
            self.collapse_delay_ms = 0;
        }
        // v4: Clipboard history became an add-on, off by default, and is
        // switched off once for everyone (it had been on by default); Add-ons
        // or the tray bring it back. A Clipboard start page opens Music.
        if self.settings_version < 4 {
            self.clipboard_history = false;
            if self.start_page == "clipboard" {
                self.start_page = "media".into();
            }
        }
        // v8: over maximized apps, reveal compact content on hover and open
        // it only on click. Normal and snapped windows stay visible.
        if self.settings_version < 8 {
            self.hide_over_maximized = true;
        }
        self.settings_version = self.settings_version.max(SETTINGS_VERSION);
        // Legacy overlap-based Step aside is replaced by maximized-app rules.
        self.step_aside = false;
        // Show over games needs the island on top of full-screen apps.
        if self.game_stats {
            self.hide_in_fullscreen = false;
        }
        self.hover_delay_ms = self.hover_delay_ms.min(2000);
        self.lyrics_offset_ms = self.lyrics_offset_ms.clamp(-5000, 5000);
        self.collapse_delay_ms = self.collapse_delay_ms.min(5000);
        if !self.expanded_width.is_finite() {
            self.expanded_width = 620.0;
        }
        self.expanded_width = self.expanded_width.clamp(480.0, 900.0);
        if !self.lyrics_popup_width.is_finite() { self.lyrics_popup_width = 430.0; }
        if !self.lyrics_popup_height.is_finite() { self.lyrics_popup_height = 640.0; }
        self.lyrics_popup_width = self.lyrics_popup_width.clamp(340.0, 1000.0);
        self.lyrics_popup_height = self.lyrics_popup_height.clamp(420.0, 1100.0);
        let p = &mut self.pomodoro;
        p.focus_min = p.focus_min.clamp(1, 180);
        p.short_break_min = p.short_break_min.clamp(1, 60);
        p.long_break_min = p.long_break_min.clamp(1, 120);
        p.long_every = p.long_every.min(12);
        p.daily_goal = p.daily_goal.min(24);
        self.ai_usage.thresholds.retain(|&t| (1..=99).contains(&t));
        self.ai_usage.thresholds.sort_unstable();
        self.ai_usage.thresholds.dedup();
        self.ai_usage.runout_lead_minutes = self.ai_usage.runout_lead_minutes.min(240);
        self.ai_usage.reset_soon_lead_minutes = self.ai_usage.reset_soon_lead_minutes.min(60);
        self
    }
}

#[cfg(test)]
mod tests {
    #[test]fn compact_cycle_has_only_time_performance_and_network_and_old_usage_is_dropped(){
        assert_eq!(ClosedView::Time.step(true),ClosedView::Performance);
        assert_eq!(ClosedView::Performance.step(true),ClosedView::Network);
        assert_eq!(ClosedView::Network.step(true),ClosedView::Time);
        assert_eq!(ClosedView::Time.step(false),ClosedView::Network);
        assert_eq!(ClosedView::Network.step_with_ai(true,true),ClosedView::Ai);
        assert_eq!(ClosedView::Ai.step_with_ai(true,true),ClosedView::Time);
        assert_eq!(ClosedView::Time.step_with_ai(false,true),ClosedView::Ai);
        let s:Settings=serde_json::from_str(r#"{"system_history":true,"addons":{"ai-usage":true},"ai_usage":{"accounts":[]}}"#).unwrap();
        let s=s.sanitized();
        assert!(!s.system_history&&!s.addon_on("ai-usage")&&!s.ai_usage.enabled&&!s.addon_on("ai_usage"));
        assert!(crate::addons::Addon::find("ai-usage").is_none());
        assert!(crate::addons::Addon::find("ai_usage").is_some());
    }
    #[test]
    fn ai_usage_settings_back_compat_and_keeps_unknown_provider_ids() {
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(!old.ai_usage.enabled);
        assert_eq!(old.ai_usage.thresholds, vec![75, 90]);
        assert!(old.ai_usage.active().next().is_none());

        let raw = r#"{"ai_usage":{"enabled":true,"providers":{"copilot":{"enabled":true,"notify":false,"live":false},"claude":{"enabled":false,"notify":true,"live":false}}}}"#;
        let loaded: Settings = serde_json::from_str(raw).unwrap();
        assert!(loaded.ai_usage.enabled);
        assert!(loaded.addon_on("ai_usage"));
        assert!(!loaded.ai_usage.provider(crate::aiusage::Provider::ClaudeCode).enabled);
        assert!(loaded.ai_usage.provider(crate::aiusage::Provider::Codex).enabled);
        let saved = serde_json::to_string(&loaded).unwrap();
        assert!(saved.contains("\"copilot\""), "unknown provider id must be preserved on save");
    }
    #[test]
    fn music_controls_default_on_for_existing_profiles_and_save_independently() {
        let old:Settings=serde_json::from_str("{}").unwrap();
        assert!(old.music_lyrics&&old.music_scroll_tracks);
        for (lyrics,scroll) in [(false,false),(false,true),(true,false),(true,true)] {
            let s=Settings{music_lyrics:lyrics,music_scroll_tracks:scroll,..old.clone()};
            let saved:Settings=serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!((saved.music_lyrics,saved.music_scroll_tracks),(lyrics,scroll));
            assert!(saved.lyrics&&saved.island_lyrics,"Music preferences are independent of lyric source and closed island");
        }
    }
    #[test]
    fn lyrics_window_preferences_survive_saving_and_reject_invalid_sizes() {
        let mut settings = Settings { lyrics_popup_button: false, lyrics_popup_width: 720.0, lyrics_popup_height: 540.0, ..Settings::default() };
        let saved: Settings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        let saved = saved.sanitized();
        assert!(!saved.lyrics_popup_button);
        assert_eq!((saved.lyrics_popup_width, saved.lyrics_popup_height), (720.0, 540.0));
        settings.lyrics_popup_width = f32::NAN;
        settings.lyrics_popup_height = f32::INFINITY;
        let clean = settings.sanitized();
        assert_eq!((clean.lyrics_popup_width, clean.lyrics_popup_height), (430.0, 640.0));
    }
    #[test]
    fn maximized_hover_reveal_migrates_and_remains_configurable() {
        let defaults = Settings::default();
        assert!(!defaults.open_on_hover && defaults.hide_over_maximized);
        let mut old: Settings = serde_json::from_str(r#"{"settings_version":7,"hide_over_maximized":false,"hover_delay_ms":400,"maximized_apps":{"editor.exe":"show"}}"#).unwrap();
        old = old.sanitized();
        assert!(!old.open_on_hover && old.hide_over_maximized);
        assert_eq!(old.hover_delay_ms, 400);
        assert!(!old.hide_for_maximized_app("editor.exe"));
        assert_eq!(old.settings_version, SETTINGS_VERSION);
        old.open_on_hover = true;
        old.hide_over_maximized = false;
        let saved: Settings = serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
        let saved = saved.sanitized();
        assert!(saved.open_on_hover && !saved.hide_over_maximized, "explicit choices must survive the next launch");
    }

    #[test]
    fn maximized_app_rules_override_the_default_and_survive_saving() {
        let mut s = Settings { hide_over_maximized: true, ..Settings::default() };
        assert!(s.hide_for_maximized_app("browser.exe"));
        s.maximized_apps.insert("music.exe".into(), MaximizedRule::Show);
        s.maximized_apps.insert("editor.exe".into(), MaximizedRule::Hide);
        s.hide_over_maximized = false;
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(!back.hide_for_maximized_app("browser.exe"));
        assert!(!back.hide_for_maximized_app("music.exe"));
        assert!(back.hide_for_maximized_app("editor.exe"));
        s.hide_over_maximized = true;
        s.keep_app_visible("browser.exe".into(), true);
        let mut back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.keeps_app_visible("browser.exe"));
        assert!(!back.hide_for_maximized_app("browser.exe"));
        assert!(back.hide_for_maximized_app("other.exe"));
        back.keep_app_visible("browser.exe".into(), false);
        assert!(!back.keeps_app_visible("browser.exe"));
        assert!(back.hide_for_maximized_app("browser.exe"));
    }

    #[test]
    fn legacy_lyrics_and_eyes_preferences_migrate_to_the_new_controls() {
        let old: Settings = serde_json::from_str(r#"{"lyrics":false,"idle_style":"eyes"}"#).unwrap();
        let s = old.sanitized();
        assert!(!s.island_lyrics);
        assert!(s.lyrics, "the expanded Music page keeps its lyrics");
        assert_eq!(s.idle_style, IdleStyle::Clock);
        assert!(!s.sanitized().island_lyrics, "a second load keeps the choice");
    }
    use super::*;

    #[test]
    fn partial_json_fills_defaults() {
        // An old file's "water" block (a retired page) is ignored.
        let s: Settings = serde_json::from_str(r#"{"idle_style":"eyes","water":{"goal_ml":1500}}"#).unwrap();
        assert_eq!(s.idle_style, IdleStyle::Eyes);
        assert_eq!(s.pomodoro.focus_min, 25);
        assert!(!s.local_lyrics);
        assert!(s.music_directory.is_empty());
        assert!(s.lyrics_auto_save);
        assert!(s.lyrics_download_directory.is_empty());
    }

    #[test]
    fn addons_are_off_until_switched_on_and_unknown_ones_survive() {
        let mut s = Settings::default();
        assert!(!s.addon_on("script"));
        s.set_addon("script", true);
        assert!(s.addon_on("script"));
        // A newer Lumo's add-on stays in the file when this one saves it.
        let s: Settings = serde_json::from_str(r#"{"addons":{"script":true,"future":true}}"#).unwrap();
        assert!(s.addon_on("script"));
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.addon_on("future"));
        // Files from before add-ons have none on.
        let old: Settings = serde_json::from_str(r#"{"settings_version":3}"#).unwrap();
        assert!(old.addons.is_empty());
    }

    #[test]
    fn an_addon_switched_off_by_hand_is_no_longer_unset() {
        let mut s = Settings::default();
        assert!(s.addon_unset("script"));
        s.set_addon("script", true);
        assert!(!s.addon_unset("script"));
        s.set_addon("script", false);
        assert!(!s.addon_unset("script"), "off by hand: the person's word, kept");
        assert!(!s.addon_on("script"));
        // It survives a save and a load.
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(!back.addon_unset("script"));
    }

    #[test]
    fn retired_addons_are_dropped_when_old_settings_are_loaded() {
        let s: Settings = serde_json::from_str(r#"{"addons":{"sholat":true,"ja":true,"health":true,"money":true,"script":true,"future":true},"prayer":{"place":"jakarta"}}"#).unwrap();
        let s = s.sanitized();
        assert!(s.addon_on("script") && s.addon_on("future"));
        for id in ["sholat", "ja", "health", "money"] {
            assert!(!s.addons.contains_key(id));
        }
        assert!(!Settings::default().update_check);
    }

    #[test]
    fn style_theme_and_effect_defaults_and_legacy_migration() {
        // Files written before style/theme/effect split keep Classic + Dark + Default.
        let s: Settings = serde_json::from_str(r#"{"idle_style":"eyes"}"#).unwrap();
        assert_eq!((s.style, s.theme, s.effect), (Style::Classic, Theme::Dark, Effect::Default));
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["style"], "classic");
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["effect"], "default");

        // Legacy shape stored under "theme" migrates cleanly to style.
        let s: Settings = serde_json::from_str(r#"{"theme":"pill"}"#).unwrap();
        assert_eq!((s.style, s.theme, s.effect), (Style::Pill, Theme::Dark, Effect::Default));

        for legacy in ["classic", "oyen", "glass", "acrylic", "pure_black"] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"theme":"{legacy}"}}"#)).unwrap();
            assert_eq!((s.style, s.theme, s.effect), (Style::Classic, Theme::Dark, Effect::Default), "legacy {legacy}");
        }

        // Retired material values stored under "theme" migrate to "effect".
        let s: Settings = serde_json::from_str(r#"{"style":"pill","theme":"mica"}"#).unwrap();
        assert_eq!((s.style, s.theme, s.effect), (Style::Pill, Theme::Dark, Effect::Mica));
        let s: Settings = serde_json::from_str(r#"{"theme":"glassmorphism"}"#).unwrap();
        assert_eq!((s.style, s.theme, s.effect), (Style::Classic, Theme::Dark, Effect::Glassmorphism));

        // Explicit style + legacy theme keeps style.
        let s: Settings = serde_json::from_str(r#"{"style":"pill","theme":"classic"}"#).unwrap();
        assert_eq!((s.style, s.theme, s.effect), (Style::Pill, Theme::Dark, Effect::Default));

        let s: Settings = serde_json::from_str(r#"{"style":"pill","theme":"light","effect":"acrylic"}"#).unwrap();
        assert_eq!((s.style, s.theme, s.effect), (Style::Pill, Theme::Light, Effect::Glassmorphism));
        assert_eq!(serde_json::to_value(&s).unwrap()["effect"], "glassmorphism");

        // All 24 independent (Style, Theme, Effect) combinations roundtrip.
        for style in [Style::Classic, Style::Pill] {
            for theme in [Theme::Dark, Theme::Light, Theme::Auto] {
                for effect in Effect::ALL {
                    let s = Settings { style, theme, effect, ..Settings::default() };
                    let j = serde_json::to_string(&s).unwrap();
                    let back: Settings = serde_json::from_str(&j).unwrap();
                    assert_eq!((back.style, back.theme, back.effect), (style, theme, effect));
                }
            }
        }
    }

    #[test]
    fn music_visualizer_defaults_on_and_roundtrips() {
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(old.music_visualizer);
        for on in [false, true] {
            let s = Settings { music_visualizer: on, ..Settings::default() };
            let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(back.music_visualizer, on);
        }
    }

    #[test]
    fn legacy_windows_accent_clock_color_migrates_to_white() {
        let s: Settings = serde_json::from_str(r#"{"clock_color":"windows_accent"}"#).unwrap();
        assert_eq!(s.clock_color, ClockColor::White);
        assert_eq!(serde_json::to_value(&s).unwrap()["clock_color"], "white");
    }

    #[test]
    fn sanitize_clamps() {
        let s = Settings { expanded_width: 5000.0, hover_delay_ms: 99999, ..Default::default() }.sanitized();
        assert_eq!(s.expanded_width, 900.0);
        assert_eq!(s.hover_delay_ms, 2000);
    }

    #[test]
    fn retired_browser_apps_and_ai_preferences_are_ignored_and_dropped() {
        let raw = r#"{"start_page":"ai","mouse_wheel_shortcuts":false,"search":{"web":true,"apps":true},"ai":{"mini_width":800},"web":{"adblocking":true},"addons":{"ai":true,"script":true}}"#;
        let settings = serde_json::from_str::<Settings>(raw).unwrap().sanitized();
        assert_eq!(settings.start_page, "media");
        assert!(!settings.addon_on("ai") && settings.addon_on("script"));
        let saved = serde_json::to_string(&settings).unwrap();
        for retired in ["\"search\"", "\"ai\"", "\"web\"", "mouse_wheel_shortcuts"] {
            assert!(!saved.contains(retired), "should drop {retired}: {saved}");
        }
    }

    #[test]
    fn migrates_old_hover_default_once() {
        let s: Settings = serde_json::from_str(r#"{"hover_delay_ms":140}"#).unwrap();
        assert_eq!(s.settings_version, 0);
        let s = s.sanitized();
        assert_eq!((s.hover_delay_ms, s.settings_version), (220, SETTINGS_VERSION));
        // A user's own choice is kept, and a current file isn't touched.
        let s: Settings = serde_json::from_str(r#"{"hover_delay_ms":90}"#).unwrap();
        assert_eq!(s.sanitized().hover_delay_ms, 90);
        let s: Settings = serde_json::from_str(r#"{"settings_version":2,"hover_delay_ms":140}"#).unwrap();
        assert_eq!(s.sanitized().hover_delay_ms, 140);
    }

    #[test]
    fn clipboard_history_goes_off_once_and_lives_in_add_ons() {
        assert!(!Settings::default().clipboard_history);
        // Every file from before 0.2.7 had it on: off once, and a Clipboard start page opens Music.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":3,"clipboard_history":true,"start_page":"clipboard"}"#).unwrap().sanitized();
        assert_eq!((s.clipboard_history, s.start_page.as_str(), s.settings_version), (false, "media", SETTINGS_VERSION));
        // Switched back on afterwards, it stays on.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":4,"clipboard_history":true}"#).unwrap().sanitized();
        assert!(s.clipboard_history);
        // The Add-ons switch and the tray's item are the same switch.
        let mut s = Settings::default();
        s.set_addon(crate::addons::CLIPBOARD_HISTORY.id, true);
        assert!(s.clipboard_history && s.addon_on("clipboard") && !s.addons.contains_key("clipboard"));
        s.clipboard_history = false;
        assert!(!s.addon_on("clipboard"));
    }

    #[test]
    fn migrates_old_collapse_grace_once() {
        // Files from 0.1.7 and earlier hold the old 380 ms grace.
        let s = serde_json::from_str::<Settings>(r#"{"settings_version":2,"collapse_delay_ms":380}"#).unwrap().sanitized();
        assert_eq!((s.collapse_delay_ms, s.settings_version), (0, SETTINGS_VERSION));
        let s = serde_json::from_str::<Settings>(r#"{"collapse_delay_ms":380,"hover_delay_ms":140}"#).unwrap().sanitized();
        assert_eq!((s.collapse_delay_ms, s.hover_delay_ms), (0, 220));
        // A grace the user chose is kept, a current file isn't touched, and 0 stays 0.
        let s: Settings = serde_json::from_str(r#"{"settings_version":2,"collapse_delay_ms":600}"#).unwrap();
        assert_eq!(s.sanitized().collapse_delay_ms, 600);
        let s: Settings = serde_json::from_str(r#"{"settings_version":3,"collapse_delay_ms":380}"#).unwrap();
        assert_eq!(s.sanitized().collapse_delay_ms, 380);
        assert_eq!(Settings::default().sanitized().collapse_delay_ms, 0);
        // A file from a newer Lumo keeps its version.
        let s: Settings = serde_json::from_str(r#"{"settings_version":12}"#).unwrap();
        assert_eq!(s.sanitized().settings_version, 12);
    }

    #[test]
    fn game_stats_and_full_screen_choice_follow_each_other() {
        // The default hides the island over full-screen apps; turning the
        // readout on keeps it on top instead.
        let before = Settings::default();
        let mut s = Settings { game_stats: true, ..before.clone() };
        s.pair_game_stats(&before);
        assert!(s.game_stats && !s.hide_in_fullscreen);
        // Picking Hide afterwards turns the readout off.
        let before = s.clone();
        let mut s = Settings { hide_in_fullscreen: true, ..before.clone() };
        s.pair_game_stats(&before);
        assert!(!s.game_stats && s.hide_in_fullscreen);
        // Stay on top alone, and the readout off, change nothing.
        let before = Settings { hide_in_fullscreen: false, ..Settings::default() };
        let mut s = before.clone();
        s.pair_game_stats(&before);
        assert_eq!(s, before);
        // A hand-edited file with both on keeps the readout, when changed
        // and when loaded.
        let mut s = Settings { game_stats: true, ..Settings::default() };
        s.pair_game_stats(&Settings::default());
        assert!(s.game_stats && !s.hide_in_fullscreen);
        let s: Settings = serde_json::from_str(r#"{"game_stats":true,"hide_in_fullscreen":true}"#).unwrap();
        let s = s.sanitized();
        assert!(s.game_stats && !s.hide_in_fullscreen);
    }

    #[test]
    fn the_readout_stays_unless_peeks_are_picked() {
        // Files from 0.2.0 and before, and from the corner test build (its
        // "peek" was its default, not a choice), get the readout that stays.
        for old in [r#"{"game_stats":true}"#, r#"{"game_stats":true,"game_readout":"peek"}"#, r#"{"game_readout":"corner"}"#] {
            let s: Settings = serde_json::from_str(old).unwrap();
            assert!(!s.game_peek, "{old}");
        }
        let s: Settings = serde_json::from_str(r#"{"game_stats":true,"game_peek":true}"#).unwrap();
        assert!(s.game_peek);
    }

    #[test]
    fn the_island_never_steps_aside() {
        assert!(!Settings::default().step_aside);
        // 0.2.4 and 0.2.5 saved Step aside, their default: the island stays now.
        let old: Settings = serde_json::from_str(r#"{"settings_version":3,"step_aside":true}"#).unwrap();
        assert!(!old.sanitized().step_aside);
    }

    #[test]
    fn roundtrip() {
        let s = Settings::default();
        let j = serde_json::to_string_pretty(&s).unwrap();
        let back: Settings = serde_json::from_str(&j).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn island_lyrics_art_defaults_true_and_roundtrips() {
        let empty: Settings = serde_json::from_str("{}").unwrap();
        assert!(empty.island_lyrics_art);
        assert!(Settings::default().island_lyrics_art);
        for val in [false, true] {
            let mut s = Settings::default();
            s.island_lyrics_art = val;
            let j = serde_json::to_string(&s).unwrap();
            let back: Settings = serde_json::from_str(&j).unwrap();
            assert_eq!(back.island_lyrics_art, val);
        }
    }
}
