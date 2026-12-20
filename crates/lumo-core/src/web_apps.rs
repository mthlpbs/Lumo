//! Installed Web Apps, device emulation presets/custom configs, and Quickball
//! docking metadata. Persisted cleanly in `store.json` (web apps) and
//! `settings.json` (Browser last device & custom device list).

use serde::{Deserialize, Serialize};

pub const MAX_WEB_APPS: usize = 64;
pub const MAX_CUSTOM_DEVICES: usize = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    #[default]
    Desktop,
    Mobile,
    Android,
    Tablet,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceConfig {
    pub kind: DeviceKind,
    pub name: String,
    pub width: u16,
    pub height: u16,
    pub mobile: bool,
    pub user_agent: String,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        Self::desktop()
    }
}

impl DeviceConfig {
    pub fn desktop() -> Self {
        Self {
            kind: DeviceKind::Desktop,
            name: "Desktop".into(),
            width: 1280,
            height: 800,
            mobile: false,
            user_agent: String::new(),
        }
    }

    pub fn iphone() -> Self {
        Self {
            kind: DeviceKind::Mobile,
            name: "iPhone".into(),
            width: 393,
            height: 852,
            mobile: true,
            user_agent: String::new(),
        }
    }

    pub fn android() -> Self {
        Self {
            kind: DeviceKind::Android,
            name: "Android".into(),
            width: 412,
            height: 915,
            mobile: true,
            user_agent: String::new(),
        }
    }

    pub fn tablet() -> Self {
        Self {
            kind: DeviceKind::Tablet,
            name: "Tablet".into(),
            width: 820,
            height: 1080,
            mobile: true,
            user_agent: String::new(),
        }
    }

    pub fn custom(name: String, width: u16, height: u16, mobile: bool) -> Self {
        let mut cfg = Self {
            kind: DeviceKind::Custom,
            name,
            width,
            height,
            mobile,
            user_agent: String::new(),
        };
        cfg.sanitize();
        cfg
    }

    pub fn presets() -> [Self; 4] {
        [Self::desktop(), Self::iphone(), Self::android(), Self::tablet()]
    }

    pub fn sanitize(&mut self) {
        self.name = self.name.trim().chars().filter(|c| !c.is_control()).take(48).collect();
        if self.name.is_empty() {
            self.name = match self.kind {
                DeviceKind::Desktop => "Desktop".into(),
                DeviceKind::Mobile => "iPhone".into(),
                DeviceKind::Android => "Android".into(),
                DeviceKind::Tablet => "Tablet".into(),
                DeviceKind::Custom => "Custom".into(),
            };
        }
        self.width = self.width.clamp(280, 3840);
        self.height = self.height.clamp(280, 2400);
        self.user_agent = self.user_agent.trim().chars().filter(|c| !c.is_control()).take(512).collect();
    }

    pub fn effective_user_agent(&self) -> &str {
        if !self.user_agent.is_empty() {
            return &self.user_agent;
        }
        match self.kind {
            DeviceKind::Desktop => {
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
            }
            DeviceKind::Mobile => {
                "Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1"
            }
            DeviceKind::Android => {
                "Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"
            }
            DeviceKind::Tablet => {
                "Mozilla/5.0 (iPad; CPU OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Mobile/15E148 Safari/604.1"
            }
            DeviceKind::Custom if self.mobile => {
                "Mozilla/5.0 (Linux; Android 15; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36"
            }
            DeviceKind::Custom => {
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
            }
        }
    }

    pub fn platform(&self) -> &'static str {
        match self.kind {
            DeviceKind::Mobile => "iPhone",
            DeviceKind::Tablet => "iPad",
            DeviceKind::Android => "Linux armv8l",
            DeviceKind::Custom if self.mobile => "Linux armv8l",
            _ => "Win32",
        }
    }

    pub fn subtitle(&self) -> String {
        if self.kind == DeviceKind::Desktop {
            "Responsive · Desktop".into()
        } else {
            let mode = if self.mobile { "Mobile" } else { "Desktop" };
            format!("{} × {} · {mode}", self.width, self.height)
        }
    }

    pub fn is_same_preset(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.name == other.name
            && self.width == other.width
            && self.height == other.height
            && self.mobile == other.mobile
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuickballSide {
    Left,
    #[default]
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebApp {
    pub id: String,
    pub name: String,
    pub url: String,
    pub icon_file: Option<String>,
    pub window_width: u16,
    pub window_height: u16,
    pub window_x: Option<i32>,
    pub window_y: Option<i32>,
    pub device: DeviceConfig,
    pub always_on_top: bool,
    pub quickball_side: QuickballSide,
    pub quickball_y: f32,
}

impl Default for WebApp {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            url: String::new(),
            icon_file: None,
            window_width: 480,
            window_height: 700,
            window_x: None,
            window_y: None,
            device: DeviceConfig::desktop(),
            always_on_top: true,
            quickball_side: QuickballSide::Right,
            quickball_y: 0.42,
        }
    }
}

impl WebApp {
    pub fn entry_id(&self) -> String {
        format!("webapp:{}", self.id)
    }

