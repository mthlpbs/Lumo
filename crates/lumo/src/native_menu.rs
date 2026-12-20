//! Sleek on-demand Direct2D popup context menu matching Lumo's dark glass
//! visual language, Outfit typography, and vector icons.
//! Created only when opened, runs a clean modal message loop, and is destroyed
//! immediately on dismissal (zero idle window, timer or CPU cost).
use crate::{
    gfx::{Gfx, TextStyle, Weight},
    icons::Icon,
};
use lumo_core::geom::{palette, Color, Point, Rect};
use std::cell::RefCell;
use windows::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::{InvalidateRect, MonitorFromPoint, MONITOR_DEFAULTTONEAREST},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const PAD_X: f32 = 6.0;
const PAD_Y: f32 = 6.0;
const ROW_H: f32 = 32.0;
const SEP_H: f32 = 9.0;
const RADIUS: f32 = 12.0;
const ROW_RADIUS: f32 = 8.0;
const MIN_W: f32 = 204.0;
const MAX_W: f32 = 264.0;
const SHADOW_PAD: f32 = 6.0;
const WM_MOUSELEAVE_: u32 = 0x02A3;

pub struct Item {
    pub id: u32,
    pub label: String,
    pub icon: Icon,
    pub enabled: bool,
    pub separator: bool,
    pub primary: bool,
    pub destructive: bool,
}

impl Item {
    pub fn new(id: u32, label: &str, icon: Icon) -> Self {
        Self {
            id,
            label: label.into(),
            icon,
            enabled: true,
            separator: false,
            primary: false,
            destructive: false,
        }
    }

    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.enabled = !disabled;
        self
    }

    pub fn separator() -> Self {
        Self {
            id: 0,
            label: String::new(),
            icon: Icon::Circle,
            enabled: false,
            separator: true,
            primary: false,
            destructive: false,
        }
    }
}

struct PopupState {
    hwnd: HWND,
    gfx: Gfx,
    items: Vec<Item>,
    rows: Vec<(usize, Rect)>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    chosen: Option<u32>,
    done: bool,
    width: f32,
    height: f32,
    accent: Color,
    origin: (i32, i32),
}

