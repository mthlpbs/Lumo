//! Detached Web AI companion window (ChatGPT, Gemini, Claude, Muse).
//! Constructed only when opened; shares Search's WebView2 runtime and core ad blocking.
use crate::{
    gfx::Gfx,
    state::AppState,
    ui::{Hit, Input, MouseButton},
};
use lumo_core::geom::{Color, Point, Rect};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::*,
        Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, InvalidateRect, ScreenToClient, SetWindowRgn},
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

pub(crate) const CORNER_RADIUS: f32 = 24.0;
pub const CHECK_ACTIVATION: u32 = WM_APP + 98;

pub struct AiWindow {
    pub hwnd: HWND,
    gfx: Gfx,
    input: Input,
    hits: Vec<Hit>,
    resting: bool,
    restore_after_rest: bool,
    double_press: bool,
    outline: Option<(i32, i32, i32)>,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCCALCSIZE {
        return LRESULT(0);
    }
    if matches!(msg, WM_NCACTIVATE | WM_ERASEBKGND) {
        return LRESULT(1);
    }
    match crate::app::with_app(|app| app.handle_ai_window(hwnd, msg, wp, lp)) {
        Some(Some(r)) => return r,
        None if msg == CHECK_ACTIVATION => {
            crate::app::note_missed(msg, WPARAM(0), LPARAM(hwnd.0 as isize));
            return LRESULT(0);
        }
        _ => {}
    }
    if msg == WM_ACTIVATE && (wp.0 & 0xffff) as u32 == WA_INACTIVE {
        let _ = PostMessageW(hwnd, CHECK_ACTIVATION, WPARAM(0), LPARAM(0));
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl AiWindow {
    pub fn new() -> Result<Self> {
        Self::with_config(&lumo_core::ai::Config::default())
    }

    pub fn with_config(config: &lumo_core::ai::Config) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = w!("Lumo.AiChat");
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
            let monitor = crate::window::pick_monitor(lumo_core::settings::MonitorChoice::Cursor);
            let scale = monitor.dpi as f32 / 96.0;
            let w = (f32::from(config.mini_width.clamp(360, 1920)) * scale)
                .min((monitor.work.right - monitor.work.left - 24) as f32) as i32;
            let h = (f32::from(config.mini_height.clamp(360, 1600)) * scale)
                .min((monitor.work.bottom - monitor.work.top - 24) as f32) as i32;
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class,
                w!("AI — Lumo"),
                WS_POPUP | WS_THICKFRAME | WS_SYSMENU,
                monitor.work.right - w - 12,
                monitor.work.top + 12,
                w,
                h,
                None,
                None,
                instance,
                None,
            )?;
            let gfx = match Gfx::static_window(scale * 96.0, hwnd) {
                Ok(g) => g,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            Ok(Self {
                hwnd,
                gfx,
                input: Input::default(),
                hits: vec![],
                resting: false,
                restore_after_rest: false,
                double_press: false,
                outline: None,
            })
        }
    }

    pub fn show(&self) {
        unsafe {
            let monitor = crate::window::pick_monitor(lumo_core::settings::MonitorChoice::Cursor);
            let mut bounds = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut bounds);
            let gap = (12.0 * monitor.dpi as f32 / 96.0) as i32;
            let width = (bounds.right - bounds.left).min(monitor.work.right - monitor.work.left - 2 * gap);
            let height = (bounds.bottom - bounds.top).min(monitor.work.bottom - monitor.work.top - 2 * gap);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                bounds.left.clamp(monitor.work.left, monitor.work.right - width),
                bounds.top.clamp(monitor.work.top, monitor.work.bottom - height),
                width,
                height,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.invalidate();
    }

