//! Web AI companion workspace configuration (ChatGPT, Gemini, Claude, Muse).
//! Legacy API-provider JSON fields in older settings.json files are ignored
//! automatically via `#[serde(default)]`.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub horizontal_scroll: bool,
    pub keep_open: bool,
    pub mini_width: u16,
    pub mini_height: u16,
    pub last_site: String,
    pub mobile: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            horizontal_scroll: true,
            keep_open: false,
            mini_width: 412,
            mini_height: 700,
            last_site: "chatgpt".into(),
            mobile: true,
        }
    }
}

impl Config {
    pub fn sanitize(&mut self) {
        self.mini_width = self.mini_width.clamp(340, 1920);
        self.mini_height = self.mini_height.clamp(360, 1600);
        if !matches!(self.last_site.as_str(), "chatgpt" | "gemini" | "claude" | "muse") {
            self.last_site = "chatgpt".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_api_fields_are_ignored_on_load() {
        let legacy = r#"{"provider":"openai","default_model":"gpt-4o","profiles":{},"horizontal_scroll":false,"keep_open":true,"mini_width":700,"mini_height":800}"#;
        let mut cfg: Config = serde_json::from_str(legacy).unwrap();
        cfg.sanitize();
        assert!(!cfg.horizontal_scroll);
        assert!(cfg.keep_open);
        assert_eq!((cfg.mini_width, cfg.mini_height), (700, 800));
        assert_eq!(cfg.last_site, "chatgpt");
        let saved = serde_json::to_string(&cfg).unwrap();
        assert!(!saved.contains("provider"));
        assert!(!saved.contains("default_model"));
    }
}
