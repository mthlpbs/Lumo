//! On-demand Settings window. All painting follows Windows/input messages;
//! one delayed tooltip wake is armed only while a model is hovered.
//! No idle worker, repeating timer or network request is owned by this window.
use crate::commands::Command;
use crate::gfx::{Gfx, TextStyle, Weight};
use crate::icons::Icon;
use crate::pages::settings::{draw_switch, picker};
use crate::pill::status;
use crate::state::AppState;
use crate::ui::{wid, wid_n, Hit, Input, MouseButton, PillStyle, Ui};
use lumo_core::geom::{palette, Color, Point, Rect};
use lumo_core::settings::{Effect, IdleStyle, MonitorChoice, Style, Theme};
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{InvalidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WIDTH: f32 = 860.0;
const HEIGHT: f32 = 650.0;
const SIDE: f32 = 226.0;
const BG: Color = Color::rgba(0.115, 0.115, 0.12, 1.0);
const SIDEBAR: Color = Color::rgba(0.075, 0.075, 0.08, 1.0);
const CARD: Color = Color::rgba(0.155, 0.155, 0.165, 1.0);
const GREEN: Color = Color::rgba(0.16, 0.77, 0.36, 1.0);
const WM_MOUSELEAVE_: u32 = 0x02a3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    General,
    Display,
    Appearance,
    Music,
    Focus,
    Eyes,
    AiUsage,
    Notifications,
    Shortcuts,
    About,
}

impl Section {
    pub(crate) const ALL: [Self; 10] = [Self::General, Self::Display, Self::Appearance, Self::Music, Self::Focus, Self::Eyes, Self::AiUsage, Self::Notifications, Self::Shortcuts, Self::About];
    pub(crate) fn key(self)->&'static str {match self{Self::General=>"general",Self::Display=>"display",Self::Appearance=>"appearance",Self::Music=>"music",Self::Focus=>"focus",Self::Eyes=>"eyes",Self::AiUsage=>"ai_usage",Self::Notifications=>"notifications",Self::Shortcuts=>"shortcuts",Self::About=>"about"}}
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Shortcuts => "Shortcut guide",
            Self::General => "General", Self::Display => "Display", Self::Appearance => "Appearance",
            Self::Music => "Music & lyrics", Self::Focus => "Focus", Self::Eyes=>"Eye protector", Self::AiUsage=>"AI usage", Self::Notifications => "Notifications", Self::About => "About",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Shortcuts => "Keyboard, touchpad and mouse controls at a glance.",
            Self::General => "Make Lumo fit your everyday routine.",
            Self::Display => "Choose where the island appears and when it stays visible.",
            Self::Appearance => "Give your island a look that feels like you.",
            Self::Music => "Choose how music and lyrics appear on your island.",
            Self::Eyes=>"Rest reminders pause after one idle minute and reset after five.",
            Self::AiUsage=>"Plan limits, pre-runout warnings and reset notices for your AI tools.",
            Self::Focus => "Set a comfortable rhythm for focused work and breaks.",
            Self::Notifications => "Choose which updates appear on your island.",
            Self::About => "Lumo, a little space for your day.",
        }
    }
    fn icon(self) -> Icon {
        match self {
            Self::Shortcuts => Icon::App,
            Self::General => Icon::Gear, Self::Display => Icon::App, Self::Appearance => Icon::Moon,
            Self::Music => Icon::Music, Self::Focus => Icon::Timer, Self::Eyes=>Icon::Eye, Self::AiUsage=>Icon::Sparkles, Self::Notifications => Icon::Volume, Self::About => Icon::Circle,
        }
    }
    fn color(self) -> Color {
        match self {
            Self::Shortcuts => Color::rgba(0.42,0.62,0.92,1.0),
            Self::General | Self::About => Color::rgba(0.52, 0.53, 0.56, 1.0),
            Self::Display => Color::rgba(0.39, 0.35, 0.9, 1.0), Self::Appearance => Color::rgba(0.62, 0.38, 0.82, 1.0),
            Self::Music => Color::rgba(0.94, 0.22, 0.4, 1.0), Self::Eyes=>Color::hex(0x199B83), Self::AiUsage=>Color::hex(0x5E5CE6), Self::Focus => Color::rgba(0.96, 0.49, 0.18, 1.0),
            Self::Notifications => Color::rgba(0.16, 0.65, 0.82, 1.0),
        }
    }
}

