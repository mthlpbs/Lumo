//! Borderless browser and installed app surfaces.
use crate::{
    gfx::{Gfx, Image},
    search_web::Navigation,
    state::AppState,
    ui::{wid, Hit, Input, KeyInput, MouseButton, Ui, WidgetId},
    web_chrome::{self, ChromeAction, ChromeState},
};
use lumo_core::{
    geom::{Color, Point, Rect},
    web_apps::DeviceConfig,
};
use windows::{
    core::{w, HSTRING, Result},
    Win32::{
        Foundation::*,
        Graphics::Gdi::{MonitorFromWindow, ScreenToClient, MONITOR_DEFAULTTONEAREST},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const WM_MOUSELEAVE_: u32 = 0x02A3;
// Acrylic blur behind the layered surface tinted by website theme color.
// Falls back to ACCENT_ENABLE_BLURBEHIND while dragging or when Acrylic is unavailable.
fn apply_glass(hwnd: HWND, tint: Option<Color>, dragging: bool) {
    use windows::Win32::System::LibraryLoader::GetProcAddress;
    #[repr(C)]
    struct Data {
        attribute: u32,
        policy: *mut [u32; 4],
        size: usize,
    }
    unsafe {
        let Ok(module) = GetModuleHandleW(w!("user32.dll")) else {
            return;
        };
        let Some(proc) = GetProcAddress(module, windows::core::s!("SetWindowCompositionAttribute")) else {
            return;
        };
        let set: unsafe extern "system" fn(HWND, *mut Data) -> BOOL = std::mem::transmute(proc);
        if !dragging {
            let c = tint.unwrap_or(Color::rgba(0.06, 0.07, 0.09, 1.0));
            let r = (c.r.clamp(0.0, 1.0) * 255.0).round() as u32;
            let g = (c.g.clamp(0.0, 1.0) * 255.0).round() as u32;
            let b = (c.b.clamp(0.0, 1.0) * 255.0).round() as u32;
            let alpha: u32 = 0x38;
            let abgr = (alpha << 24) | (b << 16) | (g << 8) | r;
            // WCA_ACCENT_POLICY (19), ACCENT_ENABLE_ACRYLICBLURBEHIND (4), gradient flag (2).
            let mut policy = [4, 2, abgr, 0];
            let mut data = Data {
                attribute: 19,
                policy: &mut policy,
                size: std::mem::size_of_val(&policy),
            };
            if set(hwnd, &mut data).as_bool() {
                return;
            }
        }
        // Fallback: ACCENT_ENABLE_BLURBEHIND (3).
        let mut policy = [3, 0, 0, 0];
        let mut data = Data {
            attribute: 19,
            policy: &mut policy,
            size: std::mem::size_of_val(&policy),
        };
        let _ = set(hwnd, &mut data);
    }
}
const TIMER_CARET: usize = 77;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebWindowKind {
    Browser,
    WebApp(String),
}

pub struct BrowserWindow {
    pub hwnd: HWND,
    pub kind: WebWindowKind,
    pub chrome: ChromeState,
    pub always_on_top: bool,
    gfx: Gfx,
    input: Input,
    hits: Vec<Hit>,
    dirty: bool,
    outline:Option<(i32,i32,i32)>,
    shown: bool,
    activated: bool,
    glass_tint: Option<Color>,
    sizing_or_moving: bool,
    pending_action: Option<ChromeAction>,
    #[cfg(test)]
    pub paints: usize,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(result) = crate::search_menu::message(msg, wp, lp) {
        return result;
    }
    if msg == WM_NCCALCSIZE {
        return LRESULT(0);
    }
    if matches!(msg, WM_NCACTIVATE | WM_ERASEBKGND) {
        return LRESULT(1);
    }
    if let Some(Some(result)) =
        crate::app::with_app(|app| app.handle_browser_window(hwnd, msg, wp, lp))
    {
        return result;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl BrowserWindow {
    pub fn new(anchor: HWND, config: &lumo_core::search::Config) -> Result<Self> {
        Self::new_web(
            anchor,
            WebWindowKind::Browser,
            "Lumo Browser",
            config.mini_width,
            config.mini_height,
            None,
            true,
        )
    }

    pub fn new_web(
        anchor: HWND,
        kind: WebWindowKind,
        title: &str,
        width_dip: u16,
        height_dip: u16,
        pos: Option<(i32, i32)>,
        always_on_top: bool,
    ) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = w!("Lumo.MiniBrowser");
            let wc = WNDCLASSEXW {
                style: CS_DBLCLKS,
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(windows::core::Error::from_win32());
            }
            let monitor =
                crate::window::monitor_info(MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST))
                    .unwrap_or_else(|| {
                        crate::window::pick_monitor(lumo_core::settings::MonitorChoice::Cursor)
                    });
            let available_w = (monitor.work.right - monitor.work.left - 24).max(1);
            let available_h = (monitor.work.bottom - monitor.work.top - 24).max(1);
            let scale = monitor
                .scale()
                .min(available_w as f32 / 280.0)
                .min(available_h as f32 / 200.0)
                .max(0.25);
            let width = (f32::from(width_dip.max(280)) * scale)
                .round()
                .min(available_w as f32) as i32;
            let height = (f32::from(height_dip.max(240)) * scale)
                .round()
                .min(available_h as f32) as i32;
            let (x, y) = match pos {
                Some((px, py)) => {
                    let max_x = (monitor.work.right - width).max(monitor.work.left);
                    let max_y = (monitor.work.bottom - height).max(monitor.work.top);
                    (px.clamp(monitor.work.left, max_x), py.clamp(monitor.work.top, max_y))
                }
                None => (monitor.work.right - width - 20, monitor.work.top + 24),
            };
            let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW;
            if always_on_top {
                ex |= WS_EX_TOPMOST;
            }
            let is_web_app = matches!(kind, WebWindowKind::WebApp(_));
            let hwnd = CreateWindowExW(
                ex,
                class,
                &HSTRING::from(title),
                WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
                x,
                y,
                width,
                height,
                None,
                None,
                instance,
                None,
            )?;
            apply_glass(hwnd, None, false);
            let gfx = match Gfx::static_window(scale * 96.0, hwnd) {
                Ok(gfx) => gfx,
                Err(error) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(error);
                }
            };
            Ok(Self {
                hwnd,
                kind,
                chrome: ChromeState::new(is_web_app),
                always_on_top,
                gfx,
                input: Input::default(),
                hits: vec![],
                dirty: true,
                outline:None,
                shown: false,
                activated: false,
                glass_tint: None,
                sizing_or_moving: false,
                pending_action: None,
                #[cfg(test)]
                paints: 0,
            })
        }
    }

    pub fn set_theme_color(&mut self, color: Option<Color>) {
        if self.chrome.theme_color != color || self.glass_tint != color {
            self.chrome.theme_color = color;
            self.glass_tint = color;
            apply_glass(self.hwnd, color, self.sizing_or_moving);
            self.dirty = true;
        }
    }
    pub fn set_external_link(&mut self, url: Option<String>) {
        if self.chrome.external_link != url {
            if url.is_some() {
                self.chrome.close_overlays();
            }
            self.chrome.external_link = url;
            self.dirty = true;
        }
    }
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn apply_size(&mut self, config: &lumo_core::search::Config) {
        unsafe {
            let Some(m) =
                crate::window::monitor_info(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST))
            else {
                return;
            };
            let mut r = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut r);
            let s = self.gfx.scale();
            let w = (f32::from(config.mini_width.max(280)) * s)
                .round()
                .min((m.work.right - m.work.left - 16) as f32) as i32;
            let h = (f32::from(config.mini_height.max(240)) * s)
                .round()
                .min((m.work.bottom - m.work.top - 16) as f32) as i32;
            if r.right - r.left != w || r.bottom - r.top != h {
                let x = r.left.clamp(m.work.left, (m.work.right - w).max(m.work.left));
                let y = r.top.clamp(m.work.top, (m.work.bottom - h).max(m.work.top));
                let _ = SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                self.dirty = true;
            }
        }
    }

    pub fn take_action(&mut self) -> Option<ChromeAction> {
        self.pending_action.take()
    }

    pub fn set_always_on_top(&mut self, on: bool) {
        self.always_on_top = on;
        unsafe {
            let z = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let _ = SetWindowPos(self.hwnd, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        self.dirty = true;
    }

    pub fn window_geometry(&self) -> (u16, u16, i32, i32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
        }
        let s = self.gfx.scale().max(0.25);
        let w = ((r.right - r.left) as f32 / s).round().clamp(280.0, 3840.0) as u16;
        let h = ((r.bottom - r.top) as f32 / s).round().clamp(240.0, 2400.0) as u16;
        (w, h, r.left, r.top)
    }

    pub fn scale(&self) -> f32 {
        self.gfx.scale()
    }

    pub fn client_area_dip(&self) -> Rect {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        let s = self.gfx.scale().max(0.25);
        Rect::new(0.0, 0.0, r.right as f32 / s, r.bottom as f32 / s)
    }

    pub fn focus(&self) {
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(self.hwnd);
        }
    }

    pub fn minimize(&mut self) {
        self.hide();
    }

    pub fn show(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if IsIconic(self.hwnd).as_bool(){SW_RESTORE}else{SW_SHOW});
        }
        self.shown = true;
        self.dirty = true;
        self.focus();
    }

    pub fn hide(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CARET);
        }
        if self.shown {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.shown = false;
            self.dirty = true;
        }
    }

    pub fn focus_field(&mut self, id: WidgetId, len: usize, select_all: bool) {
        self.input.focused = Some(id);
        self.input.caret = len;
        self.input.selection_all = select_all;
        self.input.selection_anchor = select_all.then_some(0);
        self.input.selection_owner = Some(id);
        self.dirty = true;
        self.focus();
    }

    pub fn focus_address(&mut self, len: usize) {
        if self.chrome.is_web_app {
            return;
        }
        self.chrome.close_overlays();
        self.chrome.address_editing = true;
        self.focus_field(wid("chrome.address"), len, true);
    }

    pub fn blur_address(&mut self) {
        self.chrome.address_editing = false;
        if self.input.focused == Some(wid("chrome.address")) {
            self.input.focused = None;
            self.input.selection_all = false;
            self.input.selection_anchor = None;
        }
        self.dirty = true;
    }

    pub fn is_address_focused(&self) -> bool {
        self.input.focused == Some(wid("chrome.address"))
    }

    fn is_text_input_focused(&self) -> bool {
        matches!(
            self.input.focused,
            Some(id)
                if id == wid("chrome.address")
                    || id == wid("dev.custom.name")
                    || id == wid("dev.custom.w")
                    || id == wid("dev.custom.h")
                    || id == wid("install.name")
        )
    }

    pub fn page_bounds(&self) -> (RECT, f32) {
        let s = self.gfx.scale();
        let page = self.chrome.snapped_web_rect(self.client_area_dip(), s);
        (
            RECT {
                left: (page.x * s).round() as i32,
                top: (page.y * s).round() as i32,
                right: (page.right() * s).round() as i32,
                bottom: (page.bottom() * s).round() as i32,
            },
            s,
        )
    }

    /// Overlay cutout rects in WebView host client pixels (relative to page origin), with corner radii.
    pub fn overlay_rects_px(&self, custom_count: usize) -> Vec<(RECT, f32)> {
        let area = self.client_area_dip();
        let s = self.gfx.scale();
        let (page, _) = self.page_bounds();
        self.chrome
            .overlay_rects(area, custom_count)
            .into_iter()
            .map(|(r, radius)| {
                (
                    RECT {
                        left: (r.x * s).round() as i32 - page.left,
                        top: (r.y * s).round() as i32 - page.top,
                        right: (r.right() * s).round() as i32 - page.left,
                        bottom: (r.bottom() * s).round() as i32 - page.top,
                    },
                    radius,
                )
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_chrome(
        &mut self,
        st: &mut AppState,
        nav: &Navigation,
        favicon: Option<&Image>,
        current_device: &DeviceConfig,
        installed_id: Option<&str>,
        app_name: Option<&str>,
        app_home_url: Option<&str>,
        zoom: f64,
        web_visible: bool,
        web_error: &str,
        is_home: bool,
    ) -> Result<(bool, ChromeAction)> {
        self.input.begin_frame();
        if !self.dirty && self.shown && self.pending_action.is_none() {
            return Ok((false, ChromeAction::None));
        }
        self.dirty = false;
        #[cfg(test)]
        {
            self.paints += 1;
        }
        let mut bounds = RECT::default();
        unsafe {
            GetWindowRect(self.hwnd, &mut bounds)?;
        }
        let (w, h) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        self.gfx.set_surface(w, h)?;
        let area = Rect::new(
            0.0,
            0.0,
            w as f32 / self.gfx.scale(),
            h as f32 / self.gfx.scale(),
        );
        let mut c = self.gfx.begin(RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        })?;
        self.hits.clear();
        let mut ui = Ui::new(&mut c, &mut self.input, &mut self.hits, st.now);
        self.chrome.maximized=unsafe{IsZoomed(self.hwnd)}.as_bool();
        let mut action = web_chrome::draw(
            &mut ui,
            area,
            &mut self.chrome,
            nav,
            favicon,
            current_device,
            &st.settings.web.custom_devices,
            &st.store.pinned_sites,
            self.always_on_top,
            installed_id,
            app_name,
            app_home_url,
            zoom,
            st.settings.search.engine,
            web_visible,
            web_error,
            st.accent,
            is_home,
            st.power.saver,
        );
        if action == ChromeAction::None {
            if let Some(pending) = self.pending_action.take() {
                action = pending;
            }
        } else {
            self.pending_action = None;
        }
        let repaint = ui.repaint_requested() || ui.anim_requested();
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CARET);
            if !st.power.saver && GetForegroundWindow() == self.hwnd {
                if let Some(t) = ui.input.caret_wake {
                    SetTimer(
                        self.hwnd,
                        TIMER_CARET,
                        ((t - st.now) * 1000.0).ceil().max(10.0) as u32,
                        None,
                    );
                }
            }
        }
        if let Some(text) = ui.input.clipboard_write.take() {
            st.cmd(crate::commands::Command::CopyText(text));
        }
        drop(ui);
        drop(c);
        self.gfx.end()?;
        // One silhouette clips the accent blur, the native page and the toolbar.
        let diameter=if unsafe{IsZoomed(self.hwnd)}.as_bool(){0}else{(2.*web_chrome::WINDOW_RADIUS*self.gfx.scale()).round() as i32};
        if self.outline!=Some((w,h,diameter)){
            use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn,DeleteObject,SetWindowRgn};
            unsafe{
                let region=CreateRoundRectRgn(0,0,w+1,h+1,diameter,diameter);
                if !region.is_invalid(){
                    if SetWindowRgn(self.hwnd,region,true)==0{let _=DeleteObject(region);}
                    else{self.outline=Some((w,h,diameter));}
                }
            }
        }
        self.gfx.present(bounds.left, bounds.top)?;
        self.input.end_frame();
        if action==ChromeAction::RestoreSize {
            unsafe{let _=PostMessageW(self.hwnd,WM_SYSCOMMAND,WPARAM(if self.chrome.maximized{SC_RESTORE}else{SC_MAXIMIZE} as usize),LPARAM(0));}
            action=ChromeAction::None;
        }
        if !self.shown {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.shown = true;
        }
        if !self.activated {
            self.focus();
            self.activated = true;
        }
        self.dirty = repaint;
        Ok((repaint, action))
    }

    pub fn message(
        &mut self,
        _st: &mut AppState,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
    ) -> Option<LRESULT> {
        unsafe {
            self.input.ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            self.input.shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            match msg {
                WM_NCHITTEST => {
                    let mut p = POINT {
                        x: lp.0 as i16 as i32,
                        y: (lp.0 >> 16) as i16 as i32,
                    };
                    let _ = ScreenToClient(self.hwnd, &mut p);
                    let mut r = RECT::default();
                    let _ = GetClientRect(self.hwnd, &mut r);
                    let s = self.gfx.scale();
                    let pt = Point::new(p.x as f32 / s, p.y as f32 / s);
                    let over_control = self.hits.iter().any(|h| h.rect.contains(pt));
                    let outer = (5.0 * s).round() as i32;
                    let on_outer_border = p.x < outer || p.x >= r.right - outer || p.y < outer || p.y >= r.bottom - outer;
                    // Never let the 28-DIP corner resize box steal clicks on traffic lights or corner controls.
                    if !over_control || on_outer_border {
                        if let Some(hit) = crate::window::mini_resize_hit(p, r, s) {
                            return Some(LRESULT(hit as isize));
                        }
                    }
                    let top_limit = (self.chrome.web_top(self.client_area_dip()) * s) as i32;
                    let hit = if p.y < top_limit && !self.chrome.has_overlay() && !over_control {
                        HTCAPTION
                    } else {
                        HTCLIENT
                    };
                    return Some(LRESULT(hit as isize));
                }
                WM_GETMINMAXINFO => {
                    let monitor = crate::window::monitor_info(MonitorFromWindow(
                        self.hwnd,
                        MONITOR_DEFAULTTONEAREST,
                    ))?;
                    let info = &mut *(lp.0 as *mut MINMAXINFO);
                    let s = self.gfx.scale();
                    info.ptMaxTrackSize = POINT {
                        x: monitor.work.right - monitor.work.left,
                        y: monitor.work.bottom - monitor.work.top,
                    };
                    info.ptMaxSize=info.ptMaxTrackSize;
                    info.ptMaxPosition=POINT{x:monitor.work.left-monitor.rect.left,y:monitor.work.top-monitor.rect.top};
                    info.ptMinTrackSize = POINT {
                        x: (280.0 * s).round().min(info.ptMaxTrackSize.x as f32) as i32,
                        y: (240.0 * s).round().min(info.ptMaxTrackSize.y as f32) as i32,
                    };
                    return Some(LRESULT(0));
                }
                WM_DPICHANGED => {
                    self.gfx.set_dpi(GetDpiForWindow(self.hwnd) as f32);
                    let r = &*(lp.0 as *const RECT);
                    let _ = SetWindowPos(
                        self.hwnd,
                        None,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP => {
                    let s = self.gfx.scale();
                    let p = Point::new(lp.0 as i16 as f32 / s, (lp.0 >> 16) as i16 as f32 / s);
                    self.input.mouse = Some(p);
                    if msg == WM_LBUTTONDOWN || msg == WM_LBUTTONDBLCLK {
                        self.input.double_click = msg == WM_LBUTTONDBLCLK;
                        self.input.down = true;
                        self.input.just_pressed = true;
                        self.input.press_pos = Some(p);
                        self.input.pressed_id = self
                            .hits
                            .iter()
                            .rev()
                            .find(|h| h.rect.contains(p))
                            .map(|h| h.id);
                        SetCapture(self.hwnd);
                    } else if msg == WM_LBUTTONUP {
                        let hit = self
                            .hits
                            .iter()
                            .rev()
                            .find(|h| h.rect.contains(p))
                            .map(|h| h.id);
                        if hit == self.input.pressed_id {
                            if hit == Some(wid("chrome.close")) {
                                self.pending_action = Some(ChromeAction::Close);
                            }
                            self.input.clicked = hit.map(|id| (id, MouseButton::Left));
                        }
                        self.input.released = self.input.pressed_id.map(|id| (id, p));
                        self.input.down = false;
                        self.input.pressed_id = None;
                        let _ = ReleaseCapture();
                    }
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut track);
                }
                WM_MOUSELEAVE_ | WM_CAPTURECHANGED => {
                    self.input.mouse = None;
                    self.input.down = false;
                    self.input.pressed_id = None;
                }
                WM_SETCURSOR if lp.0 as u16 as u32 == HTCLIENT => {
                    let hit = self
                        .input
                        .mouse
                        .and_then(|p| self.hits.iter().rev().find(|h| h.rect.contains(p)));
                    let is_text = hit.is_some_and(|h| {
                        h.id == wid("chrome.address")
                            || h.id == wid("dev.custom.name")
                            || h.id == wid("dev.custom.w")
                            || h.id == wid("dev.custom.h")
                            || h.id == wid("install.name")
                    });
                    SetCursor(
                        LoadCursorW(
                            None,
                            if is_text {
                                IDC_IBEAM
                            } else if hit.is_some() {
                                IDC_HAND
                            } else {
                                IDC_ARROW
                            },
                        )
                        .unwrap_or_default(),
                    );
                    return Some(LRESULT(1));
                }
                WM_CHAR => {
                    if self.is_text_input_focused() {
                        crate::ui::push_char(&mut self.input, wp.0 as u32);
                    }
                }
                WM_PASTE => {
                    if self.is_text_input_focused() {
                        crate::ui::paste_text(&mut self.input, self.hwnd);
                    }
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                    if ctrl && wp.0 == b'L' as usize && !self.chrome.is_web_app {
                        self.pending_action = Some(ChromeAction::FocusAddress);
                    } else if wp.0 == VK_ESCAPE.0 as usize {
                        if self.chrome.has_overlay() {
                            self.chrome.close_overlays();
                        } else if self.is_text_input_focused() {
                            self.input.keys.push(KeyInput::Escape);
                        } else {
                            self.pending_action = Some(ChromeAction::Close);
                        }
                    } else if self.is_text_input_focused() && msg == WM_KEYDOWN {
                        if ctrl && wp.0 == b'C' as usize {
                            self.input.keys.push(KeyInput::Copy);
                        } else if ctrl && wp.0 == b'X' as usize {
                            self.input.keys.push(KeyInput::Cut);
                        } else if ctrl && wp.0 == b'V' as usize {
                            crate::ui::paste_text(&mut self.input, self.hwnd);
                        } else if self.input.shift
                            && [VK_LEFT.0, VK_RIGHT.0, VK_HOME.0, VK_END.0]
                                .contains(&(wp.0 as u16))
                        {
                            self.input.keys.push(match VIRTUAL_KEY(wp.0 as u16) {
                                VK_LEFT => KeyInput::SelectLeft,
                                VK_RIGHT => KeyInput::SelectRight,
                                VK_HOME => KeyInput::SelectHome,
                                _ => KeyInput::SelectEnd,
                            });
                        } else if matches!(wp.0 as u16, 0x26 | 0x28) {
                            self.input.keys.push(if wp.0 as u16 == 0x26 {
                                KeyInput::Up
                            } else {
                                KeyInput::Down
                            });
                        } else if wp.0 == VK_RETURN.0 as usize {
                            self.input.keys.push(KeyInput::Enter);
                        } else {
                            crate::ui::text_key(&mut self.input, self.hwnd, wp);
                        }
                    } else if let Some(action) =
                        crate::search_web::Action::from_key(wp.0 as u32, ctrl, alt)
                    {
                        self.pending_action = Some(match action {
                            crate::search_web::Action::Back => ChromeAction::Back,
                            crate::search_web::Action::Forward => ChromeAction::Forward,
                            crate::search_web::Action::Reload => ChromeAction::Reload,
                            crate::search_web::Action::Stop => ChromeAction::Stop,
                            crate::search_web::Action::Address => {
                                if self.chrome.is_web_app {
                                    ChromeAction::None
                                } else {
                                    ChromeAction::FocusAddress
                                }
                            }
                        });
                    } else if msg == WM_SYSKEYDOWN {
                        return None;
                    }
                }
                WM_TIMER if wp.0 == TIMER_CARET => {
                    let _ = KillTimer(self.hwnd, TIMER_CARET);
                }
                WM_PAINT => {
                    let _ = windows::Win32::Graphics::Gdi::ValidateRect(self.hwnd, None);
                }
                WM_CLOSE => {
                    self.pending_action = Some(ChromeAction::Close);
                }
                WM_KILLFOCUS => {
                    if self.is_address_focused() {
                        self.chrome.address_editing = false;
                        self.input.focused = None;
                    }
                }
                WM_SYSCOMMAND if (wp.0 & 0xFFF0) == SC_MINIMIZE as usize => {
                    self.pending_action = Some(ChromeAction::MinimizeToQuickball);
                    return Some(LRESULT(0));
                }
                WM_ENTERSIZEMOVE => {
                    self.sizing_or_moving = true;
                    apply_glass(self.hwnd, self.chrome.theme_color, true);
                }
                WM_EXITSIZEMOVE => {
                    self.sizing_or_moving = false;
                    apply_glass(self.hwnd, self.chrome.theme_color, false);
                }
                WM_SIZE | WM_MOVE => {}
                _ => return None,
            }
        }
        self.dirty = true;
        Some(LRESULT(0))
    }
}

