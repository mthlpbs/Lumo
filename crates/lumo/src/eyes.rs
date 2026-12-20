use crate::{
    commands::Sound,
    gfx::{Gfx, TextStyle, Weight},
    services::{self, Services},
};
use lumo_core::{
    geom::{Color, Rect},
    settings::EyeSettings,
};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, SystemInformation::GetTickCount},
        UI::{
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            WindowsAndMessaging::*,
        },
    },
};

#[derive(Default)]
struct Active {
    short: f64,
    total: f64,
    last: Option<f64>,
    idle: f64,
}
impl Active {
    fn sample(&mut self, now: f64, idle: f64, video: bool) -> bool {
        let dt = self.last.replace(now).map_or(0., |t| (now - t).max(0.));
        // Input timestamps only. Never inspect keys or pointer positions.
        let previous = self.idle;
        self.idle = if video { 0. } else { idle };
        if self.idle >= 300. || dt >= 300. || (previous + dt >= 300. && self.idle < 1.) {
            self.short = 0.;
            self.total = 0.;
            return false;
        }
        // Keep a provisional minute for reading. Once Windows reports a full
        // idle minute, rewind to the last input and wait for activity.
        if dt == 0. || dt > 65. {
            return false;
        }
        if self.idle >= 60. {
            if previous < 60. {
                let rollback = previous.min(self.short);
                self.short -= rollback;
                self.total = (self.total - rollback).max(0.);
            }
            return false;
        }
        if previous >= 60. {
            return false;
        }
        let active = dt;
        self.short += active;
        self.total += active;
        true
    }
}
#[derive(Default)]
pub struct Protector {
    active: Active,
    rest: Option<Rest>,
    overlay: Option<Overlay>,
    pub next: f64,
    suspended: Option<f64>,
    enabled: bool,
}
struct Rest {
    start: f64,
    duration: f64,
    long: bool,
    closing: Option<(f64, bool)>,
    started: bool,
    paused: bool,
    fade_t: f64,
}

fn idle_seconds(now_tick: u32, last_input_tick: u32) -> f64 {
    (now_tick.wrapping_sub(last_input_tick) as i32).max(0) as f64 / 1000.0
}

impl Protector {
    pub fn animating(&self, saver: bool) -> bool {
        if saver {
            return false;
        }
        self.rest.as_ref().is_some_and(|r| r.closing.is_some() || r.fade_t < 1.0)
    }

    pub fn test_break(&mut self, now: f64) {
        if self.rest.is_none() {
            self.rest = Some(Rest {
                start: now,
                duration: 5.,
                long: false,
                closing: None,
                started: false,
                paused: false,
                fade_t: 0.0,
            });
            self.next = now;
        }
    }
    pub fn status(&self, cfg: &EyeSettings) -> (u32, bool, bool) {
        let mut left = cfg.minutes.max(1) as f64 * 60. - self.active.short;
        if cfg.long_after > 0 {
            left = left.min(cfg.long_after as f64 * 60. - self.active.total);
        }
        (
            left.ceil() as u32,
            self.active.idle >= 60. || self.suspended.is_some(),
            self.rest.is_some(),
        )
    }