pub struct SettingsWindow {
    pub hwnd: HWND,
    gfx: Gfx,
    input: Input,
    hits: Vec<Hit>,
    section: Section,
    keyboard_focus: Option<u64>,
    horizontal_pager: lumo_core::navigation::WheelPager,
    scroll: f32,
    max_scroll: f32,
    scroll_section: Section,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(Some(r)) = crate::app::with_app(|app| app.handle_settings(hwnd, msg, wp, lp)) {
        return r;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

impl SettingsWindow {
    pub fn new(anchor: HWND) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = w!("Lumo.Settings");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc), hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hIcon: LoadIconW(instance, windows::core::PCWSTR(1 as _)).unwrap_or_default(),
                lpszClassName: class, ..Default::default()
            };
            // The class stays registered after closing, so reopening is cheap.
            if RegisterClassExW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(windows::core::Error::from_win32());
            }
            let monitor = crate::window::pick_monitor(MonitorChoice::Cursor);
            // Keep every category reachable on small screens and high scaling.
            let scale = (monitor.dpi as f32 / 96.0)
                .min((monitor.work.right - monitor.work.left - 24) as f32 / WIDTH)
                .min((monitor.work.bottom - monitor.work.top - 24) as f32 / HEIGHT);
            let width = (WIDTH * scale).round() as i32;
            let height = (HEIGHT * scale).round() as i32;
            let mut rect = RECT::default();
            let _ = GetWindowRect(anchor, &mut rect);
            let x = (rect.left + (rect.right - rect.left - width) / 2)
                .clamp(monitor.work.left, (monitor.work.right - width).max(monitor.work.left));
            // Keep the Settings window below the resting island band so it never opens over the island.
            let top_clear = (56.0 * scale).round() as i32;
            let centered_y = monitor.work.top + ((monitor.work.bottom - monitor.work.top - height) / 2).max(0);
            let y = centered_y
                .max(monitor.work.top + top_clear)
                .min((monitor.work.bottom - height).max(monitor.work.top));
            let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, class, w!("Lumo Settings"),
                WS_POPUP | WS_SYSMENU, x, y, width, height, None, None, instance, None)?;
            let gfx = match Gfx::static_window(scale * 96.0, hwnd) {
                Ok(gfx) => gfx,
                Err(e) => { let _ = DestroyWindow(hwnd); return Err(e); }
            };
            Ok(Self { hwnd, gfx, input: Input::default(), hits: Vec::new(), section: Section::General, keyboard_focus: None, horizontal_pager: Default::default(), scroll: 0.0, max_scroll: 0.0, scroll_section: Section::General })
        }
    }

    pub fn eyes_open(&self)->bool { self.section==Section::Eyes && unsafe{IsWindowVisible(self.hwnd)}.as_bool() }
    pub fn show_section(&mut self,key:&str){
        self.section=Section::ALL.into_iter().find(|s|s.key()==key).unwrap_or(Section::General);
        self.scroll=0.0;self.show();
    }
    pub fn show_about(&mut self) { self.section = Section::About; self.scroll = 0.0; self.show(); }

    pub fn show(&mut self) {
        // Never make Settings topmost: the Dynamic Island always stays above it.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_RESTORE);
            let _ = SetWindowPos(self.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.invalidate();
    }

    pub fn invalidate(&self) {
        unsafe {
            if IsWindowVisible(self.hwnd).as_bool() && !IsIconic(self.hwnd).as_bool() {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    /// Capture the same native window used by the tray and island gear.
    pub fn selftest_capture(&mut self, st: &mut AppState, section: Section) -> Result<(i32, i32, Vec<u8>, (i32, i32), f32)> {
        self.section = section;
        let mut bounds = RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut bounds)?; }
        let (w, h) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        self.gfx.request_capture(RECT { left: 0, top: 0, right: w, bottom: h });
        self.draw(st)?;
        Ok((w, h, self.gfx.take_capture(), (bounds.left, bounds.top), self.gfx.scale()))
    }

    pub fn dismiss_model_picker(&mut self){self.input.focused=None;self.keyboard_focus=None;self.invalidate();}
    pub fn draw(&mut self, st: &mut AppState) -> Result<()> {
        self.input.begin_frame();
        let mut bounds = RECT::default();
        unsafe { GetWindowRect(self.hwnd, &mut bounds)?; }
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        self.gfx.set_surface(width, height)?;
        let scale = self.gfx.scale();
        let area = Rect::new(0.0, 0.0, width as f32 / scale, height as f32 / scale);
        self.hits.clear();
        let mut c = self.gfx.begin(RECT { left: 0, top: 0, right: width, bottom: height })?;
        let mut ui = Ui::new(&mut c, &mut self.input, &mut self.hits, st.now);
        ui.c.fill_rrect(area.inset(1.0, 1.0), 16.0, BG);
        ui.c.clip(Rect::new(1.0, 1.0, SIDE, area.h - 2.0));
        ui.c.fill_rrect(area.inset(1.0, 1.0), 16.0, SIDEBAR);
        ui.c.unclip();
        ui.c.stroke_rrect(area.inset(1.0, 1.0), 16.0, Color::white(0.10), 1.0);
        ui.c.text("Lumo", Rect::new(24.0, 16.0, SIDE - 40.0, 24.0), &TextStyle::headline());
        ui.c.text("Settings", Rect::new(24.0, 40.0, SIDE - 40.0, 18.0), &TextStyle::footnote().color(palette::TEXT_DIM));
        for (i, section) in Section::ALL.iter().copied().enumerate() {
            let y = if section == Section::About { area.h - 62.0 } else { 82.0 + i as f32 * 46.0 };
            let row = Rect::new(12.0, y, SIDE - 24.0, 40.0);
            let response = ui.button(wid_n("preferences.section", i as u64), row);
            if response.clicked { self.section = section; st.update.sheet = false; }
            if self.section == section || response.hovered {
                ui.c.fill_rrect(row, 10.0, Color::white(if self.section == section { 0.09 } else { 0.04 }));
            }
            let icon = Rect::new(row.x + 10.0, row.y + 7.0, 26.0, 26.0);
            ui.c.fill_rrect(icon, 7.0, section.color());
            ui.c.icon(section.icon(), icon.inset(5.0, 5.0), palette::TEXT);
            ui.c.text(section.title(), Rect::new(row.x + 48.0, row.y, row.w - 54.0, row.h),
                &TextStyle::body().color(if self.section == section { palette::TEXT } else { palette::TEXT_DIM }));
        }
        let close = Rect::new(area.w - 48.0, 9.0, 38.0, 32.0);
        if ui.icon_button(wid("preferences.close"), close, Icon::Close, palette::TEXT_DIM, 15.0).clicked {
            unsafe { let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)); }
        }
        let content = Rect::new(SIDE + 28.0, 66.0, area.w - SIDE - 56.0, area.h - 90.0);
        ui.c.text(self.section.title(), Rect::new(content.x, content.y, content.w, 32.0), &TextStyle::new(25.0).weight(Weight::Semibold));
        ui.c.text(self.section.description(), Rect::new(content.x, content.y + 38.0, content.w, 22.0), &TextStyle::footnote().color(palette::TEXT_DIM));
        if self.scroll_section!=self.section {self.scroll=0.0;self.max_scroll=0.0;self.scroll_section=self.section;self.keyboard_focus=None;}
        let body=Rect::new(content.x,content.y+82.0,content.w,content.h-82.0);
        let fixed_hits=ui.hits.len();
        ui.c.clip(body);
        let bottom=draw_section(&mut ui,st,self.section,body.offset(0.0,-self.scroll));
        ui.c.unclip();
        self.max_scroll=(bottom+self.scroll-body.bottom()).max(0.0);
        self.scroll=self.scroll.clamp(0.0,self.max_scroll);
        let mut index=0;
        ui.hits.retain_mut(|hit| {
            index+=1;if index<=fixed_hits {return true;}
            let end=hit.rect.bottom().min(body.bottom());
            hit.rect.y=hit.rect.y.max(body.y);hit.rect.h=(end-hit.rect.y).max(0.0);hit.rect.h>1.0
        });
        if self.max_scroll>0.0 {
            let h=(body.h*body.h/(body.h+self.max_scroll)).max(28.0);
            let response=ui.button(wid("preferences.scrollbar"),Rect::new(body.right()+4.0,body.y,13.0,body.h));
            if response.pressed {
                if let Some(mouse)=ui.input.mouse {
                    self.scroll=((mouse.y-body.y-h/2.0)/(body.h-h)*self.max_scroll).clamp(0.0,self.max_scroll);
                    self.keyboard_focus=None;
                }
            }
            let y=body.y+(body.h-h)*self.scroll/self.max_scroll;
            ui.c.fill_rrect(Rect::new(body.right()+9.0,y,3.0,h),1.5,Color::white(0.28));
        }
        if let Some(hit) = self.keyboard_focus.and_then(|id| ui.hits.iter().find(|hit| hit.id == id)) {
            ui.c.stroke_rrect(hit.rect.inset(2.0, 2.0), 7.0, Color::white(0.7), 1.0);
        }
        unsafe {let _=KillTimer(self.hwnd,71);if !st.power.saver&&GetForegroundWindow()==self.hwnd{if let Some(t)=ui.input.caret_wake{SetTimer(self.hwnd,71,((t-st.now)*1000.0).ceil().max(10.0)as u32,None);}}}
        let repaint=ui.repaint_requested();
        self.input.end_frame();
        self.gfx.end()?;
        self.gfx.present(bounds.left, bounds.top)?;
        if repaint{self.invalidate();}
        Ok(())
    }

    pub fn message(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        unsafe {
            match msg {
                WM_TIMER if wp.0==71 => {let _=KillTimer(self.hwnd,71);}
                WM_ACTIVATE => {
                    return None;
                }
                WM_ERASEBKGND => return Some(LRESULT(1)),
                WM_NCHITTEST => {
                    let mut p = POINT { x: lp.0 as i16 as i32, y: (lp.0 >> 16) as i16 as i32 };
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut p);
                    let s = self.gfx.scale();
                    let mut r = RECT::default();
                    let _ = GetClientRect(self.hwnd, &mut r);
                    if (p.y as f32) < 60.0 * s && (p.x as f32) < r.right as f32 - 56.0 * s {
                        return Some(LRESULT(HTCAPTION as isize));
                    }
                    return Some(LRESULT(HTCLIENT as isize));
                }
                WM_MOUSEWHEEL => {
                    let delta=(wp.0>>16) as u16 as i16;
                    let mut p=POINT{x:lp.0 as i16 as i32,y:(lp.0>>16) as i16 as i32};let _=windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd,&mut p);let p=Point::new(p.x as f32/self.gfx.scale(),p.y as f32/self.gfx.scale());self.input.mouse=Some(p);
                    self.scroll=(self.scroll-f32::from(delta)/120.0*48.0).clamp(0.0,self.max_scroll);
                    self.keyboard_focus=None;
                }
                WM_MOUSEHWHEEL => {
                    let delta = (wp.0 >> 16) as u16 as i16;
                    if let Some(forward) = self.horizontal_pager.feed(delta, crate::clock::mono()) {
                        let sections = Section::ALL;
                        let current = sections.iter().position(|s| *s == self.section).unwrap_or(0);
                        let next = if forward { (current + 1).min(sections.len() - 1) }
                            else { current.saturating_sub(1) };
                        self.section = sections[next];
                        self.keyboard_focus = None;
                    }
                }
                WM_DPICHANGED => {
                    let r = &*(lp.0 as *const RECT);
                    let monitor = crate::window::pick_monitor(MonitorChoice::Cursor);
                    let scale = (GetDpiForWindow(self.hwnd) as f32 / 96.0)
                        .min((monitor.work.right - monitor.work.left - 24) as f32 / WIDTH)
                        .min((monitor.work.bottom - monitor.work.top - 24) as f32 / HEIGHT);
                    self.gfx.set_dpi(scale * 96.0);
                    let width = (WIDTH * scale).round() as i32;
                    let height = (HEIGHT * scale).round() as i32;
                    let x = r.left.clamp(monitor.work.left, (monitor.work.right - width).max(monitor.work.left));
                    let y = r.top.clamp(monitor.work.top, (monitor.work.bottom - height).max(monitor.work.top));
                    let _ = SetWindowPos(self.hwnd, None, x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    let s = self.gfx.scale();
                    let p = Point::new(lp.0 as i16 as f32 / s, (lp.0 >> 16) as i16 as f32 / s);
                    self.input.mouse = Some(p);
                    if msg == WM_LBUTTONDOWN {
                        self.input.just_pressed=true;
                        self.input.press_pos=Some(p);
                        self.keyboard_focus = None;
                        self.input.down = true;
                        self.input.pressed_id = self.hits.iter().rev().find(|h| h.rect.contains(p)).map(|h| h.id);
                        if self.input.pressed_id!=self.input.focused{self.input.focused=None;}
                        SetCapture(self.hwnd);
                    } else if msg == WM_LBUTTONUP {
                        let id = self.hits.iter().rev().find(|h| h.rect.contains(p)).map(|h| h.id);
                        if id == self.input.pressed_id { self.input.clicked = id.map(|id| (id, MouseButton::Left)); }
                        self.input.down = false;
                        self.input.pressed_id = None;
                        let _ = ReleaseCapture();
                    }
                    let mut track = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, ..Default::default() };
                    let _ = TrackMouseEvent(&mut track);
                }
                WM_MOUSELEAVE_ | WM_CAPTURECHANGED => {
                    self.input.mouse = None;
                    self.input.down = false;
                    self.input.pressed_id = None;
                }
                WM_CHAR => {
                    if self.input.focused.is_some() {crate::ui::push_char(&mut self.input,wp.0 as u32);}
                }
                WM_KEYDOWN if self.input.focused.is_some() => {crate::ui::text_key(&mut self.input,self.hwnd,wp);}
                WM_KEYDOWN => {
                    match VIRTUAL_KEY(wp.0 as u16) {
                        VK_PRIOR => {self.scroll=(self.scroll-360.0).max(0.0);self.keyboard_focus=None;}
                        VK_NEXT => {self.scroll=(self.scroll+360.0).min(self.max_scroll);self.keyboard_focus=None;}
                        VK_HOME => {self.scroll=0.0;self.keyboard_focus=None;}
                        VK_END => {self.scroll=self.max_scroll;self.keyboard_focus=None;}
                        VK_ESCAPE => { let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)); }
                        VK_TAB if !self.hits.is_empty() => {
                            let backwards = GetKeyState(VK_SHIFT.0 as i32) < 0;
                            let next = match self.keyboard_focus.and_then(|id| self.hits.iter().position(|h| h.id == id)) {
                                Some(i) if backwards => (i + self.hits.len() - 1) % self.hits.len(),
                                Some(i) => (i + 1) % self.hits.len(),
                                None if backwards => self.hits.len() - 1,
                                None => 0,
                            };
                            self.keyboard_focus = Some(self.hits[next].id);
                        }
                        VK_RETURN | VK_SPACE => self.input.clicked = self.keyboard_focus.map(|id| (id, MouseButton::Left)),
                        _ => return None,
                    }
                }
                WM_SIZE | WM_SHOWWINDOW => {}
                _ => return None,
            }
        }
        self.invalidate();
        Some(LRESULT(0))
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.hwnd); } }
}