impl Drop for BrowserWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_CARET);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Windows desktop with an off-screen fixture"]
    fn native_minimize_restore(){
        let mut window=BrowserWindow::new_web(HWND::default(),WebWindowKind::WebApp("test".into()),"Lumo test",420,480,None,false).unwrap();
        unsafe {
            SetWindowPos(window.hwnd,None,-30000,-30000,0,0,SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOZORDER).unwrap();
            let _=ShowWindow(window.hwnd,SW_SHOWNOACTIVATE);
            window.minimize();
            assert!(!IsWindowVisible(window.hwnd).as_bool());
            window.show();
            assert!(IsWindowVisible(window.hwnd).as_bool());
        }
    }
    #[test]
    #[ignore = "requires a Windows desktop; offline browser/webapp corner resize"]
    fn mini_corners_resize_diagonally_without_navigation() {
        let mut st = AppState::new(Default::default(), Default::default());
        st.power.saver = true;
        let mut w = BrowserWindow::new_web(
            HWND::default(),
            WebWindowKind::WebApp("fixture".into()),
            "Fixture",
            480,
            680,
            None,
            true,
        )
        .unwrap();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            w.gfx.set_dpi(scale * 96.0);
            let hwnd = w.hwnd;
            crate::window::check_mini_resize_corners(hwnd, scale, |lp| {
                w.message(&mut st, WM_NCHITTEST, WPARAM(0), lp)
            });
        }
        assert!(st.cmds.is_empty());
    }
}
