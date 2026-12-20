//! Shared borderless browser and installed app controls.
use crate::{
    gfx::{Image, TextStyle, Weight},
    icons::Icon,
    search_web::{display_address, Action, Navigation},
    ui::{wid, wid_n, Input, PillStyle, Ui},
};
use lumo_core::{
    geom::{palette, Color, Point, Rect},
    pinned_sites::PinnedSite,
    search::Engine,
    web_apps::{host_of, same_site, DeviceConfig, DeviceKind},
};

pub const BAR_H: f32 = 40.0;
pub const WEBAPP_BAR_H: f32 = 40.0;
pub const SIDEBAR_W: f32 = 48.0;
pub const WINDOW_RADIUS: f32 = 14.0;
pub const VIEW_RADIUS: f32 = 0.0;
pub const FRAME_BG: Color = Color::hex(0x17191F);

const ACCENT_BLUE: Color = Color::hex(0x387BFF);
const ACCENT_BLUE_LIGHT: Color = Color::hex(0x7FB0FF);
const CLOSE_HOVER_RED: Color = Color::hex(0xE5484D);

struct TopBarPalette {
    base: Color,
    bar_tint: Color,
    fg: Color,
    fg_dim: Color,
    fg_disabled: Color,
    pill_bg: Color,
    addr_bg: Color,
    pill_border: Color,
    hover_bg: Color,
    active_bg: Color,
    sep: Color,
    divider: Color,
    sheen_top: f32,
    sheen_bot: f32,
    rim: Color,
    accent: Color,
    pin_bg: Color,
}

impl TopBarPalette {
    fn from_theme(theme: Option<Color>, app_accent: Color) -> Self {
        let base = theme.unwrap_or(FRAME_BG);
        let luma = 0.2126 * base.r + 0.7152 * base.g + 0.0722 * base.b;
        let is_light = luma > 0.56;
        if is_light {
            let accent = if 0.2126 * app_accent.r + 0.7152 * app_accent.g + 0.0722 * app_accent.b > 0.65 {
                Color::hex(0x0A68B8)
            } else {
                app_accent
            };
            Self {
                base: Color::rgba(base.r, base.g, base.b, 1.0),
                bar_tint: base.with_alpha(0.62),
                fg: Color::rgba(0.08, 0.09, 0.12, 0.94),
                fg_dim: Color::rgba(0.08, 0.09, 0.12, 0.60),
                fg_disabled: Color::rgba(0.08, 0.09, 0.12, 0.28),
                pill_bg: Color::black(0.08),
                addr_bg: Color::black(0.07),
                pill_border: Color::black(0.11),
                hover_bg: Color::black(0.07),
                active_bg: Color::black(0.11),
                sep: Color::black(0.12),
                divider: Color::black(0.10),
                sheen_top: 0.22,
                sheen_bot: 0.02,
                rim: Color::white(0.45),
                accent,
                pin_bg: ACCENT_BLUE.with_alpha(0.16),
            }
        } else {
            Self {
                base: Color::rgba(base.r, base.g, base.b, 1.0),
                bar_tint: base.with_alpha(if theme.is_some() { 0.58 } else { 0.86 }),
                fg: Color::hex(0xE6E8EE),
                fg_dim: Color::hex(0x8E95A5),
                fg_disabled: Color::white(0.30),
                pill_bg: Color::white(0.09),
                addr_bg: if theme.is_some() { Color::black(0.24) } else { Color::hex(0x23262E) },
                pill_border: Color::white(0.08),
                hover_bg: Color::white(0.08),
                active_bg: Color::white(0.11),
                sep: Color::white(0.10),
                divider: Color::white(0.07),
                sheen_top: if theme.is_some() { 0.13 } else { 0.05 },
                sheen_bot: 0.0,
                rim: Color::white(0.14),
                accent: ACCENT_BLUE,
                pin_bg: ACCENT_BLUE.with_alpha(0.18),
            }
        }
    }

    fn paint_strip(&self, ui: &mut Ui, area: Rect, top_h: f32, maximized: bool) {
        let strip = Rect::new(area.x, area.y, area.w, top_h);
        let r = if maximized { 0.0 } else { WINDOW_RADIUS };
        let segs = crate::pill::shape::segments(strip, 0.0);
        ui.c.fill_rect(strip, self.bar_tint);
        ui.c.fill_path_fade(&segs, Color::white(1.0), area.y, area.y + top_h, self.sheen_top, self.sheen_bot);
        if r > 0.0 {
            ui.c.stroke_rrect(area.inset(0.5, 0.5), r, self.rim, 1.0);
        }
        ui.c.line(Point::new(area.x, area.y + top_h - 0.5), Point::new(area.right(), area.y + top_h - 0.5), self.divider, 1.0);
    }
}

fn brand_color(seed: &str) -> Color {
    const COLORS: [u32; 8] = [
        0x387BFF, 0x22C55E, 0xEF4444, 0x8B5CF6, 0xF59E0B, 0x06B6D4, 0xEC4899, 0x10B981,
    ];
    let lower = seed.to_ascii_lowercase();
    if lower.contains("whatsapp") {
        return Color::hex(0x25D366);
    }
    if lower.contains("youtube") {
        return Color::hex(0xFF0033);
    }
    if lower.contains("google") {
        return Color::hex(0x4285F4);
    }
    let mut hash: u32 = 2166136261;
    for b in lower.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    Color::hex(COLORS[(hash as usize) % COLORS.len()])
}

fn draw_app_badge(ui: &mut Ui, r: Rect, radius: f32, name: &str, favicon: Option<&Image>, font_size: f32) {
    if let Some(img) = favicon {
        ui.c.image(img, r, radius);
        return;
    }
    let bg = brand_color(name);
    ui.c.fill_rrect(r, radius, bg);
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "A".into());
    ui.c.text(
        &initial,
        r,
        &TextStyle::new(font_size).weight(Weight::Bold).center().color(Color::white(1.0)),
    );
}

#[allow(clippy::too_many_arguments)]
fn chrome_btn(
    ui: &mut Ui,
    id: &str,
    r: Rect,
    icon: Icon,
    fg: Color,
    hover_bg: Color,
    hover_fg: Color,
    active_bg: Option<Color>,
    enabled: bool,
    disabled_fg: Color,
    icon_size: f32,
) -> (bool, bool) {
    if !enabled {
        let ir = Rect::from_center(r.center(), icon_size, icon_size);
        ui.c.icon(icon, ir, disabled_fg);
        return (false, false);
    }
    let resp = ui.button(wid(id), r);
    if resp.hovered || resp.pressed {
        ui.c.fill_rrect(r, 8.0, if resp.pressed { hover_bg.mul_alpha(1.25) } else { hover_bg });
    } else if let Some(bg) = active_bg {
        ui.c.fill_rrect(r, 8.0, bg);
    }
    let col = if resp.hovered { hover_fg } else { fg };
    let ir = Rect::from_center(r.center(), icon_size, icon_size);
    ui.c.icon(icon, ir, col);
    (resp.clicked, resp.hovered)
}

fn draw_loading_bar(ui: &mut Ui, area: Rect, top_h: f32, progress: f32, saver: bool) {
    let frac = progress.clamp(0.08, 0.98);
    let w = area.w * frac;
    let y = area.y + top_h - 2.0;
    ui.c.fill_rect(Rect::new(area.x, y, w, 2.0), ACCENT_BLUE_LIGHT.with_alpha(0.55));
    if !saver {
        let t = 0.5 - 0.5 * (ui.now as f32 * 3.4).cos();
        let sheen_w = (w * 0.36).max(24.0).min(w);
        ui.c.fill_rect(Rect::new(area.x + (w - sheen_w) * t, y, sheen_w, 2.0), ACCENT_BLUE);
        ui.request_anim();
    } else {
        ui.c.fill_rect(Rect::new(area.x, y, w, 2.0), ACCENT_BLUE);
    }
}

fn draw_spinner(ui: &mut Ui, center: Point, saver: bool) {
    let r = 6.5;
    ui.c.stroke_circle(center, r, Color::white(0.14), 1.8);
    let start = if saver {
        -std::f32::consts::FRAC_PI_2
    } else {
        ((ui.now as f32) * std::f32::consts::TAU / 0.8) - std::f32::consts::FRAC_PI_2
    };
    ui.c.arc(center, r, start, std::f32::consts::FRAC_PI_2 * 1.4, ACCENT_BLUE, 1.8);
    if !saver {
        ui.request_anim();
    }
}