/// Shared row geometry keeps labels, descriptions and trailing controls aligned.
struct Form { x: f32, y: f32, w: f32 }
impl Form {
    fn new(area: Rect) -> Self { Self { x: area.x, y: area.y, w: area.w } }
    fn group(&mut self, ui: &mut Ui, title: &str, rows: usize) {
        ui.c.text(title, Rect::new(self.x + 4.0, self.y, self.w, 20.0), &TextStyle::footnote().color(palette::TEXT_DIM));
        self.y += 26.0;
        ui.c.fill_rrect(Rect::new(self.x, self.y, self.w, rows as f32 * 62.0), 13.0, CARD);
    }
    fn row(&mut self, ui: &mut Ui, label: &str, hint: &str) -> Rect {
        let r = Rect::new(self.x + 16.0, self.y, self.w - 32.0, 62.0);
        let y = if hint.is_empty() { r.y + 20.0 } else { r.y + 10.0 };
        ui.c.text(label, Rect::new(r.x, y, r.w - 66.0, 22.0), &TextStyle::body());
        if !hint.is_empty() {
            ui.c.text(hint, Rect::new(r.x, y + 23.0, r.w - 66.0, 18.0), &TextStyle::footnote().color(palette::TEXT_DIM));
        }
        self.y += 62.0;
        r
    }
    fn end(&mut self) { self.y += 18.0; }
    fn toggle(&mut self, ui: &mut Ui, id: &str, label: &str, hint: &str, on: Option<bool>) -> bool {
        let r = self.row(ui, label, hint);
        let resp = on.map(|_| ui.button(wid(id), r));
        if resp.is_some_and(|r| r.hovered) { ui.c.fill_rrect(r, 7.0, Color::white(0.025)); }
        ui.c.with_alpha(if on.is_some() { 1.0 } else { 0.4 }, |c| {
            draw_switch(c, Rect::new(r.right() - 46.0, r.y + 18.0, 46.0, 26.0), on == Some(true), GREEN);
        });
        resp.is_some_and(|r| r.clicked)
    }
    fn choices(&mut self, ui: &mut Ui, id: &str, label: &str, names: &[&str], selected: usize) -> Option<usize> {
        ui.c.text(label, Rect::new(self.x + 16.0, self.y + 8.0, self.w - 32.0, 20.0), &TextStyle::body());
        let result = picker(ui, id, self.x + 16.0, self.y + 30.0, 26.0, names, selected);
        self.y += 62.0;
        result
    }
}

