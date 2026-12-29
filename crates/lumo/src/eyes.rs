use crate::{
    commands::Sound,
    gfx::{Canvas, Gfx, Image, ImageData, TextStyle, Weight},
    icons::Icon,
    services::{self, Services},
};
use lumo_core::{
    geom::{Color, Point, Rect},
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
    /// Idle seconds credited provisionally while waiting for the 60s pause threshold.
    credited_idle: f64,
    paused: bool,
}

impl Active {
    fn sample(&mut self, now: f64, idle: f64, video: bool) -> bool {
        let dt = self.last.replace(now).map_or(0.0, |t| (now - t).max(0.0));
        // Input timestamps only. Never inspect keys or pointer positions.
        let prev_idle = self.idle;
        let eff_idle = if video { 0.0 } else { idle.max(0.0) };
        self.idle = eff_idle;

        // Long absence (>= 5 min idle or >= 5 min sleep gap without video): reset session.
        if eff_idle >= 300.0
            || (!video && dt >= 300.0)
            || (!video && prev_idle + dt >= 300.0 && eff_idle < 1.0 && dt >= 60.0)
        {
            self.short = 0.0;
            self.total = 0.0;
            self.credited_idle = 0.0;
            self.paused = true;
            return false;
        }

        // Idle pause (>= 60 s without input): roll back the provisional idle window once.
        if eff_idle >= 60.0 {
            if !self.paused {
                let rollback = self.credited_idle.min(self.short);
                self.short -= rollback;
                self.total = (self.total - rollback).max(0.0);
                self.credited_idle = 0.0;
                self.paused = true;
            }
            return false;
        }

        if dt <= 0.0 {
            self.paused = false;
            return false;
        }

        // Just returned from a 1-5 min idle pause: resume cleanly on the next interval.
        if self.paused {
            self.paused = false;
            self.credited_idle = 0.0;
            return false;
        }

        // Cap any single delayed tick at 60s instead of dropping it entirely.
        let active = dt.min(60.0);
        self.short += active;
        self.total += active;
        if eff_idle > prev_idle {
            self.credited_idle = (self.credited_idle + active).min(eff_idle);
        } else {
            self.credited_idle = eff_idle;
        }
        true
    }

    fn next_interval(&self, cfg: &EyeSettings, ui_open: bool) -> f64 {
        if ui_open {
            return 1.0;
        }
        if self.paused {
            if self.idle >= 300.0 {
                return 15.0;
            }
            return (300.0 - self.idle).clamp(1.0, 5.0);
        }
        let mut rem = (cfg.minutes.max(1) as f64 * 60.0 - self.short).max(0.0);
        if cfg.long_after > 0 {
            rem = rem.min((cfg.long_after as f64 * 60.0 - self.total).max(0.0));
        }
        rem.clamp(0.25, 5.0)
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
    pub fn on_settings_changed(&mut self, cfg: &EyeSettings, now: f64) {
        if !cfg.enabled {
            *self = Self::default();
        } else {
            // Wake promptly so interval/toggle edits apply immediately.
            self.next = now;
        }
    }

    pub fn animating(&self, saver: bool) -> bool {
        if saver {
            return false;
        }
        self.rest
            .as_ref()
            .is_some_and(|r| r.closing.is_some() || r.fade_t < 1.0)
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
            left.max(0.0).ceil() as u32,
            self.active.paused || self.active.idle >= 60. || self.suspended.is_some(),
            self.rest.is_some(),
        )
    }