    pub fn host(&self) -> String {
        host_of(&self.url)
    }

    pub fn sanitize(&mut self) {
        self.id = sanitize_id(&self.id);
        self.name = self.name.trim().chars().filter(|c| !c.is_control()).take(64).collect();
        self.url = self.url.trim().to_string();
        self.window_width = self.window_width.clamp(280, 3840);
        self.window_height = self.window_height.clamp(240, 2400);
        self.device.sanitize();
        if !self.quickball_y.is_finite() {
            self.quickball_y = 0.42;
        }
        self.quickball_y = self.quickball_y.clamp(0.04, 0.96);
    }

    pub fn valid(&self) -> bool {
        !self.id.is_empty() && !self.name.is_empty() && crate::web::valid_url(&self.url)
    }
}

pub fn sanitize_id(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect::<String>()
        .to_ascii_lowercase()
}

pub fn make_id(url: &str) -> String {
    let host = host_of(url);
    let slug: String = host
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(28)
        .collect();
    // FNV-1a 64-bit for deterministic per-URL id.
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in url.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let prefix = if slug.is_empty() { "app" } else { slug.as_str() };
    format!("{prefix}-{:08x}", (hash ^ (hash >> 32)) as u32)
}

pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = if host.starts_with('[') {
        host.split(']').next().unwrap_or(host).trim_start_matches('[')
    } else {
        host.split(':').next().unwrap_or(host)
    };
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{authority}").to_ascii_lowercase())
}

pub fn registrable_domain(host: &str) -> String {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let h = h.strip_prefix("www.").unwrap_or(&h);
    let h = h.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(h);
    if h.is_empty() || h == "localhost" || h.parse::<std::net::IpAddr>().is_ok() {
        return h.to_string();
    }
    let labels: Vec<&str> = h.split('.').collect();
    if labels.len() <= 2 {
        return h.to_string();
    }
    let suffix2 = format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1]);
    const TWO_PART_SUFFIXES: &[&str] = &[
        "co.uk", "org.uk", "ac.uk", "gov.uk", "com.au", "net.au", "org.au", "co.jp", "ne.jp",
        "or.jp", "co.nz", "co.in", "com.br", "com.cn", "com.hk", "com.sg", "com.tw", "co.kr",
        "co.za", "com.mx", "com.tr", "com.ua", "com.my", "com.pk", "com.lk",
    ];
    let take = if TWO_PART_SUFFIXES.contains(&suffix2.as_str()) && labels.len() >= 3 {
        3
    } else {
        2
    };
    labels[labels.len() - take..].join(".")
}

pub fn same_site(url_a: &str, url_b: &str) -> bool {
    let a = registrable_domain(&host_of(url_a));
    let b = registrable_domain(&host_of(url_b));
    !a.is_empty() && a == b
}

pub fn is_auth_url(url: &str) -> bool {
    let host = host_of(url).to_ascii_lowercase();
    const AUTH_HOSTS: &[&str] = &[
        "accounts.google.com",
        "accounts.youtube.com",
        "login.microsoftonline.com",
        "login.live.com",
        "appleid.apple.com",
        "idmsa.apple.com",
        "auth0.com",
        "okta.com",
        "login.yahoo.com",
        "accounts.spotify.com",
    ];
    if AUTH_HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}"))) {
        return true;
    }
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let path_and_query = rest
        .find('/')
        .map_or("", |i| &rest[i..])
        .to_ascii_lowercase();
    const AUTH_PATHS: &[&str] = &[
        "/oauth", "/authorize", "/signin", "/sign-in", "/login", "/sso", "/saml", "/oidc",
    ];
    AUTH_PATHS.iter().any(|p| path_and_query.contains(p))
}

pub fn find_by_url<'a>(apps: &'a [WebApp], url: &str) -> Option<&'a WebApp> {
    let target_origin = origin_of(url);
    apps.iter()
        .find(|a| a.url.eq_ignore_ascii_case(url))
        .or_else(|| target_origin.and_then(|o| apps.iter().find(|a| origin_of(&a.url).as_deref() == Some(o.as_str()))))
}

pub fn sanitize(apps: &mut Vec<WebApp>) {
    let mut seen = std::collections::BTreeSet::new();
    for app in apps.iter_mut() {
        app.sanitize();
    }
    apps.retain(|a| a.valid() && seen.insert(a.id.clone()));
    apps.truncate(MAX_WEB_APPS);
}