fn draw_section(ui: &mut Ui, st: &mut AppState, section: Section, area: Rect) -> f32 {
    let before = st.settings.clone();
    let mut f = Form::new(area);
    match section {
        Section::Shortcuts => {
            for (title,rows) in crate::shortcut_guide::GROUPS {
                f.group(ui,title,rows.len());
                for (keys,action) in *rows { f.row(ui,keys,action); }
                f.end();
            }
        }
        Section::General => {
            f.group(ui, "Startup", 2);
            if f.toggle(ui, "preferences.autostart", "Start with Windows", "Ready when you sign in", st.ui.autostart) {
                st.cmd(Command::SetAutostart(!st.ui.autostart.unwrap_or(false)));
            }
            if f.toggle(ui, "preferences.remember", "Remember last page", "Start on your last page; reopening follows your activity", Some(st.settings.remember_page)) { st.settings.remember_page = !st.settings.remember_page; }
            f.end();
            f.group(ui, "Time & feedback", 2);
            if f.toggle(ui, "preferences.clock", "24-hour clock", "Use 14:00 instead of 2:00 PM", Some(st.settings.use_24h)) { st.settings.use_24h = !st.settings.use_24h; }
            if f.toggle(ui, "preferences.sounds", "Reminder sounds", "A gentle chime when a timer finishes", Some(st.settings.sounds)) { st.settings.sounds = !st.settings.sounds; }
            f.end();
            let hover = st.settings.open_on_hover;
            f.group(ui, "Interaction", if hover { 2 } else { 1 });
            if let Some(i) = f.choices(ui, "preferences.open-mode", "Open island with", &["Click", "Hover"], usize::from(hover)) { st.settings.open_on_hover = i == 1; }
            if hover {
                let values = [0, 140, 220, 400];
                if let Some(i) = f.choices(ui, "preferences.hover", "Hover delay", &["Instant", "Quick", "Normal", "Relaxed"], values.iter().position(|&v| v == st.settings.hover_delay_ms).unwrap_or(usize::MAX)) { st.settings.hover_delay_ms = values[i]; }
            }
            f.end();
            f.group(ui, "Phone Drop", 1);
            let path = crate::paths::phone_inbox_dir(&st.settings).to_string_lossy().into_owned();
            f.row(ui, "Save shared files to", &path);
            f.end();
            let label = if st.ui.choosing_phone_dir { "Choosing…" } else { "Change folder" };
            let width = ui.pill_width(label, false, true);
            if !st.ui.choosing_phone_dir && ui.pill(wid("preferences.phone-folder"), Rect::new(f.x, f.y, width, 30.0), label, None, PillStyle::Utility).clicked {
                st.cmd(Command::ChoosePhoneDownloadDirectory);
            }
            if !st.settings.phone_download_directory.is_empty() {
                let label = "Use Downloads";
                let reset_width = ui.pill_width(label, false, true);
                if ui.pill(wid("preferences.phone-folder-reset"), Rect::new(f.x + width + 8.0, f.y, reset_width, 30.0), label, None, PillStyle::Utility).clicked { st.settings.phone_download_directory.clear(); }
            }
            f.y += 40.0;
            ui.c.text("New Phone Drop sessions use this folder.", Rect::new(f.x + 4.0, f.y, f.w - 8.0, 24.0), &TextStyle::footnote().color(palette::TEXT_DIM));
            f.y += 38.0;
        }
        Section::Display => {
            f.group(ui, "Visibility", 2);
            if f.toggle(ui, "preferences.fullscreen", "Hide in full screen", "Keep games and videos clear", Some(st.settings.hide_in_fullscreen)) { st.settings.hide_in_fullscreen = !st.settings.hide_in_fullscreen; }
            if f.toggle(ui, "preferences.maximized", "Reveal over maximized windows on hover", "Hover for the compact island, then click to open", Some(st.settings.hide_over_maximized)) { st.settings.hide_over_maximized = !st.settings.hide_over_maximized; }
            f.end();
            f.group(ui, "Size & screen", 2);
            let widths = [540.0, 620.0, 720.0];
            if let Some(i) = f.choices(ui, "preferences.width", "Expanded island width", &["Compact", "Default", "Roomy"], widths.iter().position(|&w| w == st.settings.expanded_width).unwrap_or(usize::MAX)) { st.settings.expanded_width = widths[i]; }
            if let Some(i) = f.choices(ui, "preferences.monitor", "Display on next start", &["Primary screen", "Screen under cursor"], usize::from(st.settings.monitor == MonitorChoice::Cursor)) { st.settings.monitor = if i == 0 { MonitorChoice::Primary } else { MonitorChoice::Cursor }; }
            f.end();

        }
        Section::Appearance => {
            f.group(ui, "Island appearance", 4);
            let styles = [Style::Classic, Style::Pill];
            if let Some(i) = f.choices(ui, "preferences.style", "Style", &["Classic", "Pill"], styles.iter().position(|&v| v == st.settings.style).unwrap_or(0)) { st.settings.style = styles[i]; }
            let themes = [Theme::Dark, Theme::Light, Theme::Auto];
            if let Some(i) = f.choices(ui, "preferences.theme", "Theme", &["Dark", "Light", "Auto"], themes.iter().position(|&v| v == st.settings.theme).unwrap_or(0)) { st.settings.theme = themes[i]; }
            let effects = Effect::ALL;
            if let Some(i) = f.choices(ui, "preferences.effect", "Effect", &effects.map(Effect::label), effects.iter().position(|&v| v == st.settings.effect).unwrap_or(0)) { st.settings.effect = effects[i]; }
            let looks = status::looks(st.settings.style);
            let names: Vec<_> = looks.iter().map(|look| match look { IdleStyle::Clock => "Clock", IdleStyle::Eyes => "Eyes", IdleStyle::Minimal => "Minimal", IdleStyle::Hidden => "Hidden", IdleStyle::Status => "Status" }).collect();
            if let Some(i) = f.choices(ui, "preferences.idle", "When nothing is playing", &names, looks.iter().position(|&v| v == status::shown(st.settings.style, st.settings.idle_style)).unwrap_or(0)) { st.settings.idle_style = looks[i]; }
            f.end();
            let note = st.material_fallback.as_deref().unwrap_or("Changes apply immediately.");
            ui.c.text(note, Rect::new(f.x + 4.0, f.y, f.w - 8.0, 48.0), &TextStyle::footnote().color(if st.material_fallback.is_some() { palette::ORANGE } else { palette::TEXT_DIM }).wrap().top());
            f.y+=48.0;
            f.group(ui,"Clock & compact views",4);
            if let Some(i)=f.choices(ui,"preferences.time-format","Time format",&["24 hour","12 hour"],usize::from(!st.settings.use_24h)){st.settings.use_24h=i==0;}
            use lumo_core::settings::{ClockFont,ClockColor};
            let fonts=[ClockFont::System,ClockFont::Rounded,ClockFont::Mono,ClockFont::Serif];
            if let Some(i)=f.choices(ui,"preferences.clock-font","Clock font",&["System","Rounded","Mono","Serif"],fonts.iter().position(|v|*v==st.settings.clock_font).unwrap_or(0)){st.settings.clock_font=fonts[i];}
            let colors=[ClockColor::White,ClockColor::Blue,ClockColor::Mint,ClockColor::Rose,ClockColor::Gold];
            if let Some(i)=f.choices(ui,"preferences.clock-color","Clock color",&["White","Blue","Mint","Rose","Gold"],colors.iter().position(|v|*v==st.settings.clock_color).unwrap_or(0)){st.settings.clock_color=colors[i];}
            if f.toggle(ui,"preferences.closed-scroll","Scroll through compact views","Scroll up or down over the closed island: time, performance, network",Some(st.settings.closed_scroll)){st.settings.closed_scroll=!st.settings.closed_scroll;}
            f.end();
            let time=lumo_core::datetime::fmt_clock(&st.local,st.settings.use_24h);ui.c.text(&time,Rect::new(f.x+16.0,f.y,f.w-32.0,42.0),&crate::closed::clock_style(st,24.0));f.y+=52.0;
        }
        Section::Music => {
            f.group(ui, "On the island", 9);
            if f.toggle(ui, "preferences.media", "Show playing music", "Track details and playback controls", Some(st.settings.show_media_activity)) { st.settings.show_media_activity = !st.settings.show_media_activity; }
            if f.toggle(ui, "preferences.music-visualizer", "Audio-reactive equalizer", "React to playing audio; uses gentle wave animation when off", Some(st.settings.music_visualizer)) { st.settings.music_visualizer = !st.settings.music_visualizer; }
            if f.toggle(ui, "preferences.music-lyrics", "Lyrics in Music", "Show lyrics beside the expanded player", Some(st.settings.music_lyrics)) { st.settings.music_lyrics = !st.settings.music_lyrics; }
            if f.toggle(ui, "preferences.music-scroll", "Scroll to change tracks", "Over the player: up for previous, down for next", Some(st.settings.music_scroll_tracks)) { st.settings.music_scroll_tracks = !st.settings.music_scroll_tracks; }
            if f.toggle(ui, "preferences.lyrics", "Lyrics on closed island", "Follow the current line while listening", Some(st.settings.island_lyrics)) { st.settings.island_lyrics = !st.settings.island_lyrics; }
            if f.toggle(ui, "preferences.lyrics-art", "Show album art with lyrics", "Display the song thumbnail on the closed island while lyrics show", Some(st.settings.island_lyrics_art)) { st.settings.island_lyrics_art = !st.settings.island_lyrics_art; }
            if f.toggle(ui, "preferences.word-lyrics", "Word-by-word lyrics", "Highlight lyrics word by word as they are sung", Some(st.settings.lyrics_word_by_word)) { st.settings.lyrics_word_by_word = !st.settings.lyrics_word_by_word; }
            if f.toggle(ui, "preferences.lyrics-popup", "Lyrics window button", "Show the pop-out button in the Music player", Some(st.settings.lyrics_popup_button)) { st.settings.lyrics_popup_button = !st.settings.lyrics_popup_button; }
            if f.toggle(ui, "preferences.pronunciation", "Lyrics pronunciation", "Romanized Korean and Chinese lyrics", Some(st.settings.lyrics_pronunciation)) { st.settings.lyrics_pronunciation = !st.settings.lyrics_pronunciation; }
            f.end();
            f.group(ui, "Your music library", 1);
            if f.toggle(ui, "preferences.local", "Use local lyrics", "Sidecar and embedded lyrics first; LRCLIB for missing lyrics and streaming.", Some(st.settings.local_lyrics)) { st.settings.local_lyrics = !st.settings.local_lyrics; }
            f.end();
            if st.settings.local_lyrics {
                let path = crate::paths::music_dir(&st.settings).to_string_lossy().into_owned();
                ui.c.text(&path, Rect::new(f.x + 4.0, f.y, f.w - 8.0, 20.0), &TextStyle::footnote().color(palette::TEXT_DIM));
                f.y += 30.0;
                let mut x = f.x;
                for (id, label, cmd, enabled) in [
                    ("preferences.folder", if st.ui.choosing_music_dir { "Choosing…" } else { "Change folder" }, Command::ChooseMusicDirectory, !st.ui.choosing_music_dir),
                ] {
                    if !enabled { continue; }
                    let w = ui.pill_width(label, false, true);
                    if ui.pill(wid(id), Rect::new(x, f.y, w, 30.0), label, None, PillStyle::Utility).clicked { st.cmd(cmd); }
                    x += w + 8.0;
                }
                if !st.settings.music_directory.is_empty() && ui.pill(wid("preferences.folder-reset"), Rect::new(x, f.y, 66.0, 30.0), "Reset", None, PillStyle::Utility).clicked { st.settings.music_directory.clear(); }
                f.y+=44.0;
            }
            f.group(ui,"Downloaded lyrics",1);
            if f.toggle(ui,"preferences.lyrics-save","Save downloaded lyrics","Use the matching song's filename, with .lrc",Some(st.settings.lyrics_auto_save)) {st.settings.lyrics_auto_save=!st.settings.lyrics_auto_save;}
            f.end();
            if st.settings.lyrics_auto_save {
                let path=crate::paths::lyrics_download_dir(&st.settings).map(|p|p.to_string_lossy().into_owned())
                    .unwrap_or_else(||"Choose a Music folder above or a download folder below.".into());
                ui.c.text(&path,Rect::new(f.x+4.0,f.y,f.w-8.0,20.0),&TextStyle::footnote().color(palette::TEXT_DIM));
                f.y+=30.0;
                let label=if st.ui.choosing_lyrics_dir {"Choosing…"} else {"Change download folder"};
                let w=ui.pill_width(label,false,true);
                if ui.pill(wid("preferences.download-folder"),Rect::new(f.x,f.y,w,30.0),label,None,PillStyle::Utility).clicked && !st.ui.choosing_lyrics_dir {
                    st.cmd(Command::ChooseLyricsDownloadDirectory);
                }
                if !st.settings.lyrics_download_directory.is_empty() {
                    let label="Use music folder";let reset_w=ui.pill_width(label,false,true);
                    if ui.pill(wid("preferences.download-reset"),Rect::new(f.x+w+8.0,f.y,reset_w,30.0),label,None,PillStyle::Utility).clicked {st.settings.lyrics_download_directory.clear();}
                }
                f.y+=44.0;
            }
        }
        Section::Focus => {
            f.group(ui, "Session lengths", 3);
            let values = [15, 25, 30, 45, 60];
            if let Some(i) = f.choices(ui, "preferences.work", "Focus time", &["15 min", "25 min", "30 min", "45 min", "60 min"], values.iter().position(|&v| v == st.settings.pomodoro.focus_min).unwrap_or(usize::MAX)) { st.settings.pomodoro.focus_min = values[i]; }
            let values = [3, 5, 10, 15];
            if let Some(i) = f.choices(ui, "preferences.short-break", "Short break", &["3 min", "5 min", "10 min", "15 min"], values.iter().position(|&v| v == st.settings.pomodoro.short_break_min).unwrap_or(usize::MAX)) { st.settings.pomodoro.short_break_min = values[i]; }
            let values = [10, 15, 20, 30];
            if let Some(i) = f.choices(ui, "preferences.long-break", "Long break", &["10 min", "15 min", "20 min", "30 min"], values.iter().position(|&v| v == st.settings.pomodoro.long_break_min).unwrap_or(usize::MAX)) { st.settings.pomodoro.long_break_min = values[i]; }
            f.end();
            f.group(ui, "Sessions", 4);
            let values = [0, 2, 3, 4, 6];
            if let Some(i) = f.choices(ui, "preferences.long-every", "Focus sessions before a long break", &["Off", "2", "3", "4", "6"], values.iter().position(|&v| v == st.settings.pomodoro.long_every).unwrap_or(usize::MAX)) { st.settings.pomodoro.long_every = values[i]; }
            let values = [0, 4, 6, 8, 12, 15, 18, 24];
            if let Some(i) = f.choices(ui, "preferences.focus-goal", "Daily goal (sessions)", &["Off", "4", "6", "8", "12", "15", "18", "24"], values.iter().position(|&v| v == st.settings.pomodoro.daily_goal).unwrap_or(usize::MAX)) { st.settings.pomodoro.daily_goal = values[i]; }
            if f.toggle(ui, "preferences.auto-breaks", "Start breaks automatically", "When a focus session ends", Some(st.settings.pomodoro.auto_start_breaks)) { st.settings.pomodoro.auto_start_breaks = !st.settings.pomodoro.auto_start_breaks; }
            if f.toggle(ui, "preferences.auto-focus", "Start focus automatically", "When a break ends", Some(st.settings.pomodoro.auto_start_focus)) { st.settings.pomodoro.auto_start_focus = !st.settings.pomodoro.auto_start_focus; }
            f.end();
            f.group(ui, "Completion lighting", 2);
            if f.toggle(ui, "preferences.focus-light", "Spotlight", "A soft glow from the island when a focus session ends", Some(st.settings.focus_spotlight)) { st.settings.focus_spotlight = !st.settings.focus_spotlight; }
            use lumo_core::settings::FocusLightColor;
            let colors = [FocusLightColor::WindowsAccent, FocusLightColor::Blue, FocusLightColor::Mint, FocusLightColor::Rose, FocusLightColor::Gold, FocusLightColor::Violet];
            if let Some(index) = f.choices(ui, "preferences.focus-light-color", "Light color", &["Windows", "Blue", "Mint", "Rose", "Gold", "Violet"], colors.iter().position(|c| *c == st.settings.focus_spotlight_color).unwrap_or(0)) { st.settings.focus_spotlight_color = colors[index]; }
            f.end();
            if ui.pill(wid("preferences.focus-light-preview"), Rect::new(f.x, f.y, 116.0, 30.0), "Preview", Some(Icon::Play), PillStyle::Primary(st.accent)).clicked { st.cmd(Command::PreviewFocusSpotlight); }
            f.y += 40.0;
            ui.c.text("Preview works while the effect is off. Clicks pass through the light.", Rect::new(f.x + 4.0, f.y, f.w - 8.0, 40.0), &TextStyle::footnote().color(palette::TEXT_DIM).top().wrap());
            f.y += 50.0;
        }
        Section::Eyes=>{
            let eye=&mut st.settings.eyes;
            let (seconds,idle,rest)=st.eye_status;
            let seconds=if seconds==0 && !rest {eye.minutes*60}else{seconds};
            let status=if !eye.enabled{"Turn on to start a session".into()}else if rest{"Break in progress".into()}else{format!("{} · {:02}:{:02} until your next break",if idle{"Paused"}else{"Active"},seconds/60,seconds%60)};

            let test=eye.enabled && !rest && ui.pill(wid("eyes.test"),Rect::new(f.x+f.w-142.,f.y,140.,28.),"Test 5s break",Some(Icon::Play),PillStyle::Utility).clicked;
            if eye.enabled && !rest {f.y+=30.;}
            f.group(ui,"20-20-20 reminders",6);
            if f.toggle(ui,"eyes.enabled","Eye protector",&status,Some(eye.enabled)){eye.enabled=!eye.enabled;}
            for (id,label,value,values,names) in [
                ("eyes.work","Look away every",&mut eye.minutes,[10,15,20,30],["10 min","15 min","20 min","30 min"]),
                ("eyes.rest","Look at least 6 m away",&mut eye.seconds,[20,30,45,60],["20 sec","30 sec","45 sec","60 sec"]),
                ("eyes.after","Long break after",&mut eye.long_after,[0,60,90,120],["Off","60 min","90 min","2 hours"]),
                ("eyes.long","Long break length",&mut eye.long_minutes,[5,10,15,20],["5 min","10 min","15 min","20 min"])
            ] {
                if let Some(i)=f.choices(ui,id,label,&names,values.iter().position(|v|v==value).unwrap_or(usize::MAX)){*value=values[i];}
            }
            if f.toggle(ui,"eyes.pause","Pause video during breaks","Continue resumes supported videos. Music keeps playing.",Some(eye.pause_video)){eye.pause_video=!eye.pause_video;}
            f.end();
            f.group(ui,"Eye protector sounds",3);
            for (id,label,value) in [
                ("eyes.start","Session starts",&mut eye.sound_start),
                ("eyes.short","Short break starts",&mut eye.sound_rest),
                ("eyes.extended","Long break starts",&mut eye.sound_long)
            ] {
                if f.toggle(ui,id,label,"Play a reminder chime",Some(*value)){*value=!*value;}
            }
            f.end();
            if test{st.cmd(Command::TestEyes);}
        }
        Section::AiUsage => {
            use lumo_core::aiusage::Provider;
            let cfg = &mut st.settings.ai_usage;
            f.group(ui, "Master switch", 1);
            if f.toggle(ui, "aiusage.enabled", "AI usage", "Track plan limits, runout warnings and resets", Some(cfg.enabled)) {
                cfg.enabled = !cfg.enabled;
            }
            f.end();

            f.group(ui, "Services", 4);
            for (i, &provider) in Provider::ALL.iter().enumerate() {
                let mut ps = cfg.provider(provider);
                let detected = st.ai_usage_detected.get(provider.id()).copied().unwrap_or(true);
                let base_hint = match provider {
                    Provider::Codex => "Reads %USERPROFILE%\\.codex. Nothing is sent.",
                    Provider::ClaudeCode => "Reads %USERPROFILE%\\.claude. Paste /usage for limits.",
                    Provider::Antigravity => "Watches Antigravity folder. Paste /usage or add snapshot.",
                    _ => "",
                };
                let hint = if detected {
                    base_hint.to_string()
                } else {
                    format!("Not found on this PC · {base_hint}")
                };

                let r = Rect::new(f.x + 16.0, f.y, f.w - 32.0, 62.0);
                ui.c.text(provider.display_name(), Rect::new(r.x, r.y + 10.0, r.w - 190.0, 22.0), &TextStyle::body());
                ui.c.text(&hint, Rect::new(r.x, r.y + 33.0, r.w - 190.0, 18.0), &TextStyle::footnote().color(palette::TEXT_DIM));

                // Notify sub-switch (greyed at 0.30 alpha while provider is off).
                let notify_alpha = if ps.enabled { 1.0 } else { 0.30 };
                let notify_lbl = Rect::new(r.right() - 160.0, r.y + 20.0, 46.0, 22.0);
                let notify_sw = Rect::new(r.right() - 110.0, r.y + 18.0, 38.0, 24.0);
                ui.c.with_alpha(notify_alpha, |c| {
                    c.text("Notify", notify_lbl, &TextStyle::footnote().color(palette::TEXT_DIM).right());
                    draw_switch(c, notify_sw, ps.notify, GREEN);
                });
                if ps.enabled && ui.button(wid_n("aiusage.provider.notify", i as u64), notify_sw.inset(-4.0, -4.0)).clicked {
                    ps.notify = !ps.notify;
                    cfg.set_provider(provider, ps.clone());
                }

                // Provider master switch.
                let main_sw = Rect::new(r.right() - 46.0, r.y + 18.0, 46.0, 26.0);
                draw_switch(ui.c, main_sw, ps.enabled, GREEN);
                if ui.button(wid_n("aiusage.provider.enabled", i as u64), main_sw.inset(-4.0, -4.0)).clicked {
                    ps.enabled = !ps.enabled;
                    cfg.set_provider(provider, ps.clone());
                }
                f.y += 62.0;

                // Claude Code sub-switch row (local-only safeguard explained clearly).
                if provider == Provider::ClaudeCode {
                    let sub_alpha = if ps.enabled { 1.0 } else { 0.30 };
                    let sr = Rect::new(f.x + 32.0, f.y, f.w - 48.0, 62.0);
                    ui.c.with_alpha(sub_alpha, |c| {
                        c.text("Read plan limits from Anthropic", Rect::new(sr.x, sr.y + 10.0, sr.w - 66.0, 22.0), &TextStyle::body());
                        c.text("Disabled in local-only mode: Lumo never reads .credentials.json.", Rect::new(sr.x, sr.y + 33.0, sr.w - 66.0, 18.0), &TextStyle::footnote().color(palette::TEXT_DIM));
                        draw_switch(c, Rect::new(sr.right() - 46.0, sr.y + 18.0, 46.0, 26.0), ps.live, GREEN);
                    });
                    if ps.enabled && ui.button(wid("aiusage.claude.live"), sr).clicked {
                        ps.live = !ps.live;
                        cfg.set_provider(provider, ps);
                    }
                    f.y += 62.0;
                }
            }
            f.end();

            f.group(ui, "Warnings", 6);
            // Multi-select threshold chips: (50) (75) (90) (95)
            ui.c.text("Warn at", Rect::new(f.x + 16.0, f.y + 8.0, f.w - 32.0, 20.0), &TextStyle::body());
            let mut cx = f.x + 16.0;
            for (i, &pct) in [50u8, 75, 90, 95].iter().enumerate() {
                let on = cfg.thresholds.contains(&pct);
                let label = format!("{pct}%");
                let w = ui.pill_width(&label, false, true).max(52.0);
                let style = if on { PillStyle::Primary(st.accent) } else { PillStyle::Utility };
                if ui.pill(wid_n("aiusage.threshold", i as u64), Rect::new(cx, f.y + 30.0, w, 26.0), &label, None, style).clicked {
                    if on {
                        cfg.thresholds.retain(|&t| t != pct);
                    } else {
                        cfg.thresholds.push(pct);
                        cfg.thresholds.sort_unstable();
                    }
                }
                cx += w + 8.0;
            }
            f.y += 62.0;

            let lead_vals = [10u16, 20, 30, 60];
            if let Some(i) = f.choices(ui, "aiusage.runout-lead", "Warn before running out", &["10 min", "20 min", "30 min", "60 min"], lead_vals.iter().position(|&v| v == cfg.runout_lead_minutes).unwrap_or(1)) {
                cfg.runout_lead_minutes = lead_vals[i];
            }
            if f.toggle(ui, "aiusage.notify-reset", "Reset notices", "Tell me when a limit window resets", Some(cfg.notify_reset)) {
                cfg.notify_reset = !cfg.notify_reset;
            }
            let soon_vals = [0u16, 5, 10, 15];
            if let Some(i) = f.choices(ui, "aiusage.reset-soon", "Remind before reset", &["Off", "5 min", "10 min", "15 min"], soon_vals.iter().position(|&v| v == cfg.reset_soon_lead_minutes).unwrap_or(2)) {
                cfg.reset_soon_lead_minutes = soon_vals[i];
            }
            if f.toggle(ui, "aiusage.chime", "Chime", "Play a soft chime with AI usage alerts", Some(cfg.chime)) {
                cfg.chime = !cfg.chime;
            }
            if f.toggle(ui, "aiusage.compact", "Show on closed island", "Add an AI readout to the closed-island scroll cycle", Some(cfg.compact_view)) {
                cfg.compact_view = !cfg.compact_view;
            }
            f.end();

            let tw = ui.pill_width("Test notice", false, true);
            if ui.pill(wid("aiusage.test-notice"), Rect::new(f.x, f.y, tw, 30.0), "Test notice", Some(Icon::Sparkles), PillStyle::Utility).clicked {
                st.cmd(Command::TestAiUsageNotice);
            }
            f.y += 40.0;
        }
        Section::Notifications => {
            f.group(ui, "Popups", 3);
            if f.toggle(ui, "preferences.hud-volume", "Volume", "Show volume changes on the island", Some(st.settings.hud_volume)) { st.settings.hud_volume = !st.settings.hud_volume; }
            if f.toggle(ui, "preferences.hud-power", "Power & battery", "Charging and battery updates", Some(st.settings.hud_power)) { st.settings.hud_power = !st.settings.hud_power; }
            if f.toggle(ui, "preferences.hud-bluetooth", "Bluetooth", "Device connection updates", Some(st.settings.hud_bluetooth)) { st.settings.hud_bluetooth = !st.settings.hud_bluetooth; }
        }
        Section::About => {
            f.group(ui, "Lumo", 1);
            f.row(ui, &format!("Version {}", env!("CARGO_PKG_VERSION")), "A living island for Windows");
            f.end();
            draw_update_status(ui, st, &mut f);
            f.group(ui, "Update preferences", 2);
            let managed = st.update.managed;
            if f.toggle(ui, "preferences.auto-updates", "Automatically update Lumo", "Download now, install on the next launch", (!managed).then_some(st.settings.automatic_updates)) { st.settings.automatic_updates = !st.settings.automatic_updates; }
            if f.toggle(ui, "preferences.updates", "Tell me about new versions", "Show a notification when a new version is available", (!managed).then_some(st.settings.update_check)) { st.settings.update_check = !st.settings.update_check; }
            f.end();
            if st.update.checked != 0 {
                let minutes = (st.unix.max(0) as u64).saturating_sub(st.update.checked) / 60;
                let text = if minutes == 0 { "Last checked just now".into() } else if minutes < 60 { format!("Last checked {minutes} min ago") } else { format!("Last checked {} hours ago", minutes / 60) };
                ui.c.text(&text, Rect::new(f.x + 4.0, f.y, f.w, 18.0), &TextStyle::footnote().color(palette::TEXT_DIM));
                f.y += 22.0;
            }
        }
    }
    if st.settings != before { st.cmd(Command::SaveSettings); }
    f.y
}

