//! Xiaomi Quickball-style edge-docking floating orb for minimized Browser and
//! Web App windows. Shows the site's favicon, auto-tucks halfway off the screen
//! edge at 50% opacity after 2.5s of inactivity, slides out on hover, drags &
//! snaps to left/right edges, clicks to restore, and runs ZERO timers at rest.
use crate::gfx::{Gfx, Image, TextStyle, Weight};
use crate::icons::Icon;
use lumo_core::geom::{lerp, palette, Color, Point, Rect};
use lumo_core::web_apps::QuickballSide;
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::*,
        Graphics::Gdi::{InvalidateRect, MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONEAREST},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const CANVAS_DIP: f32 = 54.0;
const ORB_DIP: f32 = 40.0;
const EDGE_MARGIN_DIP: f32 = 8.0;
const TUCK_INSET_DIP: f32 = 19.0;
const TUCK_DELAY_MS: u32 = 2500;
const ANIM_DURATION_S: f64 = 0.32;
const TIMER_TUCK: usize = 1;
const TIMER_ANIM: usize = 2;
const WM_MOUSELEAVE_: u32 = 0x02A3;

#[derive(Clone, Debug, PartialEq)]
pub enum QuickballAction {
    Restore,
    Close,
    ContextMenu(POINT),
    Moved { side: QuickballSide, y_norm: f32 },
}