thread_local! {
    static POPUP: RefCell<Option<PopupState>> = const { RefCell::new(None) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCCALCSIZE => return LRESULT(0),
        WM_NCACTIVATE => return LRESULT(1),
        WM_ACTIVATE => {
            if (wp.0 & 0xffff) as u32 == WA_INACTIVE {
                POPUP.with(|cell| {
                    if let Some(p) = cell.borrow_mut().as_mut() {
                        if p.hwnd == hwnd {
                            p.done = true;
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let mut repaint = false;
            POPUP.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    if p.hwnd != hwnd {
                        return;
                    }
                    let s = p.gfx.scale();
                    let pt = Point::new(lp.0 as i16 as f32 / s, (lp.0 >> 16) as i16 as f32 / s);
                    let next = p.rows.iter().find(|(_, r)| r.contains(pt)).and_then(|(idx, _)| p.items[*idx].enabled.then_some(*idx));
                    if next != p.hovered {
                        p.hovered = next;
                        repaint = true;
                    }
                }
            });
            if repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                ..Default::default()
            };
            let _ = TrackMouseEvent(&mut track);
            return LRESULT(0);
        }
        WM_MOUSELEAVE_ => {
            POPUP.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    if p.hwnd == hwnd && p.hovered.take().is_some() {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            POPUP.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    if p.hwnd != hwnd {
                        return;
                    }
                    let s = p.gfx.scale();
                    let pt = Point::new(lp.0 as i16 as f32 / s, (lp.0 >> 16) as i16 as f32 / s);
                    let inside = Rect::new(SHADOW_PAD, SHADOW_PAD, p.width, p.height).contains(pt);
                    if !inside {
                        p.done = true;
                        return;
                    }
                    p.pressed = p.rows.iter().find(|(_, r)| r.contains(pt)).and_then(|(idx, _)| p.items[*idx].enabled.then_some(*idx));
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            POPUP.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    if p.hwnd != hwnd {
                        return;
                    }
                    let s = p.gfx.scale();
                    let pt = Point::new(lp.0 as i16 as f32 / s, (lp.0 >> 16) as i16 as f32 / s);
                    let hit = p.rows.iter().find(|(_, r)| r.contains(pt)).and_then(|(idx, _)| p.items[*idx].enabled.then_some(*idx));
                    if let (Some(pressed), Some(hit)) = (p.pressed.take(), hit) {
                        if pressed == hit {
                            p.chosen = Some(p.items[hit].id);
                            p.done = true;
                        }
                    } else {
                        p.pressed = None;
                    }
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            return LRESULT(0);
        }
        WM_RBUTTONDOWN | WM_RBUTTONUP => {
            POPUP.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    if p.hwnd == hwnd {
                        let s = p.gfx.scale();
                        let pt = Point::new(lp.0 as i16 as f32 / s, (lp.0 >> 16) as i16 as f32 / s);
                        if !Rect::new(SHADOW_PAD, SHADOW_PAD, p.width, p.height).contains(pt) {
                            p.done = true;
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let mut repaint = false;
            POPUP.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    if p.hwnd != hwnd {
                        return;
                    }
                    let enabled: Vec<usize> = p.items.iter().enumerate().filter(|(_, it)| !it.separator && it.enabled).map(|(i, _)| i).collect();
                    match VIRTUAL_KEY(wp.0 as u16) {
                        VK_ESCAPE => p.done = true,
                        VK_DOWN if !enabled.is_empty() => {
                            let next = match p.hovered.and_then(|h| enabled.iter().position(|&i| i == h)) {
                                Some(pos) => enabled[(pos + 1) % enabled.len()],
                                None => enabled[0],
                            };
                            p.hovered = Some(next);
                            repaint = true;
                        }
                        VK_UP if !enabled.is_empty() => {
                            let next = match p.hovered.and_then(|h| enabled.iter().position(|&i| i == h)) {
                                Some(pos) => enabled[(pos + enabled.len() - 1) % enabled.len()],
                                None => *enabled.last().unwrap(),
                            };
                            p.hovered = Some(next);
                            repaint = true;
                        }
                        VK_RETURN | VK_SPACE => {
                            if let Some(idx) = p.hovered {
                                if p.items[idx].enabled && !p.items[idx].separator {
                                    p.chosen = Some(p.items[idx].id);
                                    p.done = true;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            });
            if repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_SETCURSOR if lp.0 as u16 as u32 == HTCLIENT => {
            let over = POPUP.with(|cell| cell.borrow().as_ref().is_some_and(|p| p.hwnd == hwnd && p.hovered.is_some()));
            SetCursor(LoadCursorW(None, if over { IDC_HAND } else { IDC_ARROW }).unwrap_or_default());
            return LRESULT(1);
        }
        WM_PAINT => {
            let _ = windows::Win32::Graphics::Gdi::ValidateRect(hwnd, None);
            POPUP.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    if p.hwnd == hwnd {
                        paint(p);
                    }
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn paint(p: &mut PopupState) {
    let s = p.gfx.scale();
    let total_w = ((p.width + SHADOW_PAD * 2.0) * s).round() as i32;
    let total_h = ((p.height + SHADOW_PAD * 2.0) * s).round() as i32;
    if p.gfx.set_surface(total_w, total_h).is_err() {
        return;
    }
    let Ok(mut c) = p.gfx.begin(RECT { left: 0, top: 0, right: total_w, bottom: total_h }) else {
        return;
    };
    let card = Rect::new(SHADOW_PAD, SHADOW_PAD, p.width, p.height);
    // Soft ambient shadow layers
    for (expand, alpha) in [(4.0, 0.14), (2.5, 0.22), (1.0, 0.30)] {
        c.fill_rrect(Rect::new(card.x - expand, card.y - expand + 2.0, card.w + expand * 2.0, card.h + expand * 2.0), RADIUS + expand, Color::black(alpha));
    }
    // Dark glass card background + crisp subtle rim
    c.fill_rrect(card, RADIUS, Color::rgba(0.105, 0.105, 0.12, 0.985));
    c.stroke_rrect(card.inset(0.5, 0.5), RADIUS, Color::white(0.13), 1.0);

    for (idx, row) in &p.rows {
        let item = &p.items[*idx];
        if item.separator {
            let y = row.center().y;
            c.line(Point::new(row.x + 10.0, y), Point::new(row.right() - 10.0, y), Color::white(0.08), 1.0);
            continue;
        }
        let hovered = p.hovered == Some(*idx) && item.enabled;
        let pressed = p.pressed == Some(*idx) && item.enabled;
        if hovered || pressed {
            let bg = if item.destructive {
                palette::RED.mul_alpha(if pressed { 0.22 } else { 0.14 })
            } else {
                Color::white(if pressed { 0.14 } else { 0.085 })
            };
            c.fill_rrect(*row, ROW_RADIUS, bg);
        }
        let icon_color = if !item.enabled {
            palette::TEXT_FAINT.mul_alpha(0.5)
        } else if item.destructive {
            palette::RED
        } else if item.primary {
            p.accent
        } else if hovered {
            palette::TEXT
        } else {
            palette::TEXT_DIM
        };
        let text_color = if !item.enabled {
            palette::TEXT_FAINT.mul_alpha(0.6)
        } else if item.destructive {
            palette::RED
        } else {
            palette::TEXT
        };
        let icon_r = Rect::new(row.x + 10.0, row.center().y - 7.5, 15.0, 15.0);
        c.icon(item.icon, icon_r, icon_color);
        let style = TextStyle::body()
            .weight(if item.primary { Weight::Semibold } else { Weight::Medium })
            .color(text_color);
        c.text(&item.label, Rect::new(row.x + 34.0, row.y, row.w - 44.0, row.h), &style);
    }
    drop(c);
    let _ = p.gfx.end();
    let _ = p.gfx.present(p.origin.0, p.origin.1);
}

/// Forwarder kept for compatibility with callers routing Win32 messages.
pub fn message(_msg: u32, _wp: WPARAM, _lp: LPARAM) -> Option<LRESULT> {
    None
}

pub struct Menu {
    items: Vec<Item>,
    accent: Color,
}

impl Menu {
    pub fn new(_owner: HWND, items: Vec<Item>) -> windows::core::Result<Self> {
        Ok(Self {
            items,
            accent: crate::services::system_accent().unwrap_or(palette::BLUE),
        })
    }

    pub fn with_accent(mut self, accent: Color) -> Self {
        self.accent = accent;
        self
    }

    pub fn show(self, owner: HWND, at: POINT) -> u32 {
        if self.items.is_empty() {
            return 0;
        }
        unsafe {
            let Ok(instance) = GetModuleHandleW(None) else { return 0; };
            let class = w!("Lumo.ContextMenu");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassExW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return 0;
            }
            let monitor = crate::window::monitor_info(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST))
                .unwrap_or_else(|| crate::window::pick_monitor(lumo_core::settings::MonitorChoice::Primary));
            let scale = monitor.scale();

            let max_chars = self.items.iter().filter(|i| !i.separator).map(|i| i.label.chars().count()).max().unwrap_or(10);
            let width = ((max_chars as f32 * 7.1 + 56.0).clamp(MIN_W, MAX_W)).round();
            let content_h: f32 = self.items.iter().map(|i| if i.separator { SEP_H } else { ROW_H }).sum();
            let height = content_h + PAD_Y * 2.0;

            let total_w = ((width + SHADOW_PAD * 2.0) * scale).round() as i32;
            let total_h = ((height + SHADOW_PAD * 2.0) * scale).round() as i32;
            let pad_px = (SHADOW_PAD * scale).round() as i32;

            let x = (at.x - pad_px)
                .clamp(monitor.work.left, (monitor.work.right - total_w).max(monitor.work.left));
            let mut y = at.y - pad_px;
            if y + total_h > monitor.work.bottom {
                y = (at.y + pad_px - total_h).max(monitor.work.top);
            }

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class,
                w!(""),
                WS_POPUP,
                x,
                y,
                total_w,
                total_h,
                owner,
                None,
                instance,
                None,
            ) else {
                return 0;
            };
            let Ok(gfx) = Gfx::static_window(scale * 96.0, hwnd) else {
                let _ = DestroyWindow(hwnd);
                return 0;
            };

            let mut rows = Vec::with_capacity(self.items.len());
            let mut ry = SHADOW_PAD + PAD_Y;
            for (idx, item) in self.items.iter().enumerate() {
                let h = if item.separator { SEP_H } else { ROW_H };
                rows.push((idx, Rect::new(SHADOW_PAD + PAD_X, ry, width - PAD_X * 2.0, h)));
                ry += h;
            }

            POPUP.with(|cell| {
                *cell.borrow_mut() = Some(PopupState {
                    hwnd,
                    gfx,
                    items: self.items,
                    rows,
                    hovered: None,
                    pressed: None,
                    chosen: None,
                    done: false,
                    width,
                    height,
                    accent: self.accent,
                    origin: (x, y),
                });
            });

            POPUP.with(|cell| {
                if let Some(p) = cell.borrow_mut().as_mut() {
                    paint(p);
                }
            });
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);

            let mut msg = MSG::default();
            loop {
                let done = POPUP.with(|cell| cell.borrow().as_ref().is_none_or(|p| p.done));
                if done {
                    break;
                }
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    PostQuitMessage(msg.wParam.0 as i32);
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let chosen = POPUP.with(|cell| cell.borrow_mut().take().and_then(|p| p.chosen)).unwrap_or(0);
            let _ = DestroyWindow(hwnd);
            if !owner.is_invalid() && IsWindow(owner).as_bool() {
                let _ = SetForegroundWindow(owner);
            }
            chosen
        }
    }
}
