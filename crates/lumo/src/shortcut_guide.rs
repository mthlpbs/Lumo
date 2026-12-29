//! The guide describes implemented input routes; it registers no hotkeys.
pub const GROUPS: &[(&str, &[(&str, &str)])] = &[
    ("Navigation", &[
        ("Scroll up / down", "Over the closed island: cycle compact views (time, performance, network)"),
        ("Horizontal swipe or wheel on tabs", "Switch between open island pages"),
        ("Scroll over Music player", "Previous or next track, when enabled"),
        ("Scroll left / right over Music", "Right-to-left for previous track, left-to-right for next track"),
        ("Two-finger tap (right-click) on Music", "Play or pause the current track"),
    ]),
    ("Other controls", &[
        ("Alt + Shift + S", "Pause or resume Script reading, when enabled"),
        ("Alt + Shift + F", "Hide or show the game readout while a game is in front"),
    ]),
];
