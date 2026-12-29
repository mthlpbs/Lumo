//! Native Windows 11 Composition backdrop materials
//! clipped to the exact animated island silhouette.
//!
//! Zero overhead when `Effect::Default` is active: the `DispatcherQueue`,
//! `Compositor`, and backdrop brushes are created lazily on first use.
//! When a native material is unavailable (Windows transparency off, older
//! Windows build without Mica wallpaper brush, software renderer, or
//! composition error), this module reports an explicit fallback reason so the
//! UI can tell the user honestly instead of faking it silently.

use crate::gfx::notch_segments;
use crate::pill;
use lumo_core::geom::{Color, Rect};
use lumo_core::settings::Effect;
use std::cell::RefCell;
use windows::core::{implement, w, Interface, Result as WinResult, GUID, HSTRING, PCWSTR};
use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource};
use windows::Graphics::IGeometrySource2D;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBrush, CompositionEffectSourceParameter, CompositionGeometricClip,
    CompositionPath, CompositionPathGeometry, CompositionStretch, Compositor, ContainerVisual,
    SpriteVisual,
};
use windows::UI::ViewManagement::UISettings;
use windows::Win32::Foundation::{E_INVALIDARG, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD;
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory, ID2D1Geometry, CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation,
    D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
    D2D1_GAUSSIANBLUR_PROP_BORDER_MODE, D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION,
    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_SATURATION_PROP_SATURATION,
};
use windows::Win32::Graphics::Dxgi::IDXGISwapChain1;
use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_DESKTOP};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::WinRT::Composition::{ICompositorDesktopInterop, ICompositorInterop};
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    IGeometrySource2DInterop, IGeometrySource2DInterop_Impl, IGraphicsEffectD2D1Interop,
    IGraphicsEffectD2D1Interop_Impl, GRAPHICS_EFFECT_PROPERTY_MAPPING,
    GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTAT_COM_STA,
    DQTYPE_THREAD_CURRENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

/// Exact silhouette shape of the island in DIPs for backdrop clipping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IslandShape {
    Hidden,
    Notch {
        body: Rect,
        radius: f32,
        shoulder: f32,
    },
    Pill {
        body: Rect,
        radius: f32,
    },
}

/// Current state of the native backdrop material.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackdropStatus {
    /// `Effect::Default` is active; no backdrop material is used.
    Inactive,
    /// Native Windows Composition backdrop brush is active and clipped.
    Native,
    /// Native backdrop is unavailable; the UI draws a tinted fallback and
    /// surfaces this human-readable explanation.
    Fallback(String),
}

impl BackdropStatus {
    pub fn fallback_reason(&self) -> Option<String> {
        match self {
            BackdropStatus::Fallback(reason) => Some(reason.clone()),
            _ => None,
        }
    }

    pub fn is_native(&self) -> bool {
        matches!(self, BackdropStatus::Native)
    }
}

/// Reads Windows' transparency preference (event-driven: re-checked on
/// `WM_SETTINGCHANGE`, never polled).
pub fn transparency_enabled() -> bool {
    let mut val = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    if ok.is_ok() && val == 0 {
        return false;
    }
    if let Ok(ui) = UISettings::new() {
        if let Ok(advanced) = ui.AdvancedEffectsEnabled() {
            return advanced;
        }
    }
    true
}

/// Reads Windows' app theme preference (event-driven: re-checked on
/// `WM_SETTINGCHANGE`, never polled). Returns `true` when Windows is in Light mode.
pub fn system_uses_light_theme() -> bool {
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    ok.is_ok() && val != 0
}

