//! Side effects requested by pages; executed by the app after each frame.

use crate::pages::PageKind;

#[derive(Clone, Debug, PartialEq)]
pub enum MediaCmd {
    PlayPause,
    Next,
    Prev,
    /// Seek to absolute position in seconds.
    Seek(f64),
    /// The pointer reached the progress bar or the back button: get ready
    /// (Apple Music's own controls are looked up before the press, not during it).
    Prepare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// Gentle chime (timer finished, reminder).
    Chime,
    /// Short tick (button feedback) — currently unused.
    Tick,
}

/// Phone drop (the Shelf's phone panel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneCmd {
    /// Start it (or try again after an error).
    Open,
    /// Stop it; files still coming in are dropped.
    Close,
    /// Answer the phone's question.
    Answer { id: u64, accept: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderPick {
    Directory,
    LyricsDirectory,
    PhoneInbox,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    ChoosePhoneDownloadDirectory,
    PreviewFocusSpotlight,
    Media(MediaCmd),
    ChooseMusicDirectory,
    ChooseLyricsDownloadDirectory,
    /// Open a file/folder with its default handler.
    OpenPath(String),
    /// Show a file in Explorer.
    RevealPath(String),
    /// Begin an OLE drag of these paths out of the island.
    DragOut(Vec<String>),
    /// Request a thumbnail for a shelf item (async; arrives as `AppEvent::ShelfThumb`).
    LoadThumb(String),
    /// Put text on the clipboard (not re-recorded into history).
    CopyText(String),
    /// Give the island keyboard focus for a text field.
    FocusText,
    /// The Script page's Paste: the clipboard's text, line breaks kept,
    /// becomes the script.
    ScriptPaste,
    /// The Script page's Record: Lumo Recorder records the screen
    /// the island is on (`services::recorder`).
    RecordScreen,
    /// Drop keyboard focus.
    BlurText,
    /// Persist `AppState::store` soon.
    SaveStore,
    /// Persist `AppState::settings` now (after a page toggled a setting).
    SaveSettings,
    /// Open or restore the standalone Settings window.
    OpenSettings,
    TestEyes,
    EyeSettings,
    OpenUpdateSettings,
    CheckUpdates,
    OpenLyricsWindow,
    CloseLyricsWindow,
    SetPage(PageKind),
    /// Keep the island open even when the cursor leaves.
    SetPinned(bool),
    Collapse,
    Play(Sound),
    /// Open a URL in the default browser.
    OpenUrl(String),
    /// Update to the offered version once Setup is downloaded, or open its release page.
    Update,
    /// Start with Windows on or off (the Settings page's switch).
    SetAutostart(bool),
    /// Request an app's icon for the System page (arrives in `AppState::app_icons`).
    LoadAppIcon(String),
    /// Show over games: find out whether Windows lets Lumo read frames
    /// (the answer lands in `AppState::game.access`).
    CheckFps,
    /// Show over games: ask Windows once for the right to read frames.
    AllowFps,
    Phone(PhoneCmd),
    /// Refresh AI usage snapshots (None = all enabled providers).
    AiUsageRefresh { provider: Option<lumo_core::aiusage::Provider> },
    /// Hide an AI usage window's notices for its current reset cycle.
    AiUsageHide { window: lumo_core::aiusage::WindowId },
    /// Snooze AI usage alerts until Unix seconds (None = resume).
    AiUsageSnooze { until: Option<i64> },
    /// Open a provider's local folder in Explorer.
    AiUsageOpenFolder(lumo_core::aiusage::Provider),
    /// Toggle an individual AI provider on/off (persisted via SaveSettings).
    AiUsageSetProvider { provider: lumo_core::aiusage::Provider, enabled: bool },
    /// Open Settings window directly to the AI usage section.
    AiUsageSettings,
    /// Parse pasted `/usage` output from clipboard into AI usage state.
    AiUsagePaste(Option<lumo_core::aiusage::Provider>),
    /// Show a sample AI usage threshold notice on the closed island.
    TestAiUsageNotice,
}