    pub fn tick(
        &mut self,
        now: f64,
        cfg: &mut EyeSettings,
        away: bool,
        saver: bool,
        monitor: RECT,
        scale: f32,
        services: Option<&Services>,
    ) -> bool {
        if !cfg.enabled {
            if self.enabled {
                *self = Self::default();
            }
            return false;
        }
        if away {
            self.suspended.get_or_insert(now);
            self.overlay = None;
            return false;
        }
        if let Some(t) = self.suspended.take() {
            if now - t >= 300. {
                self.active = Active::default();
            }
            self.active.last = None;
            self.next = 0.;
        }
        if !self.enabled {
            self.enabled = true;
            if cfg.sound_start {
                services::sound::play(Sound::Chime);
            }
        }
        if self.rest.is_none() {
            if now < self.next {
                return false;
            }
            // One sample per second only while enabled, using the app's wake timer.
            self.next = now + 1.;
            let mut info = LASTINPUTINFO {
                cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
                return false;
            }
            let idle = idle_seconds(unsafe { GetTickCount() }, info.dwTime);
            let video = services::media::VIDEO_PLAYING.load(std::sync::atomic::Ordering::Relaxed);
            if !self.active.sample(now, idle, video) {
                return false;
            }
            let long = cfg.long_after > 0 && self.active.total >= cfg.long_after as f64 * 60.;
            if !long && self.active.short < cfg.minutes.max(1) as f64 * 60. {
                return false;
            }
            let duration = if long {
                cfg.long_minutes.clamp(1, 60) as f64 * 60.
            } else {
                cfg.seconds.clamp(1, 300) as f64
            };
            self.rest = Some(Rest {
                start: now,
                duration,
                long,
                closing: None,
                started: false,
                paused: false,
                fade_t: if saver { 1.0 } else { 0.0 },
            });
        }
        let r = self.rest.as_mut().unwrap();
        if self
            .overlay
            .as_ref()
            .is_some_and(|o| o.monitor != monitor || o.scale != scale)
        {
            self.overlay = None;
        }
        if self.overlay.is_none() {
            match Overlay::new(monitor, scale) {
                Ok(o) => self.overlay = Some(o),
                Err(e) => crate::pwarn!("eye protector overlay create failed: {e}"),
            }
        }
        let Some(o) = self.overlay.as_mut() else {
            self.next = now + 1.;
            return false;
        };
        let left = (r.start + r.duration - now).max(0.);
        let choice = unsafe { GetWindowLongPtrW(o.hwnd, GWLP_USERDATA) };
        if choice > 0 && r.closing.is_none() && (choice == 2 || left == 0.) {
            r.closing = Some((now, choice == 2));
        }
        let t = if let Some((at, exit)) = r.closing {
            let fade_done = if saver { now - at >= 0.0 } else { now - at >= 0.28 };
            if fade_done {
                if !exit && r.paused {
                    if let Some(s) = services {
                        s.eye_break(false);
                    }
                }
                if !exit && cfg.sound_start {
                    services::sound::play(Sound::Chime);
                }
                if r.duration != 5. {
                    self.active.short = 0.;
                }
                if r.long {
                    self.active.total = 0.;
                }
                self.active.last = None;
                self.active.idle = 0.;
                self.rest = None;
                self.overlay = None;
                self.next = now + 1.;
                if exit {
                    cfg.enabled = false;
                    *self = Self::default();
                }
                return exit;
            }
            if saver {
                0.0
            } else {
                (1. - (now - at).max(0.0) / 0.28).clamp(0.0, 1.0)
            }
        } else if saver {
            1.0
        } else {
            ((now - r.start).max(0.0) / 0.55).clamp(0.0, 1.0)
        };
        r.fade_t = t;
        let anim = !saver && (t < 1. || r.closing.is_some());
        self.next = now
            + if anim {
                0.016
            } else if left > 0. {
                left.fract().max(0.02)
            } else {
                3600.
            };
        let alpha = (t * t * (3. - 2. * t)) as f32;
        if let Err(e) = o.draw(alpha, left, r) {
            crate::pwarn!("eye protector overlay draw failed: {e}");
            self.overlay = None;
            self.next = now + 1.;
            return false;
        }
        if !r.started {
            if cfg.pause_video {
                if let Some(s) = services {
                    s.eye_break(true);
                    r.paused = true;
                }
            }
            if if r.long {
                cfg.sound_long
            } else {
                cfg.sound_rest
            } {
                services::sound::play(Sound::Chime);
            }
            r.started = true;
        }
        false
    }
}