/// Samples a subtle wallpaper-derived opaque tint for Mica fallback ONLY
/// (called lazily when Mica cannot use the native wallpaper brush, and
/// invalidated only on `WM_SETTINGCHANGE`).
pub fn sample_wallpaper_tint(light: bool) -> Color {
    let wp = wallpaper_average_rgb().unwrap_or_else(desktop_color_rgb);
    if light {
        let base = (0xf2 as f32 / 255.0, 0xf3 as f32 / 255.0, 0xf6 as f32 / 255.0);
        Color::rgba(
            base.0 * 0.80 + wp.0 * 0.20,
            base.1 * 0.80 + wp.1 * 0.20,
            base.2 * 0.80 + wp.2 * 0.20,
            1.0,
        )
    } else {
        let base = (0x1a as f32 / 255.0, 0x1a as f32 / 255.0, 0x1d as f32 / 255.0);
        Color::rgba(
            base.0 * 0.76 + wp.0 * 0.24,
            base.1 * 0.76 + wp.1 * 0.24,
            base.2 * 0.76 + wp.2 * 0.24,
            1.0,
        )
    }
}

fn desktop_color_rgb() -> (f32, f32, f32) {
    let c = unsafe { GetSysColor(COLOR_DESKTOP) };
    (
        (c & 0xff) as f32 / 255.0,
        ((c >> 8) & 0xff) as f32 / 255.0,
        ((c >> 16) & 0xff) as f32 / 255.0,
    )
}

fn wallpaper_average_rgb() -> Option<(f32, f32, f32)> {
    const MAX_WALLPAPER_BYTES: u64 = 32 * 1024 * 1024;
    let mut buf = vec![0u16; 512];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&buf[..len]);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_WALLPAPER_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let img = crate::services::imaging::decode_bytes(&bytes, 32).ok()?;
    let px = (img.width * img.height) as usize;
    if px == 0 {
        return None;
    }
    let (mut sr, mut sg, mut sb, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in 0..px {
        let o = i * 4;
        let a = img.pixels[o + 3] as f32 / 255.0;
        if a > 0.1 {
            sb += img.pixels[o] as f32 / 255.0 / a;
            sg += img.pixels[o + 1] as f32 / 255.0 / a;
            sr += img.pixels[o + 2] as f32 / 255.0 / a;
            n += 1.0;
        }
    }
    if n <= 0.0 {
        return None;
    }
    Some(((sr / n).clamp(0.0, 1.0), (sg / n).clamp(0.0, 1.0), (sb / n).clamp(0.0, 1.0)))
}

// ---------------------------------------------------------------- WinRT interop helpers

thread_local! {
    static DISPATCHER_QUEUE: RefCell<Option<DispatcherQueueController>> = const { RefCell::new(None) };
}

fn ensure_dispatcher_queue() -> WinResult<()> {
    DISPATCHER_QUEUE.with(|slot| {
        if slot.borrow().is_some() {
            return Ok(());
        }
        // Try DQTAT_COM_NONE first (UI thread is already STA via OleInitialize),
        // falling back to DQTAT_COM_STA for isolated test threads.
        let opts_none = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        let opts_sta = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        };
        let ctrl = unsafe {
            CreateDispatcherQueueController(opts_none)
                .or_else(|_| CreateDispatcherQueueController(opts_sta))?
        };
        *slot.borrow_mut() = Some(ctrl);
        Ok(())
    })
}

/// Bridges a Direct2D `ID2D1Geometry` into a WinRT `CompositionPath`.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct GeoSource {
    geo: ID2D1Geometry,
}

impl windows::Graphics::IGeometrySource2D_Impl for GeoSource_Impl {}

impl IGeometrySource2DInterop_Impl for GeoSource_Impl {
    fn GetGeometry(&self) -> WinResult<ID2D1Geometry> {
        Ok(self.geo.clone())
    }

    fn TryGetGeometryUsingFactory(
        &self,
        _factory: Option<&ID2D1Factory>,
    ) -> WinResult<ID2D1Geometry> {
        Ok(self.geo.clone())
    }
}

/// D2D1 Gaussian blur effect exposed to `Windows.UI.Composition`.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlurEffect {
    name: RefCell<HSTRING>,
    blur_amount: f32,
    source: IGraphicsEffectSource,
}

impl windows::Graphics::Effects::IGraphicsEffectSource_Impl for GaussianBlurEffect_Impl {}

impl windows::Graphics::Effects::IGraphicsEffect_Impl for GaussianBlurEffect_Impl {
    fn Name(&self) -> WinResult<HSTRING> {
        Ok(self.name.borrow().clone())
    }

