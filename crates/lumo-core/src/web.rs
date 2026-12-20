//! Preferences for the two on-demand embedded web surfaces.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatSite {
    pub id: u64,
    pub name: String,
    pub url: String,
}
pub fn default_sites() -> Vec<ChatSite> {
    [
        ("ChatGPT", "https://chatgpt.com/"),
        ("Gemini", "https://gemini.google.com/app"),
        ("Claude", "https://claude.ai/"),
        ("Muse", "https://muse.ai/"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, url))| ChatSite {
        id: i as u64 + 1,
        name: name.into(),
        url: url.into(),
    })
    .collect()
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    #[serde(skip, default="default_sites")]
    pub chat_sites: Vec<ChatSite>,
    #[serde(alias="filtering")]
    pub adblocking: bool,
    pub last_device: crate::web_apps::DeviceConfig,
    pub custom_devices: Vec<crate::web_apps::DeviceConfig>,
    pub last_url: String,
    pub always_on_top: bool,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub quickball_side: crate::web_apps::QuickballSide,
    pub quickball_y: f32,
    pub alerts: bool,
    pub badge: u8,
    #[serde(default)]
    pub reset_legacy_notification_denies: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            chat_sites: default_sites(),
            adblocking: true,
            last_device: crate::web_apps::DeviceConfig::desktop(),
            custom_devices: Vec::new(),
            last_url: String::new(),
            always_on_top: true,
            window_x: None,
            window_y: None,
            quickball_side: crate::web_apps::QuickballSide::Right,
            quickball_y: 0.42,
            alerts:true, badge:2,
            reset_legacy_notification_denies: false,
        }
    }
}
/// Explicit HTTP(S) addresses only. Exclude credentials and ambiguous hosts.
pub fn valid_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "https" | "http")
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let port_ok = |port: &str| {
        port.is_empty()
            || port
                .strip_prefix(':')
                .is_some_and(|p| !p.is_empty() && p.parse::<u16>().is_ok_and(|n| n > 0))
    };
    if let Some(ip) = authority.strip_prefix('[') {
        return ip
            .split_once(']')
            .is_some_and(|(ip, port)| ip.parse::<std::net::Ipv6Addr>().is_ok() && port_ok(port));
    }
    let (host, port) = authority
        .find(':')
        .map_or((authority, ""), |i| (&authority[..i], &authority[i..]));
    let host = host.trim_end_matches('.');
    !host.is_empty()
        && host.len() <= 253
        && port_ok(port)
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
impl Config {
    pub fn sanitize(&mut self) {
        self.chat_sites = default_sites();
        self.last_device.sanitize();
        for d in &mut self.custom_devices {
            d.kind = crate::web_apps::DeviceKind::Custom;
            d.sanitize();
        }
        self.custom_devices.truncate(crate::web_apps::MAX_CUSTOM_DEVICES);
        if !self.last_url.is_empty() && !valid_url(&self.last_url) {
            self.last_url.clear();
        }
        if !self.quickball_y.is_finite() {
            self.quickball_y = 0.42;
        }
        self.quickball_y = self.quickball_y.clamp(0.04, 0.96);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_filter_list_settings_are_retired_but_the_switch_survives() {
        let c:Config=serde_json::from_str(r#"{"filtering":true,"custom_filters":"old","subscriptions":[{"url":"https://old.test/","enabled":true}]}"#).unwrap();
        assert!(c.adblocking);
        let saved=serde_json::to_string(&c).unwrap();
        for old in ["custom_filters","subscriptions","filtering","default_lists_version"] {assert!(!saved.contains(old));}
    }
    #[test]
    fn removed_sites_stay_removed_and_old_settings_get_defaults() {
        let mut config: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(config.chat_sites.len(), 4);
        config.chat_sites.clear();
        let mut restored: Config =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        restored.sanitize();
        assert_eq!(restored.chat_sites, default_sites());
        for bad in [
            "javascript:alert(1)",
            "https://",
            "https://a@b/",
            "https://a b/",
            "https://:443/",
            "https://[invalid]/",
            "https://example.com:99999/",
            "https://example.com\\evil.test/",
        ] {
            assert!(!valid_url(bad));
        }
        for good in [
            "https://example.com/room",
            "http://localhost:8080/",
            "https://[::1]:8443/",
        ] {
            assert!(valid_url(good));
        }
    }
}