struct Overlay {
    hwnd: HWND,
    gfx: Gfx,
    monitor: RECT,
    scale: f32,
    paint: Option<(u32, u32)>,
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    if msg == WM_LBUTTONDOWN {
        return LRESULT(0);
    }
    if msg == WM_NCHITTEST || msg == WM_LBUTTONUP {
        let mut rect = RECT::default();
        let _ = GetWindowRect(h, &mut rect);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let scale = (rect.bottom - rect.top) as f32 / 280.;
        let x = (p.x - (rect.left + rect.right) / 2) as f32 / scale;
        let y = (p.y - rect.top) as f32 / scale;
        let action = if (148.0..=186.0).contains(&y) {
            if (-126.0..=12.0).contains(&x) && GetWindowLongPtrW(h, GWLP_USERDATA) == 0 {
                1
            } else if (24.0..=126.0).contains(&x) {
                2
            } else {
                0
            }
        } else {
            0
        };
        if msg == WM_NCHITTEST {
            return LRESULT(if action > 0 {
                HTCLIENT as isize
            } else {
                HTTRANSPARENT as isize
            });
        }
        if action > 0 {
            SetWindowLongPtrW(h, GWLP_USERDATA, action);
            crate::app::with_app(|a| a.request_frame());
        }
        return LRESULT(0);
    }
    DefWindowProcW(h, msg, wp, lp)
}
impl Overlay {
    fn new(monitor: RECT, scale: f32) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let name = w!("Lumo.EyeRest");
            let _ = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                lpszClassName: name,
                hCursor: LoadCursorW(None, IDC_HAND)?,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                name,
                w!("Eye protector"),
                WS_POPUP,
                monitor.left,
                monitor.top,
                monitor.right - monitor.left,
                (280. * scale).round() as i32,
                None,
                None,
                instance,
                None,
            )?;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, -1);
            let gfx = match Gfx::static_window(scale * 96., hwnd) {
                Ok(g) => g,
                Err(e) => {
                    let _ = DestroyWindow(hwnd);
                    return Err(e);
                }
            };
            Ok(Self {
                hwnd,
                gfx,
                monitor,
                scale,
                paint: None,
            })
        }
    }
    fn draw(&mut self, alpha: f32, left: f64, r: &Rest) -> Result<()> {
        let secs = left.ceil() as u32;
        let key = (secs, alpha.to_bits());
        if self.paint == Some(key) {
            return Ok(());
        }
        let width = self.monitor.right - self.monitor.left;
        let height = (280. * self.scale).round() as i32;
        self.gfx.set_surface(width, height)?;
        let mut c = self.gfx.begin(RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        })?;
        let w = width as f32 / self.scale;
        let x = w / 2.;
        c.set_alpha(alpha);
        let bg = Color::hex(0x000000);
        let mint = Color::hex(0xA5F2D5);
        c.fill_rect(Rect::new(0., 0., w, 188.), bg.mul_alpha(0.96));
        c.fill_path_fade(
            &crate::pill::shape::segments(Rect::new(0., 188., w, 92.), 0.),
            bg,
            188.,
            280.,
            0.96 * alpha,
            0.,
        );
        let line = |y, h| Rect::new(0., y, w, h);
        let title = if secs == 0 {
            "Ready when you are"
        } else if r.long {
            "Take a little time away"
        } else {
            "Let your eyes rest"
        };
        c.text(
            title,
            line(24., 38.),
            &TextStyle::new(26.)
                .weight(Weight::Semibold)
                .color(Color::white(1.))
                .center(),
        );
        let note = if secs == 0 {
            "Continue to start another session, or exit to turn reminders off."
        } else if r.long {
            "Step away from the screen. Relax your shoulders and blink gently."
        } else {
            "Look at something at least 6 metres (20 feet) away. Blink naturally."
        };
        c.text(
            note,
            line(66., 26.),
            &TextStyle::new(15.).color(Color::white(0.86)).center(),
        );
        let track = Rect::new(x - 126., 112., 252., 4.);
        c.fill_rrect(track, 2., Color::white(0.15));
        c.fill_rrect(
            Rect::new(
                track.x,
                track.y,
                track.w * (1. - left / r.duration) as f32,
                4.,
            ),
            2.,
            mint,
        );
        if secs == 0 && unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } < 0 {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
        }
        for (bx, bw, label, primary) in [
            (
                x - 126.,
                138.,
                if secs == 0 {
                    "Continue".to_owned()
                } else {
                    format!("{:02}:{:02}", secs / 60, secs % 60)
                },
                true,
            ),
            (x + 24., 102., "Exit".into(), false),
        ] {
            let b = Rect::new(bx, 148., bw, 38.);
            let ready = primary && secs == 0;
            c.fill_rrect(
                b,
                19.,
                if ready {
                    mint
                } else {
                    Color::white(if primary { 0.045 } else { 0.12 })
                },
            );
            c.text(
                &label,
                b,
                &TextStyle::new(15.)
                    .weight(Weight::Semibold)
                    .center()
                    .color(if ready {
                        bg
                    } else if primary {
                        mint
                    } else {
                        Color::white(0.94)
                    }),
            );
        }
        drop(c);
        self.gfx.end()?;
        self.gfx.present(self.monitor.left, self.monitor.top)?;
        if self.paint.is_none() {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.monitor.left,
                    self.monitor.top,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        self.paint = Some(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "renders native layered window offscreen"]
    fn native_break_preview() {
        let bounds = RECT {
            left: -30000,
            top: -30000,
            right: -29040,
            bottom: -29720,
        };
        let mut overlay = Overlay::new(bounds, 1.).unwrap();
        let rest = Rest {
            start: 0.,
            duration: 20.,
            long: false,
            closing: None,
            started: true,
            paused: false,
            fade_t: 1.0,
        };
        for left in [12, 0] {
            overlay.gfx.request_capture(RECT {
                left: 0,
                top: 0,
                right: 960,
                bottom: 280,
            });
            overlay.draw(1., left as f64, &rest).unwrap();
            let pixels = overlay.gfx.take_capture();
            assert_eq!(pixels.len(), 960 * 280 * 4);
            assert!(pixels[3] > 220 && pixels[pixels.len() - 1] < 10);
            if let Some(dir) = std::env::var_os("LUMO_EYES_QA") {
                crate::png::save_rgba(
                    std::path::PathBuf::from(dir).join(format!("break-{left}.png")),
                    960,
                    280,
                    &crate::png::pbgra_to_rgba(&pixels),
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn activity_freezes_resumes_and_resets() {
        let mut a = Active::default();
        for i in 0..=30 {
            a.sample(i as f64, 0., false);
        }
        assert_eq!(a.short, 30.);
        for i in 1..=60 {
            a.sample(30. + i as f64, i as f64, false);
        }
        assert_eq!(a.short, 30.);
        a.sample(91., 0., false);
        a.sample(92., 0., false);
        assert_eq!(a.short, 31.);
        for i in 1..=300 {
            a.sample(92. + i as f64, i as f64, false);
        }
        assert_eq!((a.short, a.total), (0., 0.));
    }
    #[test]
    fn reading_with_sparse_input_reaches_break() {
        let mut a = Active::default();
        for i in 0..=1200 {
            a.sample(i as f64, (i % 45) as f64, false);
        }
        assert_eq!(a.short, 1200.);
    }
    #[test]
    fn passive_video_and_quiet_defaults() {
        let mut a = Active::default();
        for i in 0..=1200 {
            a.sample(i as f64, i as f64, true);
        }
        let cfg = EyeSettings::default();
        assert_eq!(a.short, 60. * cfg.minutes as f64);
        assert_eq!(
            (cfg.seconds, cfg.long_after, cfg.long_minutes),
            (20, 120, 15)
        );
        assert!(!cfg.enabled && !cfg.sound_start && !cfg.sound_rest && !cfg.sound_long);
    }

    #[test]
    fn idle_seconds_clamps_negative_tick_skew() {
        assert_eq!(idle_seconds(1000, 1015), 0.0);
        assert_eq!(idle_seconds(6000, 1000), 5.0);
        assert_eq!(idle_seconds(100, u32::MAX - 99), 0.2);
    }

    #[test]
    fn protector_handles_saver_mode_without_animating() {
        let mut p = Protector::default();
        let mut cfg = EyeSettings { enabled: true, ..Default::default() };
        let monitor = RECT { left: -30000, top: -30000, right: -29040, bottom: -29720 };
        p.test_break(10.0);
        let _ = p.tick(10.1, &mut cfg, false, true, monitor, 1.0, None);
        assert!(!p.animating(true));
        if let Some(o) = p.overlay.as_ref() {
            assert_eq!(unsafe { GetWindowLongPtrW(o.hwnd, GWLP_USERDATA) }, -1);
            unsafe { SetWindowLongPtrW(o.hwnd, GWLP_USERDATA, 2); }
        }
        let exited = p.tick(10.2, &mut cfg, false, true, monitor, 1.0, None);
        if p.overlay.is_none() {
            assert!(exited);
            assert!(!cfg.enabled);
        }
    }
}