    fn SetName(&self, name: &HSTRING) -> WinResult<()> {
        *self.name.borrow_mut() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect_Impl {
    fn GetEffectId(&self) -> WinResult<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> WinResult<()> {
        let s = unsafe { name.to_string().unwrap_or_default() };
        let prop = match s.as_str() {
            "BlurAmount" | "StandardDeviation" => D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
            "Optimization" => D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32,
            "BorderMode" => D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
            _ => return Err(E_INVALIDARG.into()),
        };
        unsafe {
            *index = prop;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> WinResult<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> WinResult<IPropertyValue> {
        let obj = match index {
            0 => PropertyValue::CreateSingle(self.blur_amount)?,
            1 => PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?,
            2 => PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?,
            _ => return Err(E_INVALIDARG.into()),
        };
        obj.cast()
    }

    fn GetSource(&self, index: u32) -> WinResult<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_INVALIDARG.into())
        }
    }

    fn GetSourceCount(&self) -> WinResult<u32> {
        Ok(1)
    }
}

/// D2D1 Saturation effect exposed to `Windows.UI.Composition`.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct SaturationEffect {
    name: RefCell<HSTRING>,
    saturation: f32,
    source: IGraphicsEffectSource,
}

impl windows::Graphics::Effects::IGraphicsEffectSource_Impl for SaturationEffect_Impl {}

impl windows::Graphics::Effects::IGraphicsEffect_Impl for SaturationEffect_Impl {
    fn Name(&self) -> WinResult<HSTRING> {
        Ok(self.name.borrow().clone())
    }