    pub fn size(&self) -> (u16, u16) {
        unsafe {
            let mut r = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut r);
            (
                ((r.right - r.left) as f32 / self.gfx.scale()).round().clamp(360.0, 1920.0) as u16,
                ((r.bottom - r.top) as f32 / self.gfx.scale()).round().clamp(360.0, 1600.0) as u16,
            )
        }
    }

    pub fn apply_size(&self, config: &lumo_core::ai::Config) {
        unsafe {
            let monitor = crate::window::monitor_info(windows::Win32::Graphics::Gdi::MonitorFromWindow(
                self.hwnd,
                windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST,
            ));
            if let Some(m) = monitor {
                let mut r = RECT::default();
                let _ = GetWindowRect(self.hwnd, &mut r);
                let w = (f32::from(config.mini_width.clamp(360, 1920)) * self.gfx.scale())
                    .min((m.work.right - m.work.left - 16) as f32) as i32;
                let h = (f32::from(config.mini_height.clamp(360, 1600)) * self.gfx.scale())
                    .min((m.work.bottom - m.work.top - 16) as f32) as i32;
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    r.left.clamp(m.work.left, m.work.right - w),
                    r.top.clamp(m.work.top, m.work.bottom - h),
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                self.invalidate();
            }
        }
    }

    pub fn rest(&mut self, on: bool) {
        if self.resting == on {
            return;
        }
        self.resting = on;
        unsafe {
            if on {
                self.restore_after_rest = IsWindowVisible(self.hwnd).as_bool();
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            } else if self.restore_after_rest {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.invalidate();
            }
        }
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn page_bounds(&self) -> (RECT, f32) {
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rect);
        }
        (rect, self.gfx.scale())
    }

    pub fn draw(&mut self, st: &mut AppState) -> Result<()> {
        self.input.begin_frame();
        if self.resting {
            return Ok(());
        }
        self.gfx.set_look(lumo_core::look::of(st.settings.theme));
        let mut bounds = RECT::default();
        unsafe {
            GetWindowRect(self.hwnd, &mut bounds)?;
        }
        let (w, h) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        let diameter = (2.0 * CORNER_RADIUS * self.gfx.scale()).round() as i32;
        if self.outline != Some((w, h, diameter)) {
            unsafe {
                let region = CreateRoundRectRgn(0, 0, w + 1, h + 1, diameter, diameter);
                if !region.is_invalid() {
                    if SetWindowRgn(self.hwnd, region, true) != 0 {
                        self.outline = Some((w, h, diameter));
                    } else {
                        let _ = DeleteObject(region);
                    }
                }
            }
        }
        self.gfx.set_surface(w, h)?;
        let area = Rect::new(0.0, 0.0, w as f32 / self.gfx.scale(), h as f32 / self.gfx.scale());
        self.hits.clear();
        let mut c = self.gfx.begin(RECT { left: 0, top: 0, right: w, bottom: h })?;
        let mut ui = crate::ui::Ui::new(&mut c, &mut self.input, &mut self.hits, st.now);
        if !(st.ai.sites.web_visible && st.ai.full_open) {
            ui.c.fill_rrect(area.inset(1.0, 1.0), CORNER_RADIUS, Color::black(1.0));
        }
        crate::ai_sites::draw_web(&mut ui, st, area, true);
        let repaint = ui.repaint_requested();
        drop(ui);
        drop(c);
        self.input.end_frame();
        self.gfx.end()?;
        self.gfx.present(bounds.left, bounds.top)?;
        if repaint {
            self.invalidate();
        }
        Ok(())
    }

    pub fn message(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        unsafe {
            match msg {
                WM_ERASEBKGND => return Some(LRESULT(1)),
                WM_GETMINMAXINFO => {
                    let m = &mut *(lp.0 as *mut MINMAXINFO);
                    m.ptMinTrackSize = POINT {
                        x: (340.0 * self.gfx.scale()) as i32,
                        y: (360.0 * self.gfx.scale()) as i32,
                    };
                    return Some(LRESULT(0));
                }
                WM_NCCALCSIZE => return Some(LRESULT(0)),
                WM_SETCURSOR if lp.0 as u16 as u32 == HTCLIENT => {
                    let cursor = self
                        .input
                        .mouse
                        .and_then(|p| self.hits.iter().rev().find(|h| h.rect.contains(p)))
                        .map(|h| h.cursor);
                    let cursor = match cursor {
                        Some(crate::ui::CursorKind::Text) => IDC_IBEAM,
                        Some(crate::ui::CursorKind::Hand) => IDC_HAND,
                        _ => IDC_ARROW,
                    };
                    SetCursor(LoadCursorW(None, cursor).unwrap_or_default());
                    return Some(LRESULT(1));
                }
                WM_NCHITTEST => {
                    let mut p = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                    let _ = ScreenToClient(self.hwnd, &mut p);
                    let mut r = RECT::default();
                    let _ = GetClientRect(self.hwnd, &mut r);
                    let s = self.gfx.scale();
                    let pt = Point::new(p.x as f32 / s, p.y as f32 / s);
                    let over_control = self.hits.iter().any(|h| h.rect.contains(pt));
                    let outer = (5.0 * s).round() as i32;
                    let on_outer_border = p.x < outer || p.x >= r.right - outer || p.y < outer || p.y >= r.bottom - outer;
                    if !over_control || on_outer_border {
                        if let Some(hit) = crate::window::mini_resize_hit(p, r, s) {
                            return Some(LRESULT(hit as isize));
                        }
                    }
                    let hit = if p.y < (crate::ai_sites::BAR_H * s) as i32 && !over_control {
                        HTCAPTION
                    } else {
                        HTCLIENT
                    };
                    return Some(LRESULT(hit as isize));
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP => {
                    let scale = self.gfx.scale();
                    let p = Point::new(lp.0 as i16 as f32 / scale, (lp.0 >> 16) as i16 as f32 / scale);
                    self.input.mouse = Some(p);
                    if msg == WM_LBUTTONDOWN || msg == WM_LBUTTONDBLCLK {
                        self.double_press = msg == WM_LBUTTONDBLCLK;
                        self.input.double_click = self.double_press;
                        self.input.shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                        self.input.down = true;
                        self.input.just_pressed = true;
                        self.input.press_pos = Some(p);
                        self.input.pressed_id = self.hits.iter().rev().find(|h| h.rect.contains(p)).map(|h| h.id);
                        SetCapture(self.hwnd);
                    } else if msg == WM_LBUTTONUP {
                        let id = self.hits.iter().rev().find(|h| h.rect.contains(p)).map(|h| h.id);
                        if id == self.input.pressed_id && !self.double_press {
                            self.input.clicked = id.map(|id| (id, MouseButton::Left));
                        }
                        if self.input.down {
                            self.input.released = self.input.pressed_id.map(|id| (id, p));
                        }
                        self.input.down = false;
                        self.input.pressed_id = None;
                        self.double_press = false;
                        let _ = ReleaseCapture();
                    }
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut t);
                }
                0x02a3 => {
                    self.input.mouse = None;
                }
                WM_MOUSEWHEEL => self.input.wheel += (wp.0 >> 16) as u16 as i16 as f32 / 120.0,
                WM_KEYDOWN => {
                    if VIRTUAL_KEY(wp.0 as u16) == VK_ESCAPE {
                        let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                WM_DPICHANGED => {
                    self.gfx.set_dpi(GetDpiForWindow(self.hwnd) as f32);
                    let r = &*(lp.0 as *const RECT);
                    let _ = SetWindowPos(self.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                WM_SIZE | WM_EXITSIZEMOVE => {}
                _ => return None,
            }
        }
        self.invalidate();
        Some(LRESULT(0))
    }
}

impl Drop for AiWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