fn split_url(url: &str) -> (String, String) {
    let host = display_address(url);
    let rest = url.split_once("://").map_or("", |(_, s)| s);
    let path = rest.find('/').map_or("/", |i| &rest[i..]);
    (host, path.to_string())
}

#[allow(clippy::too_many_arguments)]
fn draw_window_controls(
    ui: &mut Ui,
    right_edge: f32,
    cy: f32,
    pal: &TopBarPalette,
    always_on_top: bool,
    maximized: bool,
    action: &mut ChromeAction,
    tip: &mut Option<(&'static str, Rect, bool)>,
) {
    // Figma layout: sep (1) + gap(2) + pin (28) + gap(2) + min (36) + gap(2) + max (36) + gap(2) + close (40)
    let y = cy - 14.0;
    let close_r = Rect::new(right_edge - 40.0, y, 40.0, 28.0);
    let max_r = Rect::new(close_r.x - 2.0 - 36.0, y, 36.0, 28.0);
    let min_r = Rect::new(max_r.x - 2.0 - 36.0, y, 36.0, 28.0);
    let pin_r = Rect::new(min_r.x - 2.0 - 28.0, y, 28.0, 28.0);
    let sep_x = pin_r.x - 2.5;
    ui.c.line(Point::new(sep_x, cy - 8.0), Point::new(sep_x, cy + 8.0), pal.sep, 1.0);

    let (c_pin, h_pin) = chrome_btn(
        ui,
        "chrome.pin",
        pin_r,
        if always_on_top { Icon::PinFill } else { Icon::Pin },
        if always_on_top { pal.accent } else { pal.fg_dim },
        pal.hover_bg,
        if always_on_top { pal.accent } else { pal.fg },
        always_on_top.then_some(pal.pin_bg),
        true,
        pal.fg_disabled,
        15.0,
    );
    if c_pin { *action = ChromeAction::TogglePin; }
    if h_pin { *tip = Some(("Always on top", pin_r, false)); }

    let (c_min, h_min) = chrome_btn(ui, "chrome.minimize", min_r, Icon::Minus, pal.fg, pal.hover_bg, pal.fg, None, true, pal.fg_disabled, 15.0);
    if c_min { *action = ChromeAction::MinimizeToQuickball; }
    if h_min { *tip = Some(("Minimize to quickball", min_r, false)); }

    let (c_max, h_max) = chrome_btn(
        ui,
        "chrome.restore",
        max_r,
        if maximized { Icon::RestoreSize } else { Icon::Maximize },
        pal.fg,
        pal.hover_bg,
        pal.fg,
        None,
        true,
        pal.fg_disabled,
        14.0,
    );
    if c_max { *action = ChromeAction::RestoreSize; }
    if h_max { *tip = Some((if maximized { "Restore" } else { "Maximize" }, max_r, false)); }

    let (c_cls, h_cls) = chrome_btn(ui, "chrome.close", close_r, Icon::Close, pal.fg, CLOSE_HOVER_RED, Color::white(1.0), None, true, pal.fg_disabled, 15.0);
    if c_cls { *action = ChromeAction::Close; }
    if h_cls { *tip = Some(("Close", close_r, false)); }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalLinkTarget {
    LumoBrowser,
    DefaultBrowser,
    InApp,
    Cancel,
}

pub fn loading(ui:&mut Ui, page:Rect, accent:Color, saver:bool) {
    for i in -2..=2 {
        let t = if saver {0.5} else {0.5+0.5*(ui.now as f32*4.6-i as f32*0.72).cos()};
        let p=Point::new(page.center().x+i as f32*8.0,page.center().y);
        ui.c.fill_rrect(Rect::from_center(p,4.0,5.0+14.0*t),2.0,accent.mul_alpha(0.35+0.65*t));
    }
    if !saver {ui.request_anim();}
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChromeAction {
    Back,
    Forward,
    Reload,
    Stop,
    Home,
    ToggleSidebar,
    TogglePinSite,
    CopyLink,
    Zoom(f64),
    OpenBrowserSettings,
    Navigate(String),
    ToggleDeviceMenu,
    SelectDevice(DeviceConfig),
    SaveCustomDevice(DeviceConfig),
    DeleteCustomDevice(String),
    TogglePin,
    RestoreSize,
    Notifications,
    PromptOpenCurrentExternal,
    ExternalLinkChoice { url: String, target: ExternalLinkTarget },
    MinimizeToQuickball,
    OpenExternal,
    Close,
    InstallWebApp { name: String },
    UninstallWebApp(String),
    FocusAddress,
    BlurAddress,
    None,
}

#[derive(Clone, Debug, Default)]
pub struct ChromeState {
    pub is_web_app: bool,
    pub maximized: bool,
    pub sidebar_open: bool,
    pub more_menu: bool,
    pub external_link: Option<String>,
    pub theme_color: Option<Color>,
    pub tooltip_rect: Option<Rect>,
    pub device_menu: bool,
    pub custom_editor: bool,
    pub custom_name: String,
    pub custom_width: String,
    pub custom_height: String,
    pub custom_mobile: bool,
    pub install_popover: bool,
    pub install_name: String,
    pub address: String,
    pub address_editing: bool,
    pub address_dirty: bool,
    pub last_url: String,
}

impl ChromeState {
    pub fn new(is_web_app: bool) -> Self {
        Self {
            is_web_app,
            sidebar_open: !is_web_app,
            custom_width: "430".into(),
            custom_height: "932".into(),
            custom_mobile: true,
            ..Default::default()
        }
    }

    pub fn bar_h(&self) -> f32 {
        if self.is_web_app {
            WEBAPP_BAR_H
        } else {
            BAR_H
        }
    }

    pub fn sidebar_w(&self, area: Rect) -> f32 {
        if !self.is_web_app && self.sidebar_open && area.w >= 460.0 {
            SIDEBAR_W
        } else {
            0.0
        }
    }

    pub fn close_overlays(&mut self) {
        self.device_menu = false;
        self.more_menu = false;
        self.custom_editor = false;
        self.install_popover = false;
        self.external_link = None;
    }

    pub fn has_overlay(&self) -> bool {
        self.device_menu || self.more_menu || self.install_popover || self.external_link.is_some()
    }

    pub fn web_top(&self, _area: Rect) -> f32 {
        self.bar_h()
    }

    pub fn web_rect(&self, area: Rect) -> Rect {
        let top = self.web_top(area);
        let left = self.sidebar_w(area);
        Rect::new(area.x + left, area.y + top, (area.w - left).max(1.0), (area.h - top).max(1.0))
    }

    pub fn snapped_web_rect(&self, area: Rect, scale: f32) -> Rect {
        let r = self.web_rect(area);
        let x = (r.x * scale).round() / scale;
        let y = (r.y * scale).round() / scale;
        Rect::new(x, y, (r.right() * scale).round() / scale - x, (r.bottom() * scale).round() / scale - y)
    }

    pub fn more_overlay_rect(&self, area: Rect) -> Rect {
        let w = 220.0_f32.min((area.w - 20.0).max(180.0));
        let h = 182.0;
        let x = (area.right() - w - 155.0).clamp(area.x + 10.0, (area.right() - w - 10.0).max(area.x + 10.0));
        Rect::new(x, area.y + self.web_top(area) + 4.0, w, h)
    }

    pub fn device_overlay_rect(&self, area: Rect, custom_count: usize) -> Rect {
        let w = 284.0_f32.min((area.w - 20.0).max(200.0));
        let presets_h = 4.0 * 44.0;
        let customs_h = if custom_count > 0 { 22.0 + custom_count.min(5) as f32 * 40.0 } else { 0.0 };
        let editor_h = if self.custom_editor { 156.0 } else { 38.0 };
        let top = self.web_top(area) + 4.0;
        let h = (42.0 + presets_h + customs_h + editor_h + 10.0).min((area.h - top - 12.0).max(160.0));
        Rect::new((area.right() - w - 10.0).max(area.x + 10.0), area.y + top, w, h)
    }

    pub fn install_overlay_rect(&self, area: Rect) -> Rect {
        let w = 290.0_f32.min((area.w - 20.0).max(200.0));
        let h = 136.0;
        Rect::new((area.right() - w - 10.0).max(area.x + 10.0), area.y + self.web_top(area) + 4.0, w, h)
    }

    pub fn external_link_rect(&self, area: Rect) -> Rect {
        let w = (area.w - 20.0).clamp(240.0, 360.0);
        let h = 152.0;
        Rect::new(area.center().x - w * 0.5, area.y + self.web_top(area) + 6.0, w, h)
    }

    pub fn overlay_rects(&self, area: Rect, custom_count: usize) -> Vec<(Rect, f32)> {
        let mut out = Vec::new();
        if self.external_link.is_some() {
            out.push((self.external_link_rect(area), 14.0));
        }
        if self.more_menu && !self.is_web_app {
            out.push((self.more_overlay_rect(area), 12.0));
        }
        if self.device_menu {
            out.push((self.device_overlay_rect(area, custom_count), 12.0));
        }
        if self.install_popover && !self.is_web_app {
            out.push((self.install_overlay_rect(area), 12.0));
        }
        if !self.has_overlay() {
            if let Some(tr) = self.tooltip_rect {
                out.push((tr, 6.0));
            }
        }
        out
    }

    pub fn cancel_address_edit(&mut self, input: &mut Input, nav_url: &str) {
        input.focused = None;
        input.selection_all = false;
        input.selection_anchor = None;
        self.address_editing = false;
        self.address_dirty = false;
        self.address = if nav_url == lumo_core::search::BROWSER_URL { String::new() } else { nav_url.to_string() };
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui,
    area: Rect,
    state: &mut ChromeState,
    nav: &Navigation,
    favicon: Option<&Image>,
    current_device: &DeviceConfig,
    custom_devices: &[DeviceConfig],
    pinned_sites: &[PinnedSite],
    always_on_top: bool,
    installed_id: Option<&str>,
    app_name: Option<&str>,
    app_home_url: Option<&str>,
    zoom: f64,
    engine: Engine,
    web_visible: bool,
    web_error: &str,
    accent: Color,
    is_home: bool,
    saver: bool,
) -> ChromeAction {
    let mut action = ChromeAction::None;
    let top_h = state.web_top(area);
    let cy = area.y + top_h * 0.5;
    let pal = TopBarPalette::from_theme(if is_home { None } else { state.theme_color }, accent);
    let mut tip: Option<(String, Rect, bool)> = None;
    let mut static_tip: Option<(&'static str, Rect, bool)> = None;

    if state.is_web_app {
        let page = state.snapped_web_rect(area, ui.c.scale());
        let name = app_name.filter(|s| !s.trim().is_empty()).unwrap_or("Web App");
        ui.c.fill_rect(page, Color::hex(0x111B21));
        pal.paint_strip(ui, area, top_h, state.maximized);

        if web_visible {
            ui.c.web_aperture(page, VIEW_RADIUS);
        } else if web_error.is_empty() {
            // Figma 04: Installed App splash screen
            let cx = page.center().x;
            let cy_p = page.center().y;
            let badge = Rect::from_center(Point::new(cx, cy_p - 36.0), 72.0, 72.0);
            draw_app_badge(ui, badge, 22.5, name, favicon, 32.0);
            ui.c.text(name, Rect::new(page.x + 20.0, cy_p + 14.0, page.w - 40.0, 28.0), &TextStyle::new(20.0).weight(Weight::Medium).center().color(Color::hex(0xE9EDEF)));
            let bar_w = 260.0_f32.min((page.w - 64.0).max(80.0));
            let track = Rect::new(cx - bar_w * 0.5, cy_p + 54.0, bar_w, 4.0);
            ui.c.fill_rrect(track, 2.0, Color::hex(0x2A3942));
            let fill_w = (bar_w * nav.progress.clamp(0.18, 0.92)).max(16.0);
            ui.c.fill_rrect(Rect::new(track.x, track.y, fill_w, 4.0), 2.0, brand_color(name));
            let host = if nav.url.is_empty() { "Secure connection".to_string() } else { display_address(&nav.url) };
            let cap_st = TextStyle::caption().color(Color::hex(0x8696A0));
            let cw = ui.c.measure(&host, &cap_st, page.w - 80.0).0;
            let cap_x = cx - (cw + 18.0) * 0.5;
            ui.c.icon(Icon::Lock, Rect::new(cap_x, cy_p + 70.0, 12.0, 12.0), Color::hex(0x8696A0));
            ui.c.text(&host, Rect::new(cap_x + 17.0, cy_p + 68.0, cw + 4.0, 16.0), &cap_st);
            if !saver {
                ui.request_anim();
            }
        } else {
            ui.c.text(web_error, page.inset(20., 40.), &TextStyle::body().center().wrap().color(palette::TEXT_DIM));
        }

        // Left: App identity (icon + name)
        let mut lx = area.x + 12.0;
        let id_icon = Rect::new(lx, cy - 9.0, 18.0, 18.0);
        draw_app_badge(ui, id_icon, 5.6, name, favicon, 10.0);
        lx += 26.0;
        let name_st = TextStyle::new(13.0).weight(Weight::Semibold).color(pal.fg);
        let max_name_w = (area.w - 380.0).clamp(42.0, 168.0);
        let nw = ui.c.measure(name, &name_st, max_name_w).0.min(max_name_w);
        if area.w >= 340.0 {
            ui.c.text(name, Rect::new(lx, cy - 10.0, nw + 2.0, 20.0), &name_st);
            lx += nw + 10.0;
        } else {
            lx += 4.0;
        }
        ui.c.line(Point::new(lx, cy - 8.0), Point::new(lx, cy + 8.0), pal.sep, 1.0);
        lx += 5.0;

        // Nav group: Back, Forward, Reload/Stop
        for (id, icon, label, enabled, cmd) in [
            ("chrome.back", Icon::ChevronLeft, "Back", nav.back, ChromeAction::Back),
            ("chrome.forward", Icon::ChevronRight, "Forward", nav.forward, ChromeAction::Forward),
            (
                "chrome.reload",
                if nav.loading { Icon::Close } else { Icon::Refresh },
                if nav.loading { "Stop" } else { "Reload" },
                true,
                if nav.loading { ChromeAction::Stop } else { ChromeAction::Reload },
            ),
        ] {
            let r = Rect::new(lx, cy - 14.0, 28.0, 28.0);
            let (clicked, hovered) = chrome_btn(ui, id, r, icon, pal.fg, pal.hover_bg, pal.fg, None, enabled, pal.fg_disabled, 15.0);
            if clicked { action = cmd; }
            if hovered { static_tip = Some((label, r, false)); }
            lx += 30.0;
        }

        // Right controls: Open in browser, Bell | Pin, Min, Max, Close
        let win_ctrl_left = area.right() - 6.0 - 149.0;
        draw_window_controls(ui, area.right() - 6.0, cy, &pal, always_on_top, state.maximized, &mut action, &mut static_tip);

        let bell_r = Rect::new(win_ctrl_left - 6.0 - 28.0, cy - 14.0, 28.0, 28.0);
        let ext_r = Rect::new(bell_r.x - 2.0 - 28.0, cy - 14.0, 28.0, 28.0);
        let (c_ext, h_ext) = chrome_btn(ui, "chrome.external", ext_r, Icon::ExternalLink, pal.fg_dim, pal.hover_bg, pal.fg, None, true, pal.fg_disabled, 15.0);
        if c_ext { action = ChromeAction::PromptOpenCurrentExternal; }
        if h_ext { static_tip = Some(("Open in browser", ext_r, false)); }

        let (c_bell, h_bell) = chrome_btn(ui, "chrome.notifications", bell_r, Icon::Bell, pal.fg_dim, pal.hover_bg, pal.fg, None, true, pal.fg_disabled, 15.0);
        if c_bell { state.close_overlays(); action = ChromeAction::Notifications; }
        if h_bell { static_tip = Some(("Site notifications", bell_r, false)); }

        // Optional off-site pill inside drag area when navigating to another domain
        if let Some(home) = app_home_url {
            let drag_w = ext_r.x - lx - 16.0;
            if !nav.url.is_empty() && !same_site(&nav.url, home) && drag_w >= 110.0 {
                let host = display_address(&nav.url);
                let st = TextStyle::caption().color(pal.fg);
                let tw = (ui.c.measure(&host, &st, drag_w - 30.0).0 + 34.0).clamp(72.0, drag_w.min(220.0));
                let pill = Rect::new(lx + 8.0 + (drag_w - tw) * 0.5, cy - 12.0, tw, 24.0);
                let resp = ui.button(wid("chrome.app_external"), pill);
                ui.c.fill_rrect(pill, 12.0, if resp.hovered { pal.active_bg } else { pal.pill_bg });
                ui.c.stroke_rrect(pill.inset(0.5, 0.5), 12.0, pal.pill_border, 1.0);
                ui.c.text(&host, Rect::new(pill.x + 10.0, pill.y, pill.w - 30.0, pill.h), &st);
                ui.c.icon(Icon::ExternalLink, Rect::new(pill.right() - 18.0, pill.center().y - 5.5, 11.0, 11.0), pal.fg_dim);
                if resp.clicked { action = ChromeAction::PromptOpenCurrentExternal; }
                if resp.hovered { static_tip = Some(("Open in browser", pill, false)); }
            }
        }

        if nav.loading {
            draw_loading_bar(ui, area, top_h, nav.progress, saver);
        }
        if let Some(a) = draw_external_link_overlay(ui, area, state, accent) {
            action = a;
        }
        if state.has_overlay() && ui.input.just_pressed {
            let rects = state.overlay_rects(area, custom_devices.len());
            if let Some(p) = ui.input.press_pos.or(ui.input.mouse) {
                if !rects.iter().any(|(r, _)| r.contains(p)) {
                    state.close_overlays();
                }
            }
        }
        let chosen_tip = static_tip.map(|(l, r, s)| (l.to_string(), r, s)).or(tip);
        draw_tooltip(ui, area, state, chosen_tip.as_ref().map(|(l, r, s)| (l.as_str(), *r, *s)));
        return action;
    }

    // ---- Mini Browser Window (Figma 03 · 40px Bar + 48px Sidebar) ----
    pal.paint_strip(ui, area, top_h, state.maximized);

    if !state.address_editing && state.last_url != nav.url {
        state.last_url = nav.url.clone();
        state.address = if is_home { String::new() } else { nav.url.clone() };
    }

    // Left toolbar cluster
    let mut lx = area.x + 6.0;
    if area.w >= 460.0 {
        let sb_r = Rect::new(lx, cy - 14.0, 28.0, 28.0);
        let (c_sb, h_sb) = chrome_btn(
            ui,
            "chrome.sidebar",
            sb_r,
            Icon::Sidebar,
            if state.sidebar_open { pal.fg } else { pal.fg_dim },
            pal.hover_bg,
            pal.fg,
            state.sidebar_open.then_some(pal.active_bg),
            true,
            pal.fg_disabled,
            15.0,
        );
        if c_sb {
            state.sidebar_open = !state.sidebar_open;
            action = ChromeAction::ToggleSidebar;
        }
        if h_sb { static_tip = Some(("Toggle sidebar", sb_r, false)); }
        lx += 30.0;
        ui.c.line(Point::new(lx + 0.5, cy - 8.0), Point::new(lx + 0.5, cy + 8.0), pal.sep, 1.0);
        lx += 4.0;
    }

    let (c_back, h_back) = chrome_btn(ui, "chrome.back", Rect::new(lx, cy - 14.0, 28.0, 28.0), Icon::ChevronLeft, pal.fg, pal.hover_bg, pal.fg, None, nav.back, pal.fg_disabled, 15.0);
    if c_back { action = ChromeAction::Back; }
    if h_back { static_tip = Some(("Back", Rect::new(lx, cy - 14.0, 28.0, 28.0), false)); }
    lx += 30.0;

    let (c_fwd, h_fwd) = chrome_btn(ui, "chrome.forward", Rect::new(lx, cy - 14.0, 28.0, 28.0), Icon::ChevronRight, pal.fg, pal.hover_bg, pal.fg, None, nav.forward, pal.fg_disabled, 15.0);
    if c_fwd { action = ChromeAction::Forward; }
    if h_fwd { static_tip = Some(("Forward", Rect::new(lx, cy - 14.0, 28.0, 28.0), false)); }
    lx += 30.0;

    let rel_loading = nav.loading && !is_home;
    let rel_r = Rect::new(lx, cy - 14.0, 28.0, 28.0);
    let (c_rel, h_rel) = chrome_btn(
        ui,
        "chrome.reload",
        rel_r,
        if rel_loading { Icon::Close } else { Icon::Refresh },
        pal.fg,
        pal.hover_bg,
        pal.fg,
        None,
        !is_home || nav.loading,
        pal.fg_disabled,
        15.0,
    );
    if c_rel { action = if rel_loading { ChromeAction::Stop } else { ChromeAction::Reload }; }
    if h_rel { static_tip = Some((if rel_loading { "Stop" } else { "Reload" }, rel_r, false)); }
    lx += 30.0;

    if area.w >= 540.0 {
        let home_r = Rect::new(lx, cy - 14.0, 28.0, 28.0);
        let (c_home, h_home) = chrome_btn(ui, "chrome.home", home_r, Icon::Home, if is_home { pal.accent } else { pal.fg_dim }, pal.hover_bg, pal.fg, None, true, pal.fg_disabled, 15.0);
        if c_home { action = ChromeAction::Home; }
        if h_home { static_tip = Some(("Home", home_r, false)); }
        lx += 30.0;
    }

    // Right window controls
    let win_ctrl_left = area.right() - 6.0 - 149.0;
    draw_window_controls(ui, area.right() - 6.0, cy, &pal, always_on_top, state.maximized, &mut action, &mut static_tip);

    // Right-middle cluster: Install, Bell, More
    let more_r = Rect::new(win_ctrl_left - 6.0 - 28.0, cy - 14.0, 28.0, 28.0);
    let bell_r = Rect::new(more_r.x - 2.0 - 28.0, cy - 14.0, 28.0, 28.0);
    let inst_r = Rect::new(bell_r.x - 2.0 - 28.0, cy - 14.0, 28.0, 28.0);

    let is_installed = installed_id.is_some();
    let (c_inst, h_inst) = chrome_btn(
        ui,
        "chrome.install",
        inst_r,
        if is_installed { Icon::CheckCircle } else { Icon::Download },
        if is_installed { pal.accent } else { pal.fg_dim },
        pal.hover_bg,
        if is_installed { pal.accent } else { pal.fg },
        None,
        !is_home,
        pal.fg_disabled,
        15.0,
    );
    if c_inst {
        let open = !state.install_popover;
        state.close_overlays();
        state.install_popover = open;
        if open {
            state.install_name = if !nav.title.trim().is_empty() {
                nav.title.trim().chars().take(40).collect()
            } else {
                host_of(&nav.url)
            };
        }
    }
    if h_inst { static_tip = Some((if is_installed { "Installed web app" } else { "Install web app" }, inst_r, false)); }

    let (c_bell, h_bell) = chrome_btn(ui, "chrome.notifications", bell_r, Icon::Bell, pal.fg_dim, pal.hover_bg, pal.fg, None, !is_home, pal.fg_disabled, 15.0);
    if c_bell { state.close_overlays(); action = ChromeAction::Notifications; }
    if h_bell { static_tip = Some(("Site notifications", bell_r, false)); }

    let (c_more, h_more) = chrome_btn(
        ui,
        "chrome.more",
        more_r,
        Icon::More,
        if state.more_menu { pal.fg } else { pal.fg_dim },
        pal.hover_bg,
        pal.fg,
        state.more_menu.then_some(pal.active_bg),
        true,
        pal.fg_disabled,
        15.0,
    );
    if c_more {
        let next = !state.more_menu;
        state.close_overlays();
        state.more_menu = next;
    }
    if h_more { static_tip = Some(("More", more_r, false)); }

    // Center Address Bar (h: 28, radius: 14)
    let pill_left = lx + 6.0;
    let pill_right = inst_r.x - 8.0;
    let pill_w = (pill_right - pill_left).max(60.0).min(760.0);
    let pill_x = pill_left + ((pill_right - pill_left - pill_w).max(0.0) * 0.5);
    let pill = Rect::new(pill_x, cy - 14.0, pill_w, 28.0);
    let editing = ui.input.focused == Some(wid("chrome.address"));
    state.address_editing = editing;

    if editing {
        let input_res = ui.address_input(wid("chrome.address"), pill, &mut state.address, accent, None);
        if input_res.changed { state.address_dirty = true; }
        if input_res.submitted {
            if let Some(url) = crate::search::address_target(&state.address, engine) {
                state.address_dirty = false;
                state.address_editing = false;
                ui.input.focused = None;
                action = ChromeAction::Navigate(url);
            }
        }
        if input_res.cancelled {
            state.cancel_address_edit(ui.input, &nav.url);
            action = ChromeAction::BlurAddress;
        }
    } else {
        ui.c.fill_rrect(pill, 14.0, pal.addr_bg);
        ui.c.stroke_rrect(pill.inset(0.5, 0.5), 14.0, pal.pill_border, 1.0);

        let mut tx = pill.x + 11.0;
        let is_https = !is_home && nav.url.starts_with("https://");
        ui.c.icon(
            if is_https { Icon::Lock } else { Icon::Globe },
            Rect::from_center(Point::new(tx + 6.0, cy), 12.5, 12.5),
            pal.fg_dim,
        );
        tx += 20.0;

        if !is_home {
            if nav.loading {
                draw_spinner(ui, Point::new(tx + 8.0, cy), saver);
                tx += 23.0;
            } else {
                let fav_r = Rect::from_center(Point::new(tx + 8.0, cy), 16.0, 16.0);
                draw_app_badge(ui, fav_r, 8.0, &host_of(&nav.url), favicon, 10.0);
                tx += 23.0;
            }
        }

        let is_pinned = !is_home && pinned_sites.iter().any(|s| same_site(&s.url, &nav.url));
        let mut text_right = pill.right() - 8.0;
        if !is_home && pill.w > 130.0 {
            let star_r = Rect::new(pill.right() - 26.0, cy - 12.0, 24.0, 24.0);
            let (c_star, h_star) = chrome_btn(
                ui,
                "chrome.star",
                star_r,
                if is_pinned { Icon::Star } else { Icon::StarOutline },
                if is_pinned { pal.accent } else { pal.fg_dim },
                pal.hover_bg,
                if is_pinned { pal.accent } else { pal.fg },
                None,
                true,
                pal.fg_disabled,
                14.5,
            );
            if c_star { action = ChromeAction::TogglePinSite; }
            if h_star { static_tip = Some((if is_pinned { "Unpin site" } else { "Pin site" }, star_r, false)); }
            text_right = star_r.x - 4.0;
        }

        let addr_hit = Rect::new(tx, pill.y, (text_right - tx).max(16.0), pill.h);
        if is_home {
            ui.c.text("Search or enter website", addr_hit, &TextStyle::new(13.0).color(pal.fg_dim));
        } else {
            let (host, path) = split_url(&nav.url);
            let host_st = TextStyle::new(13.0).weight(Weight::Medium).color(pal.fg);
            let hw = ui.c.measure(&host, &host_st, addr_hit.w).0;
            ui.c.text(&host, Rect::new(addr_hit.x, addr_hit.y, addr_hit.w, addr_hit.h), &host_st);
            let path_x = addr_hit.x + hw + 6.0;
            if path_x + 12.0 < addr_hit.right() {
                ui.c.text(&path, Rect::new(path_x, addr_hit.y, addr_hit.right() - path_x, addr_hit.h), &TextStyle::new(13.0).color(pal.fg_dim));
            }
        }
        if ui.button(wid("chrome.address"), addr_hit).clicked {
            state.close_overlays();
            state.address_editing = true;
            state.address = if is_home { String::new() } else { nav.url.clone() };
            action = ChromeAction::FocusAddress;
        }
    }

    // ---- 48px Left Sidebar (Figma 8:205) ----
    let sidebar_w = state.sidebar_w(area);
    if sidebar_w > 0.0 {
        let sb = Rect::new(area.x, area.y + top_h, sidebar_w, (area.h - top_h).max(1.0));
        ui.c.fill_rect(sb, pal.bar_tint);
        ui.c.line(Point::new(sb.right() - 0.5, sb.y), Point::new(sb.right() - 0.5, sb.bottom()), pal.divider, 1.0);

        let mut sy = sb.y + 10.0;
        let max_sites_y = sb.bottom() - 88.0;
        for (i, site) in pinned_sites.iter().enumerate() {
            if sy + 32.0 > max_sites_y {
                break;
            }
            let tile = Rect::new(sb.x + 8.0, sy, 32.0, 32.0);
            let resp = ui.button(wid_n("sidebar.site", i as u64), tile);
            let active = !is_home && same_site(&nav.url, &site.url);
            if active {
                ui.c.fill_rrect(tile, 9.0, pal.active_bg);
            } else if resp.hovered {
                ui.c.fill_rrect(tile, 9.0, pal.hover_bg);
            }
            let icon_r = Rect::from_center(tile.center(), 20.0, 20.0);
            draw_app_badge(ui, icon_r, 10.0, &site.title, None, 11.0);
            if resp.clicked {
                action = ChromeAction::Navigate(site.url.clone());
            }
            if resp.hovered {
                tip = Some((site.title.clone(), tile, true));
            }
            sy += 40.0;
        }

        if !pinned_sites.is_empty() && sy < max_sites_y {
            ui.c.line(Point::new(sb.center().x - 10.0, sy + 2.0), Point::new(sb.center().x + 10.0, sy + 2.0), pal.sep, 1.0);
            sy += 10.0;
        }
        let plus_r = Rect::new(sb.x + 10.0, sy, 28.0, 28.0);
        let (c_plus, h_plus) = chrome_btn(ui, "sidebar.add", plus_r, Icon::Plus, pal.fg_dim, pal.hover_bg, pal.fg, None, true, pal.fg_disabled, 15.0);
        if c_plus {
            if is_home {
                state.address_editing = true;
                action = ChromeAction::FocusAddress;
            } else {
                action = ChromeAction::TogglePinSite;
            }
        }
        if h_plus { static_tip = Some((if is_home { "Open website" } else { "Pin current site" }, plus_r, true)); }

        let set_r = Rect::new(sb.x + 10.0, sb.bottom() - 38.0, 28.0, 28.0);
        let (c_set, h_set) = chrome_btn(ui, "sidebar.settings", set_r, Icon::Sliders, pal.fg_dim, pal.hover_bg, pal.fg, None, true, pal.fg_disabled, 15.0);
        if c_set { action = ChromeAction::OpenBrowserSettings; }
        if h_set { static_tip = Some(("Browser settings", set_r, true)); }
    }

    // ---- Web Content Viewport ----
    let scale = ui.c.scale();
    let page = state.snapped_web_rect(area, scale);
    ui.c.fill_rect(page, if is_home || !web_visible { Color::hex(0x1F1F1F) } else { pal.base });
    if web_visible && !is_home {
        ui.c.web_aperture(page, VIEW_RADIUS);
    }
    if nav.loading && !is_home {
        draw_loading_bar(ui, area, top_h, nav.progress, saver);
    }

    if is_home {
        // Figma 03: centered brand + search box
        let cx = page.center().x;
        let cy_p = page.center().y;
        ui.c.text("Lumo", Rect::new(page.x + 20.0, cy_p - 76.0, page.w - 40.0, 56.0), &TextStyle::new(46.0).weight(Weight::Medium).center().color(Color::white(0.95)));
        let sb_w = (page.w - 64.0).clamp(180.0, 520.0);
        let search_r = Rect::new(cx - sb_w * 0.5, cy_p - 2.0, sb_w, 46.0);
        let resp = ui.button(wid("home.search"), search_r);
        ui.c.fill_rrect(search_r, 23.0, Color::hex(if resp.hovered { 0x383A3E } else { 0x303134 }));
        ui.c.icon(Icon::Search, Rect::new(search_r.x + 18.0, search_r.center().y - 8.0, 16.0, 16.0), Color::hex(0x9AA0A6));
        ui.c.text("Search or type a URL", Rect::new(search_r.x + 44.0, search_r.y, search_r.w - 60.0, search_r.h), &TextStyle::new(15.0).color(Color::hex(0x9AA0A6)));
        if resp.clicked {
            state.close_overlays();
            state.address_editing = true;
            state.address.clear();
            action = ChromeAction::FocusAddress;
        }
    } else if !web_error.is_empty() {
        let cx = page.center().x;
        let cy_p = page.center().y;
        ui.c.icon(Icon::Globe, Rect::from_center(Point::new(cx, cy_p - 50.0), 28.0, 28.0), palette::TEXT_DIM);
        ui.c.text("Unable to load page", Rect::new(page.x + 20.0, cy_p - 20.0, page.w - 40.0, 22.0), &TextStyle::body().weight(Weight::Semibold).center());
        ui.c.text(web_error, Rect::new(page.x + 28.0, cy_p + 8.0, page.w - 56.0, 46.0), &TextStyle::footnote().color(palette::TEXT_DIM).center().wrap());
        if ui.pill(wid("chrome.retry"), Rect::new(cx - 52.0, cy_p + 62.0, 104.0, 32.0), "Try again", Some(Icon::Refresh), PillStyle::Primary(accent)).clicked {
            action = ChromeAction::Reload;
        }
    } else if !web_visible {
        // Figma 05: Loading skeleton
        let alpha = if saver { 0.06 } else { 0.045 + 0.035 * (ui.now as f32 * 3.0).cos() };
        let skel = Color::white(alpha);
        let cx = page.center().x;
        let cy_p = page.center().y;
        let w1 = 220.0_f32.min((page.w - 60.0).max(80.0));
        let w2 = 520.0_f32.min((page.w - 60.0).max(120.0));
        ui.c.fill_rrect(Rect::new(cx - w1 * 0.5, cy_p - 80.0, w1, 52.0), 14.0, skel);
        ui.c.fill_rrect(Rect::new(cx - w2 * 0.5, cy_p - 4.0, w2, 46.0), 23.0, skel);
        let pw = 92.0_f32.min(((page.w - 80.0) / 3.0).max(40.0));
        let row_w = pw * 3.0 + 20.0;
        let rx0 = cx - row_w * 0.5;
        for i in 0..3 {
            ui.c.fill_rrect(Rect::new(rx0 + i as f32 * (pw + 10.0), cy_p + 64.0, pw, 26.0), 13.0, skel);
        }
        if !saver {
            ui.request_anim();
        }
    }

    if let Some(a) = draw_external_link_overlay(ui, area, state, accent) {
        action = a;
    }
    if state.more_menu {
        if let Some(a) = draw_more_menu(ui, area, state, current_device, zoom, is_home) {
            action = a;
        }
    }
    if state.device_menu {
        if let Some(a) = draw_device_overlay(ui, area, state, current_device, custom_devices, accent) {
            action = a;
        }
    }
    if state.install_popover && !state.is_web_app {
        if let Some(a) = draw_install_popover(ui, area, state, nav, installed_id, accent) {
            action = a;
        }
    }

    if state.has_overlay() && ui.input.just_pressed {
        let rects = state.overlay_rects(area, custom_devices.len());
        if let Some(p) = ui.input.press_pos.or(ui.input.mouse) {
            if !rects.iter().any(|(r, _)| r.contains(p)) && !more_r.contains(p) && !inst_r.contains(p) {
                state.close_overlays();
            }
        }
    }

    let chosen_tip = static_tip.map(|(l, r, s)| (l.to_string(), r, s)).or(tip);
    draw_tooltip(ui, area, state, chosen_tip.as_ref().map(|(l, r, s)| (l.as_str(), *r, *s)));

    let _ = Action::Address;
    action
}

fn draw_tooltip(ui: &mut Ui, area: Rect, state: &mut ChromeState, tip: Option<(&str, Rect, bool)>) {
    if let Some((label, anchor, from_sidebar)) = tip {
        if !state.has_overlay() {
            let st = TextStyle::caption().center();
            let tw = ui.c.measure(label, &st, 220.0).0 + 14.0;
            let tr = if from_sidebar {
                let tx = area.x + SIDEBAR_W + 4.0;
                let ty = (anchor.center().y - 11.0).clamp(area.y + state.web_top(area) + 4.0, (area.bottom() - 28.0).max(area.y + 4.0));
                Rect::new(tx, ty, tw, 22.0)
            } else {
                let tx = (anchor.center().x - tw * 0.5).clamp(area.x + 8.0, (area.right() - tw - 8.0).max(area.x + 8.0));
                Rect::new(tx, area.y + state.web_top(area) + 4.0, tw, 22.0)
            };
            state.tooltip_rect = Some(tr);
            ui.c.fill_rrect(tr, 6.0, Color::rgba(0.08, 0.085, 0.10, 0.96));
            ui.c.stroke_rrect(tr.inset(0.5, 0.5), 6.0, Color::white(0.16), 1.0);
            ui.c.text(label, tr, &st.color(palette::TEXT));
            return;
        }
    }
    state.tooltip_rect = None;
}

fn draw_more_menu(
    ui: &mut Ui,
    area: Rect,
    state: &mut ChromeState,
    current_device: &DeviceConfig,
    zoom: f64,
    is_home: bool,
) -> Option<ChromeAction> {
    let r = state.more_overlay_rect(area);
    ui.c.fill_rrect(r, 12.0, Color::hex(0x1E2128));
    ui.c.stroke_rrect(r.inset(0.5, 0.5), 12.0, Color::white(0.08), 1.0);

    let mut y = r.y + 6.0;
    let rw = r.w - 12.0;

    // 1. Device selector
    let dev_row = Rect::new(r.x + 6.0, y, rw, 32.0);
    let d_resp = ui.button(wid("more.device"), dev_row);
    if d_resp.hovered { ui.c.fill_rrect(dev_row, 8.0, Color::white(0.06)); }
    ui.c.icon(Icon::Devices, Rect::new(dev_row.x + 10.0, dev_row.center().y - 8.0, 16.0, 16.0), Color::hex(0xE6E8EE));
    ui.c.text("Device", Rect::new(dev_row.x + 36.0, dev_row.y, rw - 110.0, 32.0), &TextStyle::new(13.0).color(Color::hex(0xE6E8EE)));
    ui.c.text(&current_device.name, Rect::new(dev_row.right() - 74.0, dev_row.y, 64.0, 32.0), &TextStyle::new(12.0).color(Color::hex(0x6B7180)));
    if d_resp.clicked {
        state.more_menu = false;
        state.device_menu = true;
        return Some(ChromeAction::ToggleDeviceMenu);
    }
    y += 34.0;

    // 2. Copy link
    let copy_row = Rect::new(r.x + 6.0, y, rw, 32.0);
    let c_resp = ui.button(wid("more.copy"), copy_row);
    if !is_home && c_resp.hovered { ui.c.fill_rrect(copy_row, 8.0, Color::white(0.06)); }
    let fg = if is_home { Color::white(0.35) } else { Color::hex(0xE6E8EE) };
    ui.c.icon(Icon::Upload, Rect::new(copy_row.x + 10.0, copy_row.center().y - 8.0, 16.0, 16.0), fg);
    ui.c.text("Copy link", Rect::new(copy_row.x + 36.0, copy_row.y, rw - 46.0, 32.0), &TextStyle::new(13.0).color(fg));
    if !is_home && c_resp.clicked {
        state.more_menu = false;
        return Some(ChromeAction::CopyLink);
    }
    y += 34.0;

    // 3. Zoom row with inline - / 100% / +
    let zoom_row = Rect::new(r.x + 6.0, y, rw, 32.0);
    ui.c.icon(Icon::ZoomIn, Rect::new(zoom_row.x + 10.0, zoom_row.center().y - 8.0, 16.0, 16.0), Color::hex(0xE6E8EE));
    ui.c.text("Zoom", Rect::new(zoom_row.x + 36.0, zoom_row.y, rw - 130.0, 32.0), &TextStyle::new(13.0).color(Color::hex(0xE6E8EE)));
    let plus_r = Rect::new(zoom_row.right() - 28.0, zoom_row.center().y - 11.0, 22.0, 22.0);
    let pct_r = Rect::new(plus_r.x - 42.0, zoom_row.y, 40.0, 32.0);
    let minus_r = Rect::new(pct_r.x - 24.0, zoom_row.center().y - 11.0, 22.0, 22.0);
    let (cm, _) = chrome_btn(ui, "more.zoom_out", minus_r, Icon::Minus, Color::hex(0xE6E8EE), Color::white(0.08), Color::white(1.0), None, zoom > 0.51, Color::white(0.28), 12.0);
    let pct_text = format!("{}%", (zoom * 100.0).round() as i32);
    let pct_resp = ui.button(wid("more.zoom_reset"), pct_r);
    ui.c.text(&pct_text, pct_r, &TextStyle::new(12.0).color(if pct_resp.hovered { Color::white(1.0) } else { Color::hex(0x6B7180) }).center());
    let (cp, _) = chrome_btn(ui, "more.zoom_in", plus_r, Icon::Plus, Color::hex(0xE6E8EE), Color::white(0.08), Color::white(1.0), None, zoom < 1.99, Color::white(0.28), 12.0);
    if cm { return Some(ChromeAction::Zoom(zoom - 0.1)); }
    if cp { return Some(ChromeAction::Zoom(zoom + 0.1)); }
    if pct_resp.clicked { return Some(ChromeAction::Zoom(1.0)); }
    y += 34.0;

    // 4. Open in default browser
    let ext_row = Rect::new(r.x + 6.0, y, rw, 32.0);
    let e_resp = ui.button(wid("more.external"), ext_row);
    if !is_home && e_resp.hovered { ui.c.fill_rrect(ext_row, 8.0, Color::white(0.06)); }
    ui.c.icon(Icon::ExternalLink, Rect::new(ext_row.x + 10.0, ext_row.center().y - 8.0, 16.0, 16.0), fg);
    ui.c.text("Open in default browser", Rect::new(ext_row.x + 36.0, ext_row.y, rw - 46.0, 32.0), &TextStyle::new(13.0).color(fg));
    if !is_home && e_resp.clicked {
        state.more_menu = false;
        return Some(ChromeAction::OpenExternal);
    }
    y += 34.0;

    // 5. Settings
    let set_row = Rect::new(r.x + 6.0, y, rw, 32.0);
    let s_resp = ui.button(wid("more.settings"), set_row);
    if s_resp.hovered { ui.c.fill_rrect(set_row, 8.0, Color::white(0.06)); }
    ui.c.icon(Icon::Sliders, Rect::new(set_row.x + 10.0, set_row.center().y - 8.0, 16.0, 16.0), Color::hex(0xE6E8EE));
    ui.c.text("Settings", Rect::new(set_row.x + 36.0, set_row.y, rw - 46.0, 32.0), &TextStyle::new(13.0).color(Color::hex(0xE6E8EE)));
    if s_resp.clicked {
        state.more_menu = false;
        return Some(ChromeAction::OpenBrowserSettings);
    }
    None
}

fn draw_external_link_overlay(
    ui: &mut Ui,
    area: Rect,
    state: &mut ChromeState,
    accent: Color,
) -> Option<ChromeAction> {
    let url = state.external_link.clone()?;
    let r = state.external_link_rect(area);
    ui.c.fill_rrect(r, 14.0, Color::rgba(0.11, 0.12, 0.14, 0.97));
    ui.c.stroke_rrect(r.inset(0.5, 0.5), 14.0, Color::white(0.16), 1.0);

    ui.c.icon(Icon::ExternalLink, Rect::new(r.x + 14.0, r.y + 14.0, 16.0, 16.0), accent);
    ui.c.text("Open link in", Rect::new(r.x + 36.0, r.y + 10.0, r.w - 72.0, 24.0), &TextStyle::body().weight(Weight::Semibold));
    let close_r = Rect::new(r.right() - 34.0, r.y + 10.0, 24.0, 24.0);
    if ui.icon_button(wid("extlink.close"), close_r, Icon::Close, palette::TEXT_DIM, 14.0).clicked {
        state.external_link = None;
        return Some(ChromeAction::ExternalLinkChoice { url, target: ExternalLinkTarget::Cancel });
    }

    let summary = {
        let host = display_address(&url);
        let rest = url.split_once("://").map_or("", |(_, s)| s);
        let path = rest.find('/').map_or("", |i| &rest[i..]);
        if path.len() > 1 && path.len() <= 40 {
            format!("{host}{path}")
        } else {
            host
        }
    };
    ui.c.text(
        &summary,
        Rect::new(r.x + 14.0, r.y + 38.0, r.w - 28.0, 32.0),
        &TextStyle::footnote().color(palette::TEXT_DIM).wrap().top(),
    );

    let btn_w = (r.w - 36.0) * 0.5;
    let btn_y = r.y + 78.0;
    if ui.pill(wid("extlink.lumo"), Rect::new(r.x + 14.0, btn_y, btn_w, 32.0), "Lumo Browser", Some(Icon::Globe), PillStyle::Primary(accent)).clicked {
        state.external_link = None;
        return Some(ChromeAction::ExternalLinkChoice { url, target: ExternalLinkTarget::LumoBrowser });
    }
    if ui.pill(wid("extlink.default"), Rect::new(r.x + 22.0 + btn_w, btn_y, btn_w, 32.0), "Default browser", Some(Icon::ExternalLink), PillStyle::Neutral).clicked {
        state.external_link = None;
        return Some(ChromeAction::ExternalLinkChoice { url, target: ExternalLinkTarget::DefaultBrowser });
    }

    let stay_r = Rect::new(r.x + 14.0, r.y + 116.0, r.w - 28.0, 24.0);
    let stay = ui.button(wid("extlink.inapp"), stay_r);
    if stay.hovered {
        ui.c.fill_rrect(stay_r, 6.0, Color::white(0.06));
    }
    ui.c.text("Open in this app", stay_r, &TextStyle::caption().color(if stay.hovered { palette::TEXT } else { palette::TEXT_DIM }).center());
    if stay.clicked {
        state.external_link = None;
        return Some(ChromeAction::ExternalLinkChoice { url, target: ExternalLinkTarget::InApp });
    }
    None
}

fn draw_device_overlay(
    ui: &mut Ui,
    area: Rect,
    state: &mut ChromeState,
    current: &DeviceConfig,
    customs: &[DeviceConfig],
    accent: Color,
) -> Option<ChromeAction> {
    let r = state.device_overlay_rect(area, customs.len());
    ui.c.fill_rrect(r, 12.0, Color::rgba(0.125, 0.130, 0.145, 0.98));
    ui.c.stroke_rrect(r.inset(0.5, 0.5), 12.0, Color::white(0.14), 1.0);

    let mut y = r.y + 10.0;
    ui.c.text("Device", Rect::new(r.x + 14.0, y, r.w - 28.0, 22.0), &TextStyle::body().weight(Weight::Semibold));
    y += 28.0;

    let mut chosen = None;
    for (i, preset) in DeviceConfig::presets().iter().enumerate() {
        let row = Rect::new(r.x + 8.0, y, r.w - 16.0, 42.0);
        let resp = ui.button(wid_n("dev.preset", i as u64), row);
        let active = current.kind == preset.kind && current.name == preset.name;
        if active || resp.hovered {
            ui.c.fill_rrect(row, 8.0, if active { accent.mul_alpha(0.16) } else { Color::white(0.07) });
        }
        let icon = match preset.kind {
            DeviceKind::Desktop => Icon::Desktop,
            DeviceKind::Tablet => Icon::Tablet,
            _ => Icon::Phone,
        };
        ui.c.icon(icon, Rect::new(row.x + 10.0, row.center().y - 8.5, 17.0, 17.0), if active { accent } else { palette::TEXT_DIM });
        ui.c.text(&preset.name, Rect::new(row.x + 36.0, row.y + 4.0, row.w - 66.0, 18.0), &TextStyle::body().weight(Weight::Medium));
        ui.c.text(&preset.subtitle(), Rect::new(row.x + 36.0, row.y + 22.0, row.w - 66.0, 16.0), &TextStyle::caption().color(palette::TEXT_FAINT));
        if active {
            ui.c.icon(Icon::Check, Rect::new(row.right() - 24.0, row.center().y - 7.0, 14.0, 14.0), accent);
        }
        if resp.clicked {
            chosen = Some(ChromeAction::SelectDevice(preset.clone()));
            state.close_overlays();
        }
        y += 44.0;
    }

    if !customs.is_empty() {
        ui.c.line(Point::new(r.x + 12.0, y + 3.0), Point::new(r.right() - 12.0, y + 3.0), Color::white(0.08), 1.0);
        y += 8.0;
        ui.c.text("CUSTOM", Rect::new(r.x + 14.0, y, r.w - 28.0, 16.0), &TextStyle::caption().weight(Weight::Semibold).color(palette::TEXT_FAINT));
        y += 18.0;
        for (i, custom) in customs.iter().take(5).enumerate() {
            let row = Rect::new(r.x + 8.0, y, r.w - 16.0, 38.0);
            let del_r = Rect::new(row.right() - 26.0, row.center().y - 11.0, 22.0, 22.0);
            let del_resp = ui.icon_button(wid_n("dev.custom.del", i as u64), del_r, Icon::Close, palette::TEXT, 15.0);
            if del_resp.clicked {
                return Some(ChromeAction::DeleteCustomDevice(custom.name.clone()));
            }
            let hit_row = Rect::new(row.x, row.y, row.w - 28.0, row.h);
            let resp = ui.button(wid_n("dev.custom", i as u64), hit_row);
            let active = current.is_same_preset(custom);
            if active || resp.hovered {
                ui.c.fill_rrect(row, 8.0, if active { accent.mul_alpha(0.16) } else { Color::white(0.07) });
            }
            ui.c.icon(if custom.mobile { Icon::Phone } else { Icon::Desktop }, Rect::new(row.x + 10.0, row.center().y - 8.0, 16.0, 16.0), if active { accent } else { palette::TEXT_DIM });
            ui.c.text(&custom.name, Rect::new(row.x + 34.0, row.y + 3.0, row.w - 66.0, 17.0), &TextStyle::body().weight(Weight::Medium));
            ui.c.text(&custom.subtitle(), Rect::new(row.x + 34.0, row.y + 20.0, row.w - 66.0, 14.0), &TextStyle::caption().color(palette::TEXT_FAINT));
            if resp.clicked {
                chosen = Some(ChromeAction::SelectDevice(custom.clone()));
                state.close_overlays();
            }
            y += 40.0;
        }
    }

    if chosen.is_some() {
        return chosen;
    }

    ui.c.line(Point::new(r.x + 12.0, y + 3.0), Point::new(r.right() - 12.0, y + 3.0), Color::white(0.08), 1.0);
    y += 10.0;

    if !state.custom_editor {
        let btn = Rect::new(r.x + 10.0, y, r.w - 20.0, 30.0);
        if ui.pill(wid("dev.add"), btn, "Custom device", Some(Icon::Plus), PillStyle::Utility).clicked {
            state.custom_editor = true;
        }
        return None;
    }

    let field_w = r.w - 20.0;
    let name_r = Rect::new(r.x + 10.0, y, field_w, 28.0);
    let _ = ui.text_input_row(wid("dev.custom.name"), name_r, &mut state.custom_name, "Device name", 48, accent, None);
    y += 34.0;
    let half = (field_w - 8.0) * 0.5;
    let w_r = Rect::new(r.x + 10.0, y, half, 28.0);
    let h_r = Rect::new(w_r.right() + 8.0, y, half, 28.0);
    let _ = ui.text_input_row(wid("dev.custom.w"), w_r, &mut state.custom_width, "Width", 5, accent, None);
    let _ = ui.text_input_row(wid("dev.custom.h"), h_r, &mut state.custom_height, "Height", 5, accent, None);
    y += 34.0;

    let mode_r = Rect::new(r.x + 10.0, y, field_w, 26.0);
    let m_resp = ui.button(wid("dev.custom.mobile"), mode_r);
    if m_resp.hovered {
        ui.c.fill_rrect(mode_r, 6.0, Color::white(0.06));
    }
    ui.c.text("Mobile user-agent & touch", Rect::new(mode_r.x + 4.0, mode_r.y, mode_r.w - 48.0, mode_r.h), &TextStyle::footnote());
    crate::pages::settings::draw_switch(ui.c, Rect::new(mode_r.right() - 34.0, mode_r.center().y - 9.0, 32.0, 18.0), state.custom_mobile, accent);
    if m_resp.clicked {
        state.custom_mobile = !state.custom_mobile;
    }
    y += 32.0;

    let save_r = Rect::new(r.x + 10.0, y, field_w, 30.0);
    if ui.pill(wid("dev.custom.save"), save_r, "Apply & Save", Some(Icon::Check), PillStyle::Primary(accent)).clicked {
        let w = state.custom_width.trim().parse::<u16>().unwrap_or(430);
        let h = state.custom_height.trim().parse::<u16>().unwrap_or(932);
        let name = if state.custom_name.trim().is_empty() {
            format!("{w}×{h}")
        } else {
            state.custom_name.trim().to_string()
        };
        let cfg = DeviceConfig::custom(name, w, h, state.custom_mobile);
        state.close_overlays();
        return Some(ChromeAction::SaveCustomDevice(cfg));
    }
    None
}

fn draw_install_popover(
    ui: &mut Ui,
    area: Rect,
    state: &mut ChromeState,
    nav: &Navigation,
    installed_id: Option<&str>,
    accent: Color,
) -> Option<ChromeAction> {
    let r = state.install_overlay_rect(area);
    ui.c.fill_rrect(r, 12.0, Color::rgba(0.125, 0.130, 0.145, 0.98));
    ui.c.stroke_rrect(r.inset(0.5, 0.5), 12.0, Color::white(0.14), 1.0);

    let mut y = r.y + 12.0;
    let heading = if installed_id.is_some() { "Web App Installed" } else { "Install as Web App" };
    ui.c.text(heading, Rect::new(r.x + 14.0, y, r.w - 28.0, 22.0), &TextStyle::body().weight(Weight::Semibold));
    y += 28.0;

    if let Some(id) = installed_id {
        ui.c.text(
            &format!("{} is pinned in Search and opens in its own resizable window without an address bar.", host_of(&nav.url)),
            Rect::new(r.x + 14.0, y, r.w - 28.0, 40.0),
            &TextStyle::footnote().color(palette::TEXT_DIM).wrap().top(),
        );
        y += 46.0;
        let btn_w = (r.w - 36.0) * 0.5;
        let un_r = Rect::new(r.x + 14.0, y, btn_w, 30.0);
        let close_r = Rect::new(un_r.right() + 8.0, y, btn_w, 30.0);
        if ui.pill_button(wid("install.uninstall"), un_r, "Uninstall", Some(Icon::Trash), palette::RED.mul_alpha(0.16), palette::RED).clicked {
            state.close_overlays();
            return Some(ChromeAction::UninstallWebApp(id.to_string()));
        }
        if ui.pill(wid("install.done"), close_r, "Done", None, PillStyle::Utility).clicked {
            state.close_overlays();
        }
    } else {
        let name_r = Rect::new(r.x + 14.0, y, r.w - 28.0, 30.0);
        let _ = ui.text_input_row(wid("install.name"), name_r, &mut state.install_name, "App name", 64, accent, None);
        y += 38.0;
        let btn_w = (r.w - 36.0) * 0.5;
        let cancel_r = Rect::new(r.x + 14.0, y, btn_w, 30.0);
        let ok_r = Rect::new(cancel_r.right() + 8.0, y, btn_w, 30.0);
        if ui.pill(wid("install.cancel"), cancel_r, "Cancel", None, PillStyle::Utility).clicked {
            state.close_overlays();
        }
        if ui.pill(wid("install.confirm"), ok_r, "Install", Some(Icon::InstallApp), PillStyle::Primary(accent)).clicked {
            let name = state.install_name.clone();
            state.close_overlays();
            return Some(ChromeAction::InstallWebApp { name });
        }
    }
    None
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    #[test]
    #[ignore = "Windows Direct2D offscreen controls"]
    fn web_controls_preview() {
        let mut gfx=crate::gfx::Gfx::static_window(96.,Default::default()).unwrap();
        let mut st=crate::state::AppState::new(Default::default(),Default::default());
        st.ai.sites.selected=Some(crate::ai_sites::Site::from_key("gemini"));
        let mut input=Input::default();
        let mut hits=Vec::new();
        let mut chrome=ChromeState::new(false);
        for (name,width) in [("ai",420),("browser",470),("compact",340),("app",420),("external",470)] {
            let height=if name=="external"{240}else{180};
            let bounds=windows::Win32::Foundation::RECT{left:0,top:0,right:width,bottom:height};
            gfx.set_surface(width,height).unwrap();
            gfx.request_capture(bounds);
            let mut c=gfx.begin(bounds).unwrap();
            let area=Rect::new(0.,0.,width as f32,height as f32);
            chrome.is_web_app=name=="app" || name=="external";
            chrome.external_link=(name=="external").then(||"https://github.com/mthlpbs/lumo".to_string());
            hits.clear();
            let mut ui=Ui::new(&mut c,&mut input,&mut hits,1.3);
            if name=="ai" {
                crate::ai_sites::draw_web(&mut ui,&mut st,area,true);
            }else{
                let app_home = chrome.is_web_app.then_some("https://www.google.com/");
                let app_name = chrome.is_web_app.then_some("WhatsApp");
                let nav=Navigation{url:"https://www.google.com/".into(),back:true,loading:true,progress:0.65,..Default::default()};
                draw(&mut ui,area,&mut chrome,&nav,None,&DeviceConfig::desktop(),&[],&[],true,None,app_name,app_home,1.0,st.settings.search.engine,false,"",Color::hex(0x387BFF),false,false);
            }
            drop(ui);drop(c);gfx.end().unwrap();
            let pixels=gfx.take_capture();
            assert!(hits.len()>=5);
            if let Some(dir)=std::env::var_os("LUMO_EYES_QA"){
                crate::png::save_rgba(std::path::PathBuf::from(dir).join(format!("{name}.png")),width as u32,height as u32,&crate::png::pbgra_to_rgba(&pixels)).unwrap();
            }
        }
    }
}