pub struct QuickballWindow {
    pub hwnd: HWND,
    gfx: Gfx,
    name: String,
    badge:(u32,u8),
    favicon: Option<Image>,
    accent: Color,
    pub side: QuickballSide,
    pub y_norm: f32,
    tucked: bool,
    tuck_from: f32,
    tuck_to: f32,
    tuck_now: f32,
    anim_start: f64,
    animating: bool,
    hovered: bool,
    dragging: bool,
    press_screen: POINT,
    press_origin: (i32, i32),
    moved_far: bool,
    origin: (i32, i32),
    saver: bool,
    pub pending: Vec<QuickballAction>,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut menu_req = None;
    let res = crate::app::with_app(|app| app.handle_quickball_msg(hwnd, msg, wp, lp, &mut menu_req));
    if let Some(d) = menu_req {
        crate::app::run_deferred_pub(d);
    }
    if let Some(Some(r)) = res {
        return r;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl QuickballWindow {
    pub fn new(
        name: String,
        favicon: Option<Image>,
        accent: Color,
        side: QuickballSide,
        y_norm: f32,
        slot_index: usize,
        saver: bool,
    ) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = w!("Lumo.Quickball");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_HAND)?,
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(windows::core::Error::from_win32());
            }
            let monitor = crate::window::pick_monitor(lumo_core::settings::MonitorChoice::Cursor);
            let scale = monitor.scale();
            let size = (CANVAS_DIP * scale).round() as i32;
            let y_norm = y_norm.clamp(0.05, 0.95);
            let work_h = (monitor.work.bottom - monitor.work.top - size).max(0);
            let stack_offset = (slot_index as f32 * 56.0 * scale).round() as i32;
            let y = (monitor.work.top + (work_h as f32 * y_norm).round() as i32 + stack_offset)
                .clamp(monitor.work.top, (monitor.work.bottom - size).max(monitor.work.top));
            let x = Self::target_x(&monitor.work, size, scale, side, 0.0);

            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                w!(""),
                WS_POPUP,
                x,
                y,
                size,
                size,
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
            let mut qb = Self {
                hwnd,
                gfx,
                name,
                badge:(0,0),
                favicon,
                accent,
                side,
                y_norm,
                tucked: false,
                tuck_from: 0.0,
                tuck_to: 0.0,
                tuck_now: 0.0,
                anim_start: 0.0,
                animating: false,
                hovered: false,
                dragging: false,
                press_screen: POINT::default(),
                press_origin: (x, y),
                moved_far: false,
                origin: (x, y),
                saver,
                pending: Vec::new(),
            };
            qb.paint();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            qb.arm_tuck();
            Ok(qb)
        }
    }

    fn target_x(work: &RECT, win_size: i32, scale: f32, side: QuickballSide, tuck: f32) -> i32 {
        let margin = (EDGE_MARGIN_DIP * scale).round() as i32;
        let hide = (TUCK_INSET_DIP * scale).round() as i32;
        match side {
            QuickballSide::Left => {
                let open_x = work.left + margin - ((CANVAS_DIP - ORB_DIP) * 0.5 * scale).round() as i32;
                let tucked_x = open_x - hide;
                lerp(open_x as f32, tucked_x as f32, tuck).round() as i32
            }
            QuickballSide::Right => {
                let open_x = work.right - win_size - margin + ((CANVAS_DIP - ORB_DIP) * 0.5 * scale).round() as i32;
                let tucked_x = open_x + hide;
                lerp(open_x as f32, tucked_x as f32, tuck).round() as i32
            }
        }
    }

    pub fn set_favicon(&mut self, img: Option<Image>) {
        if self.favicon.as_ref().map(|i|i.id)==img.as_ref().map(|i|i.id){return;}
        self.favicon = img;
        self.paint();
    }

    pub fn badge(&mut self,n:u32,mode:u8){
        if self.badge!=(n,mode){self.badge=(n,mode);self.paint();}
    }

    pub fn set_saver(&mut self, saver: bool) {
        self.saver = saver;
    }

    fn arm_tuck(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TUCK);
            if !self.hovered && !self.dragging && !self.tucked {
                SetTimer(self.hwnd, TIMER_TUCK, TUCK_DELAY_MS, None);
            }
        }
    }

    fn start_tuck_anim(&mut self, to_tucked: bool) {
        self.tucked = to_tucked;
        let target = if to_tucked { 1.0 } else { 0.0 };
        if self.saver {
            self.tuck_now = target;
            self.tuck_from = target;
            self.tuck_to = target;
            self.animating = false;
            self.reposition_for_tuck();
            self.paint();
            return;
        }
        self.tuck_from = self.tuck_now;
        self.tuck_to = target;
        self.anim_start = crate::clock::mono();
        self.animating = true;
        unsafe {
            SetTimer(self.hwnd, TIMER_ANIM, 16, None);
        }
    }

    fn reposition_for_tuck(&mut self) {
        unsafe {
            let Some(m) = crate::window::monitor_info(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST)) else {
                return;
            };
            let s = self.gfx.scale();
            let size = (CANVAS_DIP * s).round() as i32;
            let x = Self::target_x(&m.work, size, s, self.side, self.tuck_now);
            let work_h = (m.work.bottom - m.work.top - size).max(0);
            let y = (m.work.top + (work_h as f32 * self.y_norm).round() as i32)
                .clamp(m.work.top, (m.work.bottom - size).max(m.work.top));
            self.origin = (x, y);
            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, size, size, SWP_NOACTIVATE | SWP_NOSIZE);
        }
    }

    pub fn paint(&mut self) {
        let s = self.gfx.scale();
        let px = (CANVAS_DIP * s).round() as i32;
        if self.gfx.set_surface(px, px).is_err() {
            return;
        }
        let Ok(mut c) = self.gfx.begin(RECT { left: 0, top: 0, right: px, bottom: px }) else {
            return;
        };
        let alpha = lerp(1.0, 0.91, self.tuck_now);
        let center = Point::new(CANVAS_DIP * 0.5, CANVAS_DIP * 0.5);
        let orb_r = ORB_DIP * 0.5;
        let orb_rect = Rect::from_center(center, ORB_DIP, ORB_DIP);

        c.with_alpha(alpha, |c| {
            // Subtle single shadow (lightweight macOS glass feel)
            c.fill_circle(Point::new(center.x, center.y + 1.5), orb_r + 2.5, Color::black(0.16));
            // Clean dark smoked-glass body
            c.fill_circle(center, orb_r, Color::rgba(0.115, 0.12, 0.135, 0.90));
            // Ultra-thin hairline border (no thick blue ring)
            c.stroke_circle(
                center,
                orb_r - 0.4,
                Color::white(if self.hovered { 0.34 } else { 0.16 }),
                0.8,
            );
            // Larger favicon or monogram fallback
            let icon_box = Rect::from_center(center, 28.0, 28.0);
            if let Some(ref img) = self.favicon {
                crate::search::site_icon(c,img,icon_box);
            } else if let Some(ch) = self.name.chars().find(|c| c.is_alphanumeric()) {
                let letter = ch.to_uppercase().to_string();
                c.text(&letter, orb_rect, &TextStyle::new(18.0).weight(Weight::Semibold).center().color(palette::TEXT));
            } else {
                c.icon(Icon::Globe, Rect::from_center(center, 24.0, 24.0), palette::TEXT);
            }
        });

        let (n,mode)=self.badge;
        if n>0 && mode>0 {
            let dx=if self.side==QuickballSide::Right{-12.}else{12.};
            let p=Point::new(center.x+dx,center.y-14.);
            let rad=if mode==1{5.}else{10.};
            c.fill_circle(p,rad+1.4,Color::hex(0x17171B));
            c.fill_circle(p,rad,Color::hex(0xE32848));
            if mode==2{
                let label=if n>99{"99+".to_string()}else{n.to_string()};
                c.text(&label,Rect::from_center(p,21.,20.),&TextStyle::new(if n>99{9.}else{11.}).weight(Weight::Semibold).color(Color::white(1.)).center());
            }
        }
        drop(c);
        let _ = self.gfx.end();
        let _ = self.gfx.present(self.origin.0, self.origin.1);
    }

    pub fn message(&mut self, msg: u32, wp: WPARAM, _lp: LPARAM) -> Option<LRESULT> {
        unsafe {
            match msg {
                WM_ERASEBKGND => return Some(LRESULT(1)),
                WM_TIMER if wp.0 == TIMER_TUCK => {
                    let _ = KillTimer(self.hwnd, TIMER_TUCK);
                    if !self.hovered && !self.dragging {
                        self.start_tuck_anim(true);
                    }
                    return Some(LRESULT(0));
                }
                WM_TIMER if wp.0 == TIMER_ANIM => {
                    let t = ((crate::clock::mono() - self.anim_start) / ANIM_DURATION_S).clamp(0.0, 1.0) as f32;
                    let e=t*t*t*(t*(6.*t-15.)+10.);
                    self.tuck_now = lerp(self.tuck_from, self.tuck_to, e);
                    self.reposition_for_tuck();
                    self.paint();
                    if t >= 1.0 {
                        self.animating = false;
                        let _ = KillTimer(self.hwnd, TIMER_ANIM);
                    }
                    return Some(LRESULT(0));
                }
                WM_MOUSEMOVE => {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    if self.dragging {
                        let dx = pt.x - self.press_screen.x;
                        let dy = pt.y - self.press_screen.y;
                        let s = self.gfx.scale();
                        if (dx as f32).hypot(dy as f32) >= 5.0 * s {
                            self.moved_far = true;
                        }
                        if self.moved_far {
                            let nx = self.press_origin.0 + dx;
                            let ny = self.press_origin.1 + dy;
                            self.origin = (nx, ny);
                            let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, nx, ny, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE);
                        }
                        return Some(LRESULT(0));
                    }
                    if !self.hovered {
                        self.hovered = true;
                        let _ = KillTimer(self.hwnd, TIMER_TUCK);
                        if self.tucked || self.tuck_now > 0.01 {
                            self.start_tuck_anim(false);
                        } else {
                            self.paint();
                        }
                    }
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut track);
                    return Some(LRESULT(0));
                }
                WM_MOUSELEAVE_ => {
                    if self.hovered {
                        self.hovered = false;
                        self.paint();
                        self.arm_tuck();
                    }
                    return Some(LRESULT(0));
                }
                WM_LBUTTONDOWN => {
                    let _ = KillTimer(self.hwnd, TIMER_TUCK);
                    let _ = GetCursorPos(&mut self.press_screen);
                    self.press_origin = self.origin;
                    self.dragging = true;
                    self.moved_far = false;
                    SetCapture(self.hwnd);
                    return Some(LRESULT(0));
                }
                WM_LBUTTONUP => {
                    if self.dragging {
                        self.dragging = false;
                        let _ = ReleaseCapture();
                        if self.moved_far {
                            let mut cur = POINT::default();
                            let _ = GetCursorPos(&mut cur);
                            if let Some(m) = crate::window::monitor_info(MonitorFromPoint(cur, MONITOR_DEFAULTTONEAREST)) {
                                let mid_x = (m.work.left + m.work.right) / 2;
                                self.side = if cur.x < mid_x { QuickballSide::Left } else { QuickballSide::Right };
                                let size = (CANVAS_DIP * self.gfx.scale()).round() as i32;
                                let work_h = (m.work.bottom - m.work.top - size).max(1) as f32;
                                self.y_norm = ((self.origin.1 - m.work.top) as f32 / work_h).clamp(0.05, 0.95);
                                self.tucked = false;
                                self.tuck_now = 0.0;
                                self.reposition_for_tuck();
                                self.paint();
                                self.pending.push(QuickballAction::Moved { side: self.side, y_norm: self.y_norm });
                            }
                            self.arm_tuck();
                        } else {
                            self.pending.push(QuickballAction::Restore);
                        }
                    }
                    return Some(LRESULT(0));
                }
                WM_RBUTTONUP => {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    self.pending.push(QuickballAction::ContextMenu(pt));
                    return Some(LRESULT(0));
                }
                WM_PAINT => {
                    let _ = windows::Win32::Graphics::Gdi::ValidateRect(self.hwnd, None);
                    self.paint();
                    return Some(LRESULT(0));
                }
                WM_CAPTURECHANGED => {
                    self.dragging = false;
                    return Some(LRESULT(0));
                }
                WM_DPICHANGED => {
                    let _ = InvalidateRect(self.hwnd, None, false);
                    return Some(LRESULT(0));
                }
                _ => None,
            }
        }
    }
}

impl Drop for QuickballWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TUCK);
            let _ = KillTimer(self.hwnd, TIMER_ANIM);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