    fn SetName(&self, name: &HSTRING) -> WinResult<()> {
        *self.name.borrow_mut() = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for SaturationEffect_Impl {
    fn GetEffectId(&self) -> WinResult<GUID> {
        Ok(CLSID_D2D1Saturation)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> WinResult<()> {
        let s = unsafe { name.to_string().unwrap_or_default() };
        if s != "Saturation" {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            *index = D2D1_SATURATION_PROP_SATURATION.0 as u32;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> WinResult<u32> {
        Ok(1)
    }

    fn GetProperty(&self, index: u32) -> WinResult<IPropertyValue> {
        if index != 0 {
            return Err(E_INVALIDARG.into());
        }
        PropertyValue::CreateSingle(self.saturation)?.cast()
    }

    fn GetSource(&self, index: u32) -> WinResult<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_INVALIDARG.into())
        }
    }

    fn GetSourceCount(&self) -> WinResult<u32> {
        Ok(1)
    }
}

fn build_blurred_host_brush(
    compositor: &Compositor,
    blur_amount: f32,
    saturation: f32,
    label: &str,
) -> Result<CompositionBrush, String> {
    let host_brush = compositor
        .CreateHostBackdropBrush()
        .map_err(|e| format!("Host backdrop unavailable ({e}) — using tinted {label} fallback."))?;
    let param_name = HSTRING::from("backdrop");
    let source_param: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(&param_name)
        .and_then(|p| p.cast())
        .map_err(|e| format!("Backdrop effect source unavailable ({e}) — using tinted {label} fallback."))?;
    let blur: IGraphicsEffectSource = GaussianBlurEffect {
        name: RefCell::new(HSTRING::from("blur")),
        blur_amount,
        source: source_param,
    }
    .into();
    let sat: IGraphicsEffect = SaturationEffect {
        name: RefCell::new(HSTRING::from("sat")),
        saturation,
        source: blur,
    }
    .into();
    let factory = compositor
        .CreateEffectFactory(&sat)
        .map_err(|e| format!("Composition blur effect unavailable ({e}) — using tinted {label} fallback."))?;
    let brush = factory
        .CreateBrush()
        .map_err(|e| format!("Composition effect brush failed ({e}) — using tinted {label} fallback."))?;
    brush
        .SetSourceParameter(&param_name, &host_brush)
        .map_err(|e| format!("Backdrop binding failed ({e}) — using tinted {label} fallback."))?;
    brush
        .cast()
        .map_err(|e| format!("Backdrop brush cast failed ({e}) — using tinted {label} fallback."))
}

fn build_mica_brush(compositor: &Compositor) -> Result<CompositionBrush, String> {
    let base = compositor.TryCreateBlurredWallpaperBackdropBrush().map_err(|e| {
        format!("Native Windows 11 Mica wallpaper brush isn't supported here ({e}) — using wallpaper-tinted fallback.")
    })?;
    // Boost wallpaper saturation slightly so Mica shows vivid wallpaper tint
    // instead of looking flat grey; fall back to the raw brush if unavailable.
    let boosted = (|| -> WinResult<CompositionBrush> {
        let param_name = HSTRING::from("wallpaper");
        let source_param: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(&param_name)?.cast()?;
        let sat: IGraphicsEffect = SaturationEffect {
            name: RefCell::new(HSTRING::from("mica_sat")),
            saturation: 1.25,
            source: source_param,
        }
        .into();
        let factory = compositor.CreateEffectFactory(&sat)?;
        let brush = factory.CreateBrush()?;
        let base_brush: CompositionBrush = base.cast()?;
        brush.SetSourceParameter(&param_name, &base_brush)?;
        brush.cast()
    })();
    match boosted {
        Ok(b) => Ok(b),
        Err(_) => base
            .cast()
            .map_err(|e| format!("Mica brush cast failed ({e}) — using wallpaper-tinted fallback.")),
    }
}

// ---------------------------------------------------------------- BackdropHost

/// Hosts the DXGI swap chain and a geometrically clipped native Composition
/// backdrop brush inside the same `DesktopWindowTarget`.
pub struct BackdropHost {
    compositor: Compositor,
    _target: DesktopWindowTarget,
    _root: ContainerVisual,
    backdrop_visual: SpriteVisual,
    content_visual: SpriteVisual,
    path_geom: CompositionPathGeometry,
    _clip: CompositionGeometricClip,
    mica: Option<Result<CompositionBrush, String>>,
    glass: Option<Result<CompositionBrush, String>>,
    mica_blur: Option<Result<CompositionBrush, String>>,
    crystal: Option<Result<CompositionBrush, String>>,
    wallpaper: Option<SpriteVisual>,
    host_enabled: bool,
    active_effect: Effect,
    last_clip: Option<(IslandShape, u32)>,
    last_opacity: f32,
}

impl BackdropHost {
    pub fn new(hwnd: HWND, swap: &IDXGISwapChain1, w: i32, h: i32) -> WinResult<Self> {
        ensure_dispatcher_queue()?;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
        // Desktop HWNDs must opt in or a host brush can sample solid black.
        let enabled = 1i32;
        let host_enabled = unsafe {
            DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH,
                std::ptr::addr_of!(enabled).cast(), std::mem::size_of_val(&enabled) as u32)
        }.is_ok();
        let compositor = Compositor::new()?;
        let desktop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { desktop.CreateDesktopWindowTarget(hwnd, true)? };
        let root = compositor.CreateContainerVisual()?;
        let size = Vector2 { X: w.max(1) as f32, Y: h.max(1) as f32 };
        root.SetSize(size)?;
        target.SetRoot(&root)?;

        let backdrop_visual = compositor.CreateSpriteVisual()?;
        backdrop_visual.SetSize(size)?;
        backdrop_visual.SetIsVisible(false)?;
        let path_geom = compositor.CreatePathGeometry()?;
        let clip = compositor.CreateGeometricClipWithGeometry(&path_geom)?;
        backdrop_visual.SetClip(&clip)?;

        let interop: ICompositorInterop = compositor.cast()?;
        let surface = unsafe { interop.CreateCompositionSurfaceForSwapChain(swap)? };
        let surface_brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        surface_brush.SetStretch(CompositionStretch::None)?;
        let content_visual = compositor.CreateSpriteVisual()?;
        content_visual.SetSize(size)?;
        content_visual.SetBrush(&surface_brush)?;

        let children = root.Children()?;
        children.InsertAtBottom(&backdrop_visual)?;
        children.InsertAtTop(&content_visual)?;

        Ok(Self {
            compositor,
            _target: target,
            _root: root,
            backdrop_visual,
            content_visual,
            path_geom,
            _clip: clip,
            mica: None,
            glass: None,
            mica_blur: None,
            crystal: None,
            wallpaper: None,
            host_enabled,
            active_effect: Effect::Default,
            last_clip: None,
            last_opacity: -1.0,
        })
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        let size = Vector2 { X: w.max(1) as f32, Y: h.max(1) as f32 };
        let _ = self._root.SetSize(size);
        let _ = self.backdrop_visual.SetSize(size);
        let _ = self.content_visual.SetSize(size);
        if let Some(layer) = &self.wallpaper {
            let _ = layer.SetSize(size);
        }
    }

    // Keep the wallpaper dominant but let softened window colors through.
    // The child inherits the animated clip and opacity of the parent.
    fn apply_material(&mut self, effect: Effect, brush: &CompositionBrush) -> WinResult<()> {
        if let Some(layer) = &self.wallpaper {
            layer.SetIsVisible(false)?;
        }
        if effect == Effect::Mica && self.host_enabled {
            let frost = self.mica_blur.get_or_insert_with(||
                build_blurred_host_brush(&self.compositor, 32.0, 1.18, "Mica"));
            if let Ok(frost) = frost {
                if self.wallpaper.is_none() {
                    let layer = self.compositor.CreateSpriteVisual()?;
                    layer.SetSize(self.backdrop_visual.Size()?)?;
                    layer.SetBrush(brush)?;
                    layer.SetOpacity(0.58)?;
                    self.backdrop_visual.Children()?.InsertAtTop(&layer)?;
                    self.wallpaper = Some(layer);
                }
                self.backdrop_visual.SetBrush(&*frost)?;
                return self.wallpaper.as_ref().unwrap().SetIsVisible(true);
            }
        }
        self.backdrop_visual.SetBrush(brush)
    }

    pub fn hide(&mut self) {
        let _ = self.backdrop_visual.SetIsVisible(false);
        self.active_effect = Effect::Default;
    }

    pub fn update(
        &mut self,
        d2d: &ID2D1Factory,
        effect: Effect,
        shape: IslandShape,
        scale: f32,
        visibility: f32,
        transparency_ok: bool,
    ) -> BackdropStatus {
        if effect == Effect::Default {
            self.hide();
            return BackdropStatus::Inactive;
        }
        if !transparency_ok {
            self.hide();
            return BackdropStatus::Fallback(
                "Windows transparency effects are turned off — using tinted fallback.".into(),
            );
        }

        if !self.host_enabled && effect != Effect::Mica {
            self.hide();
            return BackdropStatus::Fallback("Windows host blur unavailable — using tinted fallback.".into());
        }
        let brush_res = match effect {
            Effect::LiquidCrystal => self.crystal.get_or_insert_with(||
                build_blurred_host_brush(&self.compositor, 7.0, 1.45, "Liquid Crystal")),
            Effect::Mica => self
                .mica
                .get_or_insert_with(|| build_mica_brush(&self.compositor)),
            Effect::Glassmorphism => self
                .glass
                .get_or_insert_with(|| build_blurred_host_brush(&self.compositor, 20.0, 1.65, "Glassmorphism")),
            Effect::Default => unreachable!(),
        };

        let brush = match brush_res {
            Ok(b) => b.clone(),
            Err(reason) => {
                let reason = reason.clone();
                self.hide();
                return BackdropStatus::Fallback(reason);
            }
        };

        if shape == IslandShape::Hidden || visibility <= 1.0 / 255.0 {
            let _ = self.backdrop_visual.SetIsVisible(false);
            return BackdropStatus::Native;
        }

        let key = (shape, scale.to_bits());
        if self.last_clip != Some(key) {
            match build_clip_path(d2d, shape, scale) {
                Ok(path) => {
                    if let Err(e) = self.path_geom.SetPath(&path) {
                        self.hide();
                        return BackdropStatus::Fallback(format!(
                            "Backdrop shape clip failed ({e}) — using tinted fallback."
                        ));
                    }
                    self.last_clip = Some(key);
                }
                Err(e) => {
                    self.hide();
                    return BackdropStatus::Fallback(format!(
                        "Backdrop clip geometry failed ({e}) — using tinted fallback."
                    ));
                }
            }
        }

        if self.active_effect != effect {
            if let Err(e) = self.apply_material(effect, &brush) {
                self.hide();
                return BackdropStatus::Fallback(format!(
                    "Backdrop brush apply failed ({e}) — using tinted fallback."
                ));
            }
            self.active_effect = effect;
        }

        let op = visibility.clamp(0.0, 1.0);
        if (self.last_opacity - op).abs() > 0.001 {
            let _ = self.backdrop_visual.SetOpacity(op);
            self.last_opacity = op;
        }
        let _ = self.backdrop_visual.SetIsVisible(true);
        BackdropStatus::Native
    }
}

fn build_clip_path(
    d2d: &ID2D1Factory,
    shape: IslandShape,
    scale: f32,
) -> WinResult<CompositionPath> {
    let segs = match shape {
        IslandShape::Hidden => return Err(E_INVALIDARG.into()),
        IslandShape::Notch { body, radius, shoulder } => notch_segments(body, radius, shoulder),
        IslandShape::Pill { body, radius } => {
            let snapped = pill::shape::snap(body, scale);
            pill::shape::segments(snapped, radius)
        }
    };
    let dip_geo = crate::gfx::build_path_geometry(d2d, &segs, true)?;
    let xf = Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: 0.0,
        M32: 0.0,
    };
    let px_geo: ID2D1Geometry = unsafe { d2d.CreateTransformedGeometry(&dip_geo, &xf)?.cast()? };
    let source: IGeometrySource2D = GeoSource { geo: px_geo }.into();
    CompositionPath::Create(&source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backdrop_status_reports_fallback_only_when_unavailable() {
        assert_eq!(BackdropStatus::Inactive.fallback_reason(), None);
        assert!(!BackdropStatus::Inactive.is_native());
        assert_eq!(BackdropStatus::Native.fallback_reason(), None);
        assert!(BackdropStatus::Native.is_native());
        let fb = BackdropStatus::Fallback("reason".into());
        assert_eq!(fb.fallback_reason().as_deref(), Some("reason"));
        assert!(!fb.is_native());
    }

    #[test]
    #[ignore = "requires a Windows desktop"]
    fn native_composition_backdrop_initializes_and_clips_all_themes() {
        use crate::gfx::Gfx;
        use crate::window;
        unsafe extern "system" fn proc(
            hwnd: HWND,
            msg: u32,
            wp: windows::Win32::Foundation::WPARAM,
            lp: windows::Win32::Foundation::LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wp, lp)
        }
        let _ = window::register_classes(proc, proc);
        let hwnd = window::create_island_window().unwrap();
        let mut gfx = Gfx::new(96.0, hwnd).unwrap();
        gfx.set_surface(700, 320).unwrap();
        let _ = gfx.begin(windows::Win32::Foundation::RECT {
            left: 0,
            top: 0,
            right: 700,
            bottom: 320,
        }).unwrap();
        gfx.end().unwrap();

        let body = Rect::new(200.0, 8.0, 200.0, 40.0);
        for effect in Effect::ALL {
            for shape in [
                IslandShape::Notch { body: Rect::new(200.0, 0.0, 200.0, 40.0), radius: 16.0, shoulder: 9.0 },
                IslandShape::Pill { body, radius: 20.0 },
            ] {
                let status = gfx.sync_backdrop(effect, shape, 1.0, true);
                println!("{effect:?} / {shape:?} => {status:?}");
                if effect == Effect::Default {
                    assert_eq!(status, BackdropStatus::Inactive);
                } else {
                    assert!(
                        matches!(status, BackdropStatus::Native | BackdropStatus::Fallback(_)),
                        "unexpected status: {status:?}"
                    );
                }
            }
        }
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
    }
}