fn draw_update_status(ui: &mut Ui, st: &mut AppState, f: &mut Form) {
    use crate::state::UpdateStatus;
    ui.c.text("Software updates", Rect::new(f.x + 4.0, f.y, f.w, 20.0), &TextStyle::footnote().color(palette::TEXT_DIM));
    f.y += 26.0;
    let card = Rect::new(f.x, f.y, f.w, 134.0);
    ui.c.fill_rrect(card, 13.0, CARD);
    let busy = matches!(st.update.status, UpdateStatus::Checking | UpdateStatus::Downloading | UpdateStatus::Installing);
    let version = st.update.offer.as_ref().map(|r| r.version.as_str()).unwrap_or_default();
    let (title, detail, icon, color) = if st.update.managed {
        ("Managed by Microsoft Store".to_string(), "Windows keeps your Store copy up to date.".to_string(), Icon::CheckCircle, GREEN)
    } else {
        match &st.update.status {
            UpdateStatus::Checking => ("Checking for updates…".into(), "Looking for a newer Windows release.".into(), Icon::Reset, palette::TEXT_DIM),
            UpdateStatus::Downloading => (format!("Downloading {version}…"), "You can keep using Lumo while the update downloads.".into(), Icon::Download, st.accent),
            UpdateStatus::Installing => ("Installing update…".into(), "Lumo will reopen when the update is installed.".into(), Icon::Download, st.accent),
            UpdateStatus::Failed(error) => ("Update couldn't finish".into(), error.chars().take(125).collect(), Icon::Circle, palette::ORANGE),
            _ if st.update.ready => (format!("Version {version} is ready"), if st.update.next_start { "It will install automatically the next time Lumo starts.".into() } else { "Install the update and restart when you're ready.".into() }, Icon::CheckCircle, GREEN),
            _ if st.update.offer.is_some() => (format!("Version {version} is available"), "Download the update here. Your settings will stay.".into(), Icon::Download, st.accent),
            UpdateStatus::Current => ("You're up to date".into(), "You have the newest available Windows build.".into(), Icon::CheckCircle, GREEN),
            _ => ("Keep Lumo up to date".into(), "Check for a newer version whenever you're ready.".into(), Icon::Reset, palette::TEXT_DIM),
        }
    };
    ui.c.icon(icon, Rect::new(card.x + 16.0, card.y + 17.0, 22.0, 22.0), color);
    ui.c.text(&title, Rect::new(card.x + 50.0, card.y + 13.0, card.w - 66.0, 25.0), &TextStyle::body().weight(Weight::Semibold));
    ui.c.text(&detail, Rect::new(card.x + 50.0, card.y + 41.0, card.w - 66.0, 36.0), &TextStyle::footnote().color(palette::TEXT_DIM));
    if !st.update.managed {
        let check_label = if busy { "Please wait…" } else { "Check for updates" };
        let check_w = ui.pill_width(check_label, false, true);
        let check = Rect::new(card.right() - 16.0 - check_w, card.y + 88.0, check_w, 30.0);
        if !busy {
            if ui.pill(wid("preferences.check-updates"), check, check_label, None, PillStyle::Utility).clicked { st.cmd(Command::CheckUpdates); }
            if st.update.offer.is_some() {
                let label = if st.update.ready { "Install and restart" } else if matches!(st.update.status, UpdateStatus::Failed(_)) { "Retry download" } else { "Download update" };
                let width = ui.pill_width(label, false, true);
                if ui.pill(wid("preferences.update"), Rect::new(card.x + 16.0, check.y, width, 30.0), label, None, PillStyle::Primary(st.accent)).clicked { st.cmd(Command::Update); }
            }
        } else {
            ui.c.text(check_label, check, &TextStyle::footnote().color(palette::TEXT_DIM));
        }
    }
    f.y += 152.0;
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "native settings controls, without opening a picker or changing user files"]
    fn focus_preview_works_while_disabled_and_shared_folder_can_reset() {
        use super::*;
        use lumo_core::settings::{FocusLightColor, Settings};
        use lumo_core::store::Store;
        let mut st = AppState::new(Settings::default(), Store::default());
        let mut window = SettingsWindow::new(HWND::default()).unwrap();
        window.section = Section::Focus;
        window.draw(&mut st).unwrap();
        window.input.clicked = Some((wid_n("preferences.work", 2), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert_eq!(st.settings.pomodoro.focus_min, 30);
        for (index, sessions) in [(5, 15), (6, 18), (7, 24)] {
            assert!(window.hits.iter().any(|hit| hit.id == wid_n("preferences.focus-goal", index)));
            window.input.clicked = Some((wid_n("preferences.focus-goal", index), MouseButton::Left));
            window.draw(&mut st).unwrap();
            assert_eq!(st.settings.pomodoro.daily_goal, sessions);
        }
        // Eye protector follows Spotlight. Find the preview by its hit target.
        while !window.hits.iter().any(|h|h.id==wid("preferences.focus-light-preview")) && window.scroll<window.max_scroll {
            window.scroll=(window.scroll+100.).min(window.max_scroll);
            window.draw(&mut st).unwrap();
        }
        assert!(!st.settings.focus_spotlight);
        assert!(window.hits.iter().any(|hit| hit.id == wid("preferences.focus-light-preview")));
        window.input.clicked = Some((wid_n("preferences.focus-light-color", 5), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert_eq!(st.settings.focus_spotlight_color, FocusLightColor::Violet);
        st.cmds.clear();
        window.input.clicked = Some((wid("preferences.focus-light-preview"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(st.cmds.contains(&Command::PreviewFocusSpotlight));
        assert!(!st.settings.focus_spotlight, "preview leaves automatic completion lighting off");
        if let Some(root) = std::env::var_os("LUMO_FOCUS_QA") {
            let root = std::path::PathBuf::from(root); std::fs::create_dir_all(&root).unwrap();
            let (w, h, pixels, _, _) = window.selftest_capture(&mut st, Section::Focus).unwrap();
            crate::png::save_rgba(root.join("settings-focus-light.png"), w as u32, h as u32, &crate::png::pbgra_to_rgba(&pixels)).unwrap();
        }
        window.section=Section::Eyes;window.draw(&mut st).unwrap();
        while !window.hits.iter().any(|h|h.id==wid("eyes.enabled")) && window.scroll<window.max_scroll {
            window.scroll=(window.scroll+100.).min(window.max_scroll);
            window.draw(&mut st).unwrap();
        }
        assert!(window.hits.iter().any(|h|h.id==wid("eyes.enabled")));
        window.input.clicked=Some((wid("eyes.enabled"),MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(st.settings.eyes.enabled);
        window.scroll=0.;
        window.draw(&mut st).unwrap();
        if let Some(root)=std::env::var_os("LUMO_FOCUS_QA") {
            let (w,h,pixels,_,_)=window.selftest_capture(&mut st,Section::Eyes).unwrap();
            crate::png::save_rgba(std::path::PathBuf::from(root).join("eye-settings.png"),w as u32,h as u32,&crate::png::pbgra_to_rgba(&pixels)).unwrap();
        }
        window.scroll=window.max_scroll;
        window.draw(&mut st).unwrap();
        for id in ["eyes.start","eyes.short","eyes.extended"] {
            assert!(window.hits.iter().any(|h|h.id==wid(id)));
            window.input.clicked=Some((wid(id),MouseButton::Left));
            window.draw(&mut st).unwrap();
        }
        assert!(st.settings.eyes.sound_start && st.settings.eyes.sound_rest && st.settings.eyes.sound_long);
        window.section = Section::General;
        window.draw(&mut st).unwrap();
        window.scroll = window.max_scroll;
        window.draw(&mut st).unwrap();
        st.cmds.clear();
        window.input.clicked = Some((wid("preferences.phone-folder"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(st.cmds.contains(&Command::ChoosePhoneDownloadDirectory));
        st.settings.phone_download_directory = "D:\\Received files".into();
        window.input.clicked = Some((wid("preferences.phone-folder-reset"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(st.settings.phone_download_directory.is_empty());
        if let Some(root) = std::env::var_os("LUMO_FOCUS_QA") {
            let root = std::path::PathBuf::from(root);
            let (w, h, pixels, _, _) = window.selftest_capture(&mut st, Section::General).unwrap();
            crate::png::save_rgba(root.join("settings-phone-folder.png"), w as u32, h as u32, &crate::png::pbgra_to_rgba(&pixels)).unwrap();
        }
    }
    use super::*;
    use lumo_core::{settings::Settings, store::Store};

    #[test]
    #[ignore = "requires a Windows desktop"]
    fn about_update_controls_and_states() {
        use crate::state::{UpdateStatus, UpdateView};
        let mut st = AppState::new(Settings::default(), Store::default());
        let mut window = SettingsWindow::new(HWND::default()).unwrap();
        window.show_about();
        window.draw(&mut st).unwrap();
        assert!(window.hits.iter().any(|h| h.id == wid("preferences.check-updates")));
        assert!(!window.hits.iter().any(|h| h.id == wid_n("preferences.about-link", 0) || h.id == wid_n("preferences.about-link", 1)));
        st.cmds.clear();
        window.input.clicked = Some((wid("preferences.check-updates"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(st.cmds.contains(&Command::CheckUpdates));
        assert!(!st.settings.automatic_updates && !st.settings.update_check);
        for id in ["preferences.auto-updates", "preferences.updates"] {
            window.input.clicked = Some((wid(id), MouseButton::Left));
            window.draw(&mut st).unwrap();
        }
        assert!(st.settings.automatic_updates && st.settings.update_check);
        let output = std::env::var_os("LUMO_SETTINGS_QA").map(std::path::PathBuf::from);
        let release = lumo_core::update::Release { version: "2026.1107.3".into(), date: "2026-11-07".into(), headline: "A new version".into(), notes: String::new(), windows: None };
        for (name, status, offer, ready) in [
            ("idle", UpdateStatus::Idle, None, false),
            ("checking", UpdateStatus::Checking, None, false),
            ("current", UpdateStatus::Current, None, false),
            ("available", UpdateStatus::Available, Some(release.clone()), false),
            ("downloading", UpdateStatus::Downloading, Some(release.clone()), false),
            ("ready", UpdateStatus::Ready, Some(release.clone()), true),
            ("error", UpdateStatus::Failed("Couldn't connect to GitHub. Check your connection and try again.".into()), Some(release), false),
        ] {
            let busy = matches!(status, UpdateStatus::Checking | UpdateStatus::Downloading);
            st.update = UpdateView { status, offer, ready, ..Default::default() };
            window.draw(&mut st).unwrap();
            assert_eq!(window.hits.iter().any(|h| h.id == wid("preferences.check-updates")), !busy);
            if ready || name == "available" || name == "error" {
                st.cmds.clear();
                window.input.clicked = Some((wid("preferences.update"), MouseButton::Left));
                window.draw(&mut st).unwrap();
                assert!(st.cmds.contains(&Command::Update));
            }
            assert_eq!(window.max_scroll, 0.0, "About must fit without scrolling: {name}");
            if let Some(dir) = &output {
                std::fs::create_dir_all(dir).unwrap();
                let (w, h, pixels, _, _) = window.selftest_capture(&mut st, Section::About).unwrap();
                crate::png::save_rgba(dir.join(format!("about-{name}.png")), w as u32, h as u32, &crate::png::pbgra_to_rgba(&pixels)).unwrap();
            }
        }
        st.update.managed = true;
        window.draw(&mut st).unwrap();
        assert!(!window.hits.iter().any(|h| h.id == wid("preferences.check-updates") || h.id == wid("preferences.auto-updates")));
    }

    #[test]
    #[ignore = "requires a Windows desktop"]
    fn settings_window_stays_behind_topmost_island_and_clears_top_band() {
        unsafe {
            let island = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"), w!("Lumo stacking test"), WS_POPUP, 0, 0, 200, 80,
                None, None, GetModuleHandleW(None).unwrap(), None).unwrap();
            let mut window = SettingsWindow::new(island).unwrap();
            let topmost = |hwnd| GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            let mut rect = RECT::default();
            GetWindowRect(window.hwnd, &mut rect).unwrap();
            let monitor = crate::window::pick_monitor(MonitorChoice::Cursor);
            assert!(rect.top >= monitor.work.top, "Settings must stay inside the work area below the top edge");
            assert!(!topmost(window.hwnd));
            window.show();
            assert!(!topmost(window.hwnd), "Settings must never become topmost over the island");
            assert!(topmost(island));
            let mut previous = GetWindow(island, GW_HWNDPREV).unwrap_or_default();
            while !previous.is_invalid() {
                assert_ne!(previous, window.hwnd, "Settings must not sit above the topmost island");
                previous = GetWindow(previous, GW_HWNDPREV).unwrap_or_default();
            }
            DestroyWindow(island).unwrap();
        }
    }

    /// Exercises real HWND creation, layered rendering, input and destruction.
    /// Explicit because it needs a Windows desktop.
    #[test]
    #[ignore = "requires a Windows desktop"]
    fn settings_window_renders_and_reopens() {
        let mut st = AppState::new(Settings::default(), Store::default());
        st.ui.autostart = Some(false);
        let mut window = SettingsWindow::new(HWND::default()).unwrap();
        window.show();
        let output = std::env::var_os("LUMO_SETTINGS_QA").map(std::path::PathBuf::from);
        if let Some(dir) = &output { std::fs::create_dir_all(dir).unwrap(); }
        window.section=Section::Appearance;window.draw(&mut st).unwrap();
        assert!(!window.hits.iter().any(|h| h.id == wid("preferences.clock-accent")), "Windows accent toggle must be removed");
        window.input.clicked=Some((wid_n("preferences.style",1),MouseButton::Left));window.draw(&mut st).unwrap();
        assert_eq!(st.settings.style, Style::Pill);
        window.input.clicked=Some((wid_n("preferences.theme",1),MouseButton::Left));window.draw(&mut st).unwrap();
        assert_eq!(st.settings.theme, Theme::Light);
        window.input.clicked=Some((wid_n("preferences.theme",2),MouseButton::Left));window.draw(&mut st).unwrap();
        assert_eq!(st.settings.theme, Theme::Auto);
        window.input.clicked=Some((wid_n("preferences.effect",1),MouseButton::Left));window.draw(&mut st).unwrap();
        assert_eq!(st.settings.effect, Effect::Mica);
        window.input.clicked=Some((wid_n("preferences.effect",2),MouseButton::Left));window.draw(&mut st).unwrap();
        assert_eq!(st.settings.effect, Effect::Glassmorphism);
        for i in [3, 0] {
            window.input.clicked = Some((wid_n("preferences.effect", i), MouseButton::Left));
            window.draw(&mut st).unwrap();
            assert_eq!(st.settings.effect, Effect::ALL[i as usize]);
        }
        for (id,index)in [("preferences.time-format",1),("preferences.clock-font",2),("preferences.clock-color",4)]{window.input.clicked=Some((wid_n(id,index),MouseButton::Left));window.draw(&mut st).unwrap();}
        assert!(!st.settings.use_24h);assert_eq!(st.settings.clock_font,lumo_core::settings::ClockFont::Mono);assert_eq!(st.settings.clock_color,lumo_core::settings::ClockColor::Gold);
        window.input.clicked=Some((wid("preferences.closed-scroll"),MouseButton::Left));window.draw(&mut st).unwrap();assert!(!st.settings.closed_scroll);
        if let Some(dir)=&output{window.scroll=window.max_scroll;let(w,h,p,_,_)=window.selftest_capture(&mut st,Section::Appearance).unwrap();crate::png::save_rgba(dir.join("settings-clock.png"),w as u32,h as u32,&crate::png::pbgra_to_rgba(&p)).unwrap();}
        for (i, section) in Section::ALL.iter().copied().enumerate() {
            window.input.clicked = Some((wid_n("preferences.section", i as u64), MouseButton::Left));
            window.draw(&mut st).unwrap();
            assert!(window.section == section);
            // Controls must remain inside the window, including at display scaling.
            for hit in &window.hits {
                assert!(hit.rect.y >= 0.0 && hit.rect.bottom() <= HEIGHT + 1.0, "{}: {:?}", section.title(), hit.rect);
                assert!(hit.rect.x >= 0.0 && hit.rect.right() <= WIDTH + 1.0);
            }
            if let Some(dir) = &output {
                let mut bounds = RECT::default();
                unsafe { GetWindowRect(window.hwnd, &mut bounds).unwrap(); }
                let w = bounds.right - bounds.left;
                let h = bounds.bottom - bounds.top;
                window.gfx.request_capture(RECT { left: 0, top: 0, right: w, bottom: h });
                window.draw(&mut st).unwrap();
                let rgba = crate::png::pbgra_to_rgba(&window.gfx.take_capture());
                crate::png::save_rgba(&dir.join(format!("settings-{i}.png")), w as u32, h as u32, &rgba).unwrap();
            }
        }
        window.section = Section::General;
        assert!(!st.settings.open_on_hover);
        window.input.clicked = Some((wid_n("preferences.open-mode", 1), MouseButton::Left));
        window.draw(&mut st).unwrap();
        window.draw(&mut st).unwrap();
        assert!(st.settings.open_on_hover);
        assert!(window.hits.iter().any(|hit| hit.id == wid_n("preferences.hover", 0)));
        for hit in &window.hits { assert!(hit.rect.bottom() <= HEIGHT + 1.0); }
        window.input.clicked = Some((wid_n("preferences.open-mode", 0), MouseButton::Left));
        window.draw(&mut st).unwrap();
        window.draw(&mut st).unwrap();
        assert!(!st.settings.open_on_hover);
        assert!(!window.hits.iter().any(|hit| hit.id == wid_n("preferences.hover", 0)));
        window.section = Section::Music;
        assert!(st.settings.music_visualizer);
        st.cmds.clear();
        window.input.clicked = Some((wid("preferences.music-visualizer"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(!st.settings.music_visualizer);
        assert!(st.cmds.contains(&Command::SaveSettings));
        window.input.clicked = Some((wid("preferences.music-visualizer"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(st.settings.music_visualizer);
        assert!(st.settings.island_lyrics_art);
        st.cmds.clear();
        window.input.clicked = Some((wid("preferences.lyrics-art"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(!st.settings.island_lyrics_art);
        assert!(st.cmds.contains(&Command::SaveSettings));
        window.input.clicked = Some((wid("preferences.lyrics-art"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(st.settings.island_lyrics_art);
        for (id,lyrics,scroll) in [("preferences.music-lyrics",false,true),("preferences.music-scroll",false,false),("preferences.music-lyrics",true,false),("preferences.music-scroll",true,true)] {
            st.cmds.clear();window.input.clicked=Some((wid(id),MouseButton::Left));window.draw(&mut st).unwrap();
            assert_eq!((st.settings.music_lyrics,st.settings.music_scroll_tracks),(lyrics,scroll));
            assert!(st.cmds.contains(&Command::SaveSettings));
        }
        st.cmds.clear();
        window.input.clicked = Some((wid("preferences.local"), MouseButton::Left));
        window.draw(&mut st).unwrap();
        assert!(st.settings.local_lyrics);
        assert!(st.cmds.contains(&Command::SaveSettings));
        assert!(!window.hits.iter().any(|hit|hit.id==wid("preferences.lyrics-file")));
        window.draw(&mut st).unwrap();
        assert!(window.max_scroll>0.0,"Music settings must make room for download options");
        window.message(WM_MOUSEWHEEL,WPARAM(((-360i16 as u16) as usize)<<16),LPARAM(0));
        window.draw(&mut st).unwrap();
        window.scroll=window.max_scroll;window.draw(&mut st).unwrap();
        assert!(window.scroll>0.0);
        assert!(window.hits.iter().any(|hit|hit.id==wid("preferences.download-folder")));
        st.cmds.clear();window.input.clicked=Some((wid("preferences.download-folder"),MouseButton::Left));window.draw(&mut st).unwrap();
        assert!(st.cmds.contains(&Command::ChooseLyricsDownloadDirectory));
        if let Some(dir)=&output {
            let (w,h,pixels,_,_)=window.selftest_capture(&mut st,Section::Music).unwrap();
            crate::png::save_rgba(dir.join("settings-music-downloads.png"),w as u32,h as u32,&crate::png::pbgra_to_rgba(&pixels)).unwrap();
        }
        window.input.clicked=Some((wid("preferences.lyrics-save"),MouseButton::Left));window.draw(&mut st).unwrap();
        assert!(!st.settings.lyrics_auto_save);
        window.input.clicked=Some((wid("preferences.lyrics-save"),MouseButton::Left));window.draw(&mut st).unwrap();
        assert!(st.settings.lyrics_auto_save);
        // Keyboard navigation can reach the same controls as the mouse.
        window.message(WM_KEYDOWN, WPARAM(VK_TAB.0 as usize), LPARAM(0));
        assert!(window.keyboard_focus.is_some());
        assert!(!window.hits.iter().any(|hit| hit.id == wid("preferences.minimize")));
        assert_eq!(unsafe { GetWindowLongPtrW(window.hwnd, GWL_STYLE) } as u32 & WS_MINIMIZEBOX.0, 0);
        window.message(WM_MOUSEHWHEEL, WPARAM(120usize << 16), LPARAM(0));
        window.draw(&mut st).unwrap();
        assert!(window.section == Section::Focus);
        window.message(WM_MOUSEHWHEEL, WPARAM(120usize << 16), LPARAM(0));
        window.draw(&mut st).unwrap();
        assert!(window.section == Section::Focus, "inertial packets in the same swipe must not skip sections");
        window.show();
        assert!(!unsafe { IsIconic(window.hwnd) }.as_bool());
        let hwnd = window.hwnd;
        drop(window);
        assert!(!unsafe { IsWindow(hwnd) }.as_bool());
        let reopened = SettingsWindow::new(HWND::default()).unwrap();
        assert!(unsafe { IsWindow(reopened.hwnd) }.as_bool());
    }
}