#[allow(clippy::too_many_arguments)]
pub fn install(
    apps: &mut Vec<WebApp>,
    pins: &mut Vec<String>,
    name: &str,
    url: &str,
    icon_file: Option<String>,
    window_width: u16,
    window_height: u16,
    device: DeviceConfig,
    always_on_top: bool,
) -> Result<WebApp, String> {
    let url = url.trim();
    if !crate::web::valid_url(url) {
        return Err("Enter a valid HTTP or HTTPS website address.".into());
    }
    let clean_name: String = name.trim().chars().filter(|c| !c.is_control()).take(64).collect();
    let final_name = if clean_name.is_empty() { host_of(url) } else { clean_name };
    if final_name.is_empty() {
        return Err("Enter a name for this web app.".into());
    }
    if let Some(existing) = apps.iter_mut().find(|a| a.url.eq_ignore_ascii_case(url)) {
        existing.name = final_name;
        if icon_file.is_some() {
            existing.icon_file = icon_file;
        }
        existing.device = device;
        existing.window_width = window_width.clamp(280, 3840);
        existing.window_height = window_height.clamp(240, 2400);
        existing.always_on_top = always_on_top;
        existing.sanitize();
        let entry_id = existing.entry_id();
        if !pins.contains(&entry_id) && pins.len() < crate::search::MAX_PINS {
            pins.push(entry_id);
        }
        return Ok(existing.clone());
    }
    if apps.len() >= MAX_WEB_APPS {
        return Err("Up to 64 web apps can be installed.".into());
    }
    let mut app = WebApp {
        id: make_id(url),
        name: final_name,
        url: url.into(),
        icon_file,
        window_width: window_width.clamp(280, 3840),
        window_height: window_height.clamp(240, 2400),
        window_x: None,
        window_y: None,
        device,
        always_on_top,
        quickball_side: QuickballSide::Right,
        quickball_y: 0.42,
    };
    app.sanitize();
    let entry_id = app.entry_id();
    apps.push(app.clone());
    if !pins.contains(&entry_id) && pins.len() < crate::search::MAX_PINS {
        pins.push(entry_id);
    }
    Ok(app)
}

pub fn uninstall(apps: &mut Vec<WebApp>, pins: &mut Vec<String>, id: &str) -> Option<WebApp> {
    let idx = apps.iter().position(|a| a.id == id)?;
    let removed = apps.remove(idx);
    let entry_id = removed.entry_id();
    pins.retain(|p| p != &entry_id);
    Some(removed)
}

pub fn save_custom_device(list: &mut Vec<DeviceConfig>, mut device: DeviceConfig) {
    device.kind = DeviceKind::Custom;
    device.sanitize();
    if let Some(existing) = list.iter_mut().find(|d| d.name.eq_ignore_ascii_case(&device.name)) {
        *existing = device;
        return;
    }
    list.push(device);
    if list.len() > MAX_CUSTOM_DEVICES {
        list.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_pin_update_and_uninstall_web_app() {
        let mut apps = vec![];
        let mut pins = crate::search::default_pins();
        let app = install(
            &mut apps,
            &mut pins,
            "YouTube",
            "https://www.youtube.com/",
            Some("yt.png".into()),
            430,
            760,
            DeviceConfig::iphone(),
            true,
        )
        .unwrap();
        assert_eq!(apps.len(), 1);
        assert!(pins.contains(&app.entry_id()));
        assert_eq!(find_by_url(&apps, "https://www.youtube.com/watch?v=1").map(|a| a.id.as_str()), Some(app.id.as_str()));

        let removed = uninstall(&mut apps, &mut pins, &app.id).unwrap();
        assert_eq!(removed.name, "YouTube");
        assert!(apps.is_empty());
        assert!(!pins.contains(&removed.entry_id()));
    }

    #[test]
    fn custom_device_sanitizes_and_deduplicates() {
        let mut list = vec![];
        save_custom_device(&mut list, DeviceConfig::custom("  Mini Phone ".into(), 100, 9999, true));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Mini Phone");
        assert_eq!((list[0].width, list[0].height), (280, 2400));
        save_custom_device(&mut list, DeviceConfig::custom("mini phone".into(), 400, 800, true));
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].width, list[0].height), (400, 800));
    }

    #[test]
    fn rejects_invalid_urls() {
        let mut apps = vec![];
        let mut pins = vec![];
        assert!(install(&mut apps, &mut pins, "Bad", "javascript:alert(1)", None, 400, 600, DeviceConfig::desktop(), true).is_err());
        assert!(install(&mut apps, &mut pins, "Bad", "not a url", None, 400, 600, DeviceConfig::desktop(), true).is_err());
    }

    #[test]
    fn registrable_domain_same_site_and_auth_urls() {
        assert_eq!(registrable_domain("www.sub.example.com"), "example.com");
        assert_eq!(registrable_domain("news.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(registrable_domain("127.0.0.1"), "127.0.0.1");
        assert_eq!(registrable_domain("localhost"), "localhost");
        assert_eq!(registrable_domain("[::1]"), "::1");

        assert!(same_site("https://web.whatsapp.com/", "https://faq.whatsapp.com/123"));
        assert!(same_site("https://app.example.co.uk/home", "https://docs.example.co.uk/guide"));
        assert!(!same_site("https://app.example.co.uk/", "https://other.co.uk/"));
        assert!(!same_site("https://web.whatsapp.com/", "https://youtube.com/watch?v=1"));

        assert!(is_auth_url("https://accounts.google.com/o/oauth2/auth"));
        assert!(is_auth_url("https://tenant.auth0.com/start"));
        assert!(is_auth_url("https://example.org/SignIn?next=/app"));
        assert!(is_auth_url("https://example.org/api/oauth/callback"));
        assert!(!is_auth_url("https://github.com/mthlpbs/lumo"));
    }
}