    pub fn tick(
        &mut self,
        now: f64,
        cfg: &mut EyeSettings,
        away: bool,
        saver: bool,
        eyes_ui_open: bool,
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
            self.next = now;
            if cfg.sound_start {
                services::sound::play(Sound::Chime);
            }
        }
        if self.rest.is_none() {
            if now < self.next {
                return false;
            }
            let mut info = LASTINPUTINFO {
                cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
                self.next = now + 5.0;
                return false;
            }
            let idle = idle_seconds(unsafe { GetTickCount() }, info.dwTime);
            let video = services::media::VIDEO_PLAYING.load(std::sync::atomic::Ordering::Relaxed);
            let _ = self.active.sample(now, idle, video);
            let long = cfg.long_after > 0 && self.active.total >= cfg.long_after as f64 * 60.;
            if !long && self.active.short < cfg.minutes.max(1) as f64 * 60. {
                self.next = now + self.active.next_interval(cfg, eyes_ui_open);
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
        // GWLP_USERDATA: -1 counting down, 0 ready, 1 Continue, 2 Turn off (Exit), 3 Skip this break.
        let choice = unsafe { GetWindowLongPtrW(o.hwnd, GWLP_USERDATA) };
        if choice > 0 && r.closing.is_none() && (choice == 2 || choice == 3 || left == 0.) {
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
                // A skipped long break must not immediately trigger again.
                if r.long {
                    self.active.total = 0.;
                }
                self.active.last = None;
                self.active.idle = 0.;
                self.active.credited_idle = 0.;
                self.active.paused = false;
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
                // Reuse the app wakeup only while the break is visible.
                // Limit the slow aurora to 20 fps and stop it in battery saver.
                let until_second = if left.fract() == 0. { 1. } else { left.fract() };
                if saver {
                    until_second.max(0.02)
                } else {
                    until_second.min(1. / FPS).max(0.01)
                }
            } else {
                3600.
            };
        let alpha = (t * t * (3. - 2. * t)) as f32;
        if let Err(e) = o.draw(alpha, left, r, saver) {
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
            if if r.long { cfg.sound_long } else { cfg.sound_rest } {
                services::sound::play(Sound::Chime);
            }
            r.started = true;
        }
        false
    }
}

// Coordinates are relative to the top centre of the monitor, in DIPs.
const HEIGHT: f32 = 420.;
const ACTION: Rect = Rect::new(-150., 202., 124., 40.);
const DISABLE: Rect = Rect::new(-12., 202., 162., 40.);
const FPS: f64 = 20.;

fn overlay_bounds(monitor: RECT, scale: f32) -> (RECT, f32) {
    let w = (monitor.right - monitor.left) as f32;
    let h = (monitor.bottom - monitor.top) as f32;
    let zoom = scale.min(w / 540.).min(h / HEIGHT);
    let bottom = monitor.top + (HEIGHT * zoom).round() as i32;
    (RECT { bottom, ..monitor }, zoom)
}

fn button_at(p: Point, state: isize) -> isize {
    if state > 0 {
        return 0;
    }
    if ACTION.contains(p) {
        if state == 0 {
            1
        } else {
            3
        }
    } else if DISABLE.contains(p) {
        2
    } else {
        0
    }
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn fade(y: f32) -> f32 {
    1. - smooth((y - 168.) / (HEIGHT - 168.))
}

// Build two soft, half-resolution textures once per break. Panning the transparent
// curtain independently keeps the horizon stationary and the text easy to read.
struct Sky {
    night: Image,
    lights: Image,
}

impl Sky {
    fn new(width: f32) -> Self {
        let cols = (width / 2.).ceil() as usize;
        let rows = HEIGHT as usize / 2;
        let mut night = vec![0; cols * rows * 4];
        let mut lights = vec![0; (cols + 64) * 128 * 4];
        for i in 0..cols + 64 {
            let x = i as f32 * 2. - width / 2.;
            let u = x / width;
            let side = smooth((x.abs() - 92.) / 320.);
            let ridge = |k: f32| {
                221. + k * 26. - 248. * u.abs()
                    + 16. * (u * 32. + k * 5.).sin()
                    + 7. * (x * 0.052 + k).sin()
                    + 2. * (x * 0.21 + k).cos()
            };
            let peaks = [ridge(0.), ridge(1.), ridge(2.)];
            if i < cols {
                for j in 0..rows {
                    let y = j as f32 * 2.;
                    let haze = side * smooth(y / 165.);
                    let mut rgb = [9. + 28. * haze, 16. + 67. * haze, 38. + 63. * haze];
                    for (peak, tint) in peaks
                        .iter()
                        .zip([[26., 57., 77.], [17., 38., 59.], [8., 21., 39.]])
                    {
                        let f = smooth((y - peak) / 3.) * side;
                        for k in 0..3 {
                            rgb[k] += (tint[k] - rgb[k]) * f;
                        }
                    }
                    let a = fade(y);
                    let p = (j * cols + i) * 4;
                    night[p..p + 4].copy_from_slice(&[
                        (rgb[2] * a).round() as u8,
                        (rgb[1] * a).round() as u8,
                        (rgb[0] * a).round() as u8,
                        (255. * a).round() as u8,
                    ]);
                }
            }
            let x = x - 64.;
            let u = x / width;
            let intensity = smooth((x.abs() - 48.) / 292.);
            let edge = 74. + 36. * (u * 14. + 0.45).sin() + 14. * (u * 34.).cos() + 6. * (u * 55.).sin();
            let hue = 0.5 + 0.5 * (u * 17. + 0.7).cos();
            let rays = 0.9 + 0.065 * (x * 0.132).sin() + 0.035 * (x * 0.69).sin();
            for j in 0..128 {
                let d = edge - j as f32 * 2.;
                let glow = |v: f32| 1. / (1. + v * v);
                let band = 0.40 * glow(d / if d > 0. { 46. } else { 9. })
                    + 0.18 * glow((d - 7.) / 6.)
                    + 0.25 * glow((d + 26.) / 40.);
                let a = intensity * rays * band * smooth((128 - j) as f32 / 52.);
                let p = (j * (cols + 64) + i) * 4;
                lights[p..p + 4].copy_from_slice(&[
                    ((213. + 42. * hue) * a) as u8,
                    ((223. - 115. * hue) * a) as u8,
                    ((44. + 90. * hue) * a) as u8,
                    (255. * a) as u8,
                ]);
            }
        }
        Self {
            night: ImageData::new(cols as u32, rows as u32, night),
            lights: ImageData::new((cols + 64) as u32, 128, lights),
        }
    }

    fn draw(&self, c: &mut Canvas, w: f32, t: f32) {
        c.image(&self.night, Rect::new(0., 0., w, HEIGHT), 0.);
        let drift = (t * 0.32).sin() * 49.;
        c.image(
            &self.lights,
            Rect::new(drift - 64., -12. + (t * 0.55).sin() * 10., w + 128., 256.),
            0.,
        );
        for i in 1..=(w / 8.) as usize {
            let n = i as f32;
            let x = (n * 0.618034).fract() * w;
            let y = (n * 0.754878).fract() * (168. - 158. * (x / w - 0.5).abs());
            if (x - w / 2.).abs() < 112. + y * 0.82 {
                continue;
            }
            let pulse = 0.55 + 0.32 * (t * 1.2 + n * 13.).sin();
            let p = Point::new(x, y);
            c.fill_circle(p, 0.48 + 0.52 * (n * 0.39).fract(), Color::white(pulse));
            if i % 17 == 0 {
                c.fill_radial_glow(p, 10., Color::hex(0xB3F8F9).mul_alpha(pulse * 0.52));
                c.line(
                    Point::new(x, y - 3.),
                    Point::new(x, y + 3.),
                    Color::white(pulse),
                    0.8,
                );
                c.line(
                    Point::new(x - 2., y),
                    Point::new(x + 2., y),
                    Color::white(pulse),
                    0.8,
                );
            }
        }
    }
}

fn draw_break(c: &mut Canvas, secs: u32, progress: f32, long: bool, t: f32) {
    let ready = secs == 0;
    let mint = Color::hex(0x95F5DE);
    let sun = Point::new(0., 67.);
    let breath = (t * 0.88).sin() * 0.5 + 0.5;
    c.fill_radial_glow(sun, 86. + 21. * breath, mint.mul_alpha(0.12 + 0.1 * breath));
    c.stroke_circle(sun, 48. + 10. * breath, mint.mul_alpha(0.13 * (1. - breath)), 1.);
    c.fill_circle(sun, 42., Color::hex(0x0E2033));
    c.ring(sun, 43., 2.8, progress, Color::white(0.2), mint);
    if ready {
        c.icon(Icon::Check, Rect::from_center(sun, 36., 36.), mint);
    } else {
        let angle = progress * std::f32::consts::TAU;
        let p = Point::new(43. * angle.sin(), sun.y - 43. * angle.cos());
        c.fill_radial_glow(p, 13., mint.mul_alpha(0.76));
        c.fill_circle(p, 3.5, Color::white(1.));
        let clock = format!("{:02}:{:02}", secs / 60, secs % 60);
        c.text(
            &clock,
            Rect::from_center(sun, 84., 36.),
            &TextStyle::new(22.)
                .weight(Weight::Semibold)
                .center()
                .color(Color::white(1.)),
        );
    }
    let (title, note) = if ready {
        ("Welcome back", "Take a breath. Continue whenever you’re ready.")
    } else if long {
        (
            "Time to unwind",
            "Step away for a while. Stretch gently and relax your shoulders.",
        )
    } else {
        (
            "Rest your eyes",
            "Look at something at least 6 m (20 ft) away. Blink gently.",
        )
    };
    c.text(
        title,
        Rect::new(-260., 117., 520., 42.),
        &TextStyle::new(31.)
            .weight(Weight::Semibold)
            .center()
            .color(Color::white(1.)),
    );
    c.text(
        note,
        Rect::new(-260., 161., 520., 24.),
        &TextStyle::new(15.).center().color(Color::hex(0xD4E3F1)),
    );
    c.fill_rrect(ACTION, 20., if ready { mint } else { Color::white(0.1) });
    if !ready {
        c.stroke_rrect(ACTION, 20., Color::white(0.32), 1.);
    }
    c.text(
        if ready { "Continue" } else { "Skip break" },
        ACTION,
        &TextStyle::new(14.)
            .weight(Weight::Semibold)
            .center()
            .color(if ready {
                Color::hex(0x102132)
            } else {
                Color::white(1.)
            }),
    );
    c.fill_rrect(DISABLE, 20., Color::white(0.055));
    c.text(
        "Turn off reminders",
        DISABLE,
        &TextStyle::new(14.).center().color(Color::hex(0xC0CFDF)),
    );
}

struct Overlay {
    bounds: RECT,
    hwnd: HWND,
    gfx: Gfx,
    monitor: RECT,
    scale: f32,
    sky: Sky,
    paint: Option<(u32, u32, u32)>,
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
        let pos = Point::new(
            ((p.x - rect.left) as f32 - (rect.right - rect.left) as f32 / 2.) * HEIGHT
                / (rect.bottom - rect.top) as f32,
            (p.y - rect.top) as f32 * HEIGHT / (rect.bottom - rect.top) as f32,
        );
        let action = button_at(pos, GetWindowLongPtrW(h, GWLP_USERDATA));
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
            let (bounds, zoom) = overlay_bounds(monitor, scale);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                name,
                w!("Eye protector"),
                WS_POPUP,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                None,
                None,
                instance,
                None,
            )?;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, -1);
            let gfx = match Gfx::static_window(zoom * 96., hwnd) {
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
                bounds,
                scale,
                sky: Sky::new((bounds.right - bounds.left) as f32 / zoom),
                paint: None,
            })
        }
    }
    fn draw(&mut self, alpha: f32, left: f64, r: &Rest, saver: bool) -> Result<()> {
        let secs = left.ceil() as u32;
        let elapsed = if saver { 0. } else { (r.duration - left).max(0.) };
        let frame = (elapsed * FPS).round() as u32;
        let key = (secs, alpha.to_bits(), frame);
        if self.paint == Some(key) {
            return Ok(());
        }
        let width = self.bounds.right - self.bounds.left;
        let height = self.bounds.bottom - self.bounds.top;
        self.gfx.set_surface(width, height)?;
        let mut c = self.gfx.begin(RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        })?;
        let progress = (1. - left / r.duration).clamp(0., 1.) as f32;
        let w = width as f32 / c.scale();
        let t = elapsed as f32;
        c.set_alpha(alpha);
        self.sky.draw(&mut c, w, t);
        c.translate(w / 2., 0.);
        draw_break(&mut c, secs, progress, r.long, t);
        if secs == 0 && unsafe { GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) } < 0 {
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            }
        }
        drop(c);
        self.gfx.end()?;
        self.gfx.present(self.bounds.left, self.bounds.top)?;
        if self.paint.is_none() {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.bounds.left,
                    self.bounds.top,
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
            right: -28464,
            bottom: -29136,
        };
        let mut overlay = Overlay::new(bounds, 1.).unwrap();
        let mut rest = Rest {
            start: 0.,
            duration: 20.,
            long: false,
            closing: None,
            started: true,
            paused: false,
            fade_t: 1.0,
        };
        overlay.draw(0.5, 20., &rest, false).unwrap();
        const WIDTH: usize = 1536;
        if let Some(path) = std::env::var_os("LUMO_EYES_FRAMES") {
            use std::io::Write;
            let mut frames = std::fs::File::create(path).unwrap();
            for i in 0..160 {
                overlay.gfx.request_capture(RECT {
                    left: 0,
                    top: 0,
                    right: WIDTH as i32,
                    bottom: HEIGHT as i32,
                });
                overlay.draw(1., 20. - i as f64 / FPS, &rest, false).unwrap();
                let pixels = overlay.gfx.take_capture();
                assert_eq!(pixels.len(), WIDTH * HEIGHT as usize * 4);
                frames.write_all(&pixels).unwrap();
            }
        }
        for left in [12, 719, 0] {
            rest.long = left > 20;
            rest.duration = if rest.long { 900. } else { 20. };
            overlay.gfx.request_capture(RECT {
                left: 0,
                top: 0,
                right: WIDTH as i32,
                bottom: HEIGHT as i32,
            });
            overlay.draw(1., left as f64, &rest, false).unwrap();
            let pixels = overlay.gfx.take_capture();
            assert_eq!(pixels.len(), WIDTH * HEIGHT as usize * 4);
            for x in [0, WIDTH / 2, WIDTH - 1] {
                let opacity = |y: usize| pixels[(y * WIDTH + x) * 4 + 3];
                assert!(opacity(0) > 245 && opacity(419) < 3);
                assert!(opacity(250) > opacity(310) && opacity(310) > opacity(370));
            }
            if let Some(dir) = std::env::var_os("LUMO_EYES_QA") {
                crate::png::save_rgba(
                    std::path::PathBuf::from(dir).join(format!("break-{left}.png")),
                    WIDTH as u32,
                    HEIGHT as u32,
                    &crate::png::pbgra_to_rgba(&pixels),
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn break_actions_match_the_visible_buttons() {
        assert_eq!(button_at(ACTION.center(), -1), 3);
        assert_eq!(button_at(ACTION.center(), 0), 1);
        assert_eq!(button_at(ACTION.center(), 3), 0);
        for state in [-1, 0] {
            assert_eq!(button_at(DISABLE.center(), state), 2);
            assert_eq!(button_at(Point::new(518., 95.), state), 0);
            assert_eq!(button_at(Point::new(-18., 205.), state), 0);
        }
        for scale in [1., 1.25, 1.5, 2.] {
            let monitor = RECT {
                left: -1080,
                top: -100,
                right: 0,
                bottom: 700,
            };
            let (b, _) = overlay_bounds(monitor, scale);
            assert_eq!(
                (b.left, b.top, b.right),
                (monitor.left, monitor.top, monitor.right)
            );
            assert!(b.top >= monitor.top && b.bottom <= monitor.bottom);
            assert!((b.left + b.right - monitor.left - monitor.right).abs() <= 1);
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
        assert_eq!((cfg.seconds, cfg.long_after, cfg.long_minutes), (20, 120, 15));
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
        let mut cfg = EyeSettings {
            enabled: true,
            ..Default::default()
        };
        let monitor = RECT {
            left: -30000,
            top: -30000,
            right: -29040,
            bottom: -29720,
        };
        p.test_break(10.0);
        let _ = p.tick(10.1, &mut cfg, false, true, false, monitor, 1.0, None);
        assert!(!p.animating(true));
        if let Some(o) = p.overlay.as_ref() {
            assert_eq!(unsafe { GetWindowLongPtrW(o.hwnd, GWLP_USERDATA) }, -1);
            unsafe {
                SetWindowLongPtrW(o.hwnd, GWLP_USERDATA, 2);
            }
        }
        let exited = p.tick(10.2, &mut cfg, false, true, false, monitor, 1.0, None);
        if p.overlay.is_none() {
            assert!(exited);
            assert!(!cfg.enabled);
        }
    }

    #[test]
    fn delayed_tick_and_adaptive_intervals_work_efficiently() {
        let cfg = EyeSettings::default();
        let mut a = Active::default();
        assert!(!a.sample(0.0, 0.0, false));
        // A 70s delayed tick caps cleanly at 60s instead of dropping all progress.
        assert!(a.sample(70.0, 0.0, false));
        assert_eq!(a.short, 60.0);
        // Background wakes sleep up to 5s when far from the break.
        assert_eq!(a.next_interval(&cfg, false), 5.0);
        // Settings UI open keeps live 1s countdown cadence.
        assert_eq!(a.next_interval(&cfg, true), 1.0);
        // Nearly due break wakes accurately right at the deadline.
        a.short = cfg.minutes as f64 * 60.0 - 1.5;
        assert!((a.next_interval(&cfg, false) - 1.5).abs() < 1e-6);
        // Long idle pauses and sleeps at 15s.
        a.sample(400.0, 320.0, false);
        assert_eq!((a.short, a.total, a.paused), (0.0, 0.0, true));
        assert_eq!(a.next_interval(&cfg, false), 15.0);
    }

    #[test]
    fn skipping_a_long_break_does_not_reopen_it() {
        let mut p = Protector::default();
        let mut cfg = EyeSettings {
            enabled: true,
            long_after: 60,
            ..Default::default()
        };
        let monitor = RECT {
            left: -30000,
            top: -30000,
            right: -29040,
            bottom: -29720,
        };
        p.active.total = 3600.;
        p.tick(10., &mut cfg, false, true, false, monitor, 1., None);
        assert!(p.rest.as_ref().unwrap().long);
        unsafe {
            SetWindowLongPtrW(p.overlay.as_ref().unwrap().hwnd, GWLP_USERDATA, 3);
        }
        p.tick(10.1, &mut cfg, false, true, false, monitor, 1., None);
        p.tick(12., &mut cfg, false, true, false, monitor, 1., None);
        assert!(cfg.enabled && p.rest.is_none());
    }

    #[test]
    fn skip_dismisses_break_without_disabling_protector() {
        let mut p = Protector::default();
        let mut cfg = EyeSettings {
            enabled: true,
            ..Default::default()
        };
        let monitor = RECT {
            left: -30000,
            top: -30000,
            right: -29040,
            bottom: -29720,
        };
        p.test_break(10.0);
        let _ = p.tick(10.1, &mut cfg, false, true, false, monitor, 1.0, None);
        if let Some(o) = p.overlay.as_ref() {
            unsafe {
                SetWindowLongPtrW(o.hwnd, GWLP_USERDATA, 3);
            }
        }
        let exited = p.tick(10.2, &mut cfg, false, true, false, monitor, 1.0, None);
        assert!(!exited);
        assert!(cfg.enabled, "Skip must keep Eye protector enabled");
        assert!(p.rest.is_none());
    }
}
