//! Painting vocabulary shared across island styles (`Classic`, `Pill`),
//! color themes (`Dark`, `Light`, resolved from `Auto`), and surface effects
//! selected in Settings.

use crate::geom::Color;
use crate::settings::{Effect, Style};

#[derive(Debug, PartialEq)]
pub struct Look {
    /// Fill/tint when the native backdrop material is active (or Default).
    pub ground: Color,
    /// Fill when the native backdrop material is unavailable.
    pub fallback_ground: Color,
    pub ink: Color,
    pub accent: Option<Color>,
    pub border: Color,
    pub font: Option<&'static str>,
    pub shape: Shape,
    /// Resolved light/dark mode (false = Dark, true = Light).
    pub light: bool,
    pub effect: Effect,
    /// Exponent (< 1.0 lifts dim text alpha on translucent surfaces).
    pub text_lift: f32,
    /// Multiplier for subtle UI washes/tracks on translucent surfaces.
    pub surface_lift: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Notch,
    Pill,
}

const NO_BORDER: Color = Color::rgba(0.0, 0.0, 0.0, 0.0);

const fn make_look(
    shape: Shape,
    light: bool,
    effect: Effect,
    ground: Color,
    fallback_ground: Color,
    border: Color,
    text_lift: f32,
    surface_lift: f32,
) -> Look {
    Look {
        ground,
        fallback_ground,
        ink: if light { Color::rgba(0.06, 0.065, 0.08, 0.96) } else { Color::white(1.0) },
        accent: None,
        border,
        font: None,
        shape,
        light,
        effect,
        text_lift,
        surface_lift,
    }
}

// ---------------------------------------------------------------- Dark looks
pub const CLASSIC: Look = make_look(
    Shape::Notch,
    false,
    Effect::Default,
    Color::black(1.0),
    Color::black(1.0),
    NO_BORDER,
    1.0,
    1.0,
);
pub const CLASSIC_MICA: Look = make_look(
    Shape::Notch,
    false,
    Effect::Mica,
    Color::rgba(0.11, 0.11, 0.125, 0.56),
    Color::rgba(0.125, 0.125, 0.133, 1.0),
    NO_BORDER,
    0.62,
    1.20,
);
pub const CLASSIC_GLASS: Look = make_look(
    Shape::Notch,
    false,
    Effect::Glassmorphism,
    Color::rgba(0.07, 0.08, 0.10, 0.56),
    Color::rgba(0.09, 0.10, 0.125, 0.88),
    Color::white(0.24),
    0.38,
    1.45,
);

pub const PILL: Look = make_look(
    Shape::Pill,
    false,
    Effect::Default,
    Color::black(1.0),
    Color::black(1.0),
    NO_BORDER,
    1.0,
    1.0,
);
pub const PILL_MICA: Look = make_look(
    Shape::Pill,
    false,
    Effect::Mica,
    Color::rgba(0.11, 0.11, 0.125, 0.56),
    Color::rgba(0.125, 0.125, 0.133, 1.0),
    NO_BORDER,
    0.62,
    1.20,
);
pub const PILL_GLASS: Look = make_look(
    Shape::Pill,
    false,
    Effect::Glassmorphism,
    Color::rgba(0.07, 0.08, 0.10, 0.56),
    Color::rgba(0.09, 0.10, 0.125, 0.88),
    Color::white(0.24),
    0.38,
    1.45,
);

// ---------------------------------------------------------------- Light looks
pub const CLASSIC_LIGHT: Look = make_look(
    Shape::Notch,
    true,
    Effect::Default,
    Color::rgba(0.955, 0.957, 0.965, 1.0),
    Color::rgba(0.955, 0.957, 0.965, 1.0),
    NO_BORDER,
    0.85,
    1.0,
);
pub const CLASSIC_LIGHT_MICA: Look = make_look(
    Shape::Notch,
    true,
    Effect::Mica,
    Color::rgba(0.95, 0.955, 0.965, 0.66),
    Color::rgba(0.94, 0.945, 0.955, 1.0),
    NO_BORDER,
    0.80,
    1.15,
);
pub const CLASSIC_LIGHT_GLASS: Look = make_look(
    Shape::Notch,
    true,
    Effect::Glassmorphism,
    Color::rgba(0.96, 0.965, 0.98, 0.62),
    Color::rgba(0.95, 0.955, 0.97, 0.90),
    Color::white(0.58),
    0.72,
    1.35,
);

pub const PILL_LIGHT: Look = make_look(
    Shape::Pill,
    true,
    Effect::Default,
    Color::rgba(0.955, 0.957, 0.965, 1.0),
    Color::rgba(0.955, 0.957, 0.965, 1.0),
    NO_BORDER,
    0.85,
    1.0,
);
pub const PILL_LIGHT_MICA: Look = make_look(
    Shape::Pill,
    true,
    Effect::Mica,
    Color::rgba(0.95, 0.955, 0.965, 0.66),
    Color::rgba(0.94, 0.945, 0.955, 1.0),
    NO_BORDER,
    0.80,
    1.15,
);
pub const PILL_LIGHT_GLASS: Look = make_look(
    Shape::Pill,
    true,
    Effect::Glassmorphism,
    Color::rgba(0.96, 0.965, 0.98, 0.62),
    Color::rgba(0.95, 0.955, 0.97, 0.90),
    Color::white(0.58),
    0.72,
    1.35,
);

const fn liquid_crystal(shape: Shape, light: bool) -> Look {
    let tint = if light { Color::rgba(0.94, 0.97, 1.0, 0.51) } else { Color::rgba(0.035, 0.055, 0.095, 0.49) };
    let solid = if light { Color::rgba(0.91, 0.94, 0.98, 1.0) } else { Color::rgba(0.10, 0.12, 0.16, 1.0) };
    let border = Color::white(if light { 0.94 } else { 0.72 });
    make_look(shape, light, Effect::LiquidCrystal, tint, solid, border, if light { 0.67 } else { 0.36 }, 1.4)
}

const CLASSIC_LIQUID_CRYSTAL: Look = liquid_crystal(Shape::Notch, false);
const CLASSIC_LIGHT_LIQUID_CRYSTAL: Look = liquid_crystal(Shape::Notch, true);
const PILL_LIQUID_CRYSTAL: Look = liquid_crystal(Shape::Pill, false);
const PILL_LIGHT_LIQUID_CRYSTAL: Look = liquid_crystal(Shape::Pill, true);

pub fn of(style: Style, light: bool, effect: Effect) -> &'static Look {
    match (style, light, effect) {
        (Style::Pill, true, Effect::LiquidCrystal) => &PILL_LIGHT_LIQUID_CRYSTAL,
        (Style::Pill, false, Effect::LiquidCrystal) => &PILL_LIQUID_CRYSTAL,
        (Style::Classic, true, Effect::LiquidCrystal) => &CLASSIC_LIGHT_LIQUID_CRYSTAL,
        (Style::Classic, false, Effect::LiquidCrystal) => &CLASSIC_LIQUID_CRYSTAL,
        (Style::Classic, false, Effect::Default) => &CLASSIC,
        (Style::Classic, false, Effect::Mica) => &CLASSIC_MICA,
        (Style::Classic, false, Effect::Glassmorphism) => &CLASSIC_GLASS,
        (Style::Pill, false, Effect::Default) => &PILL,
        (Style::Pill, false, Effect::Mica) => &PILL_MICA,
        (Style::Pill, false, Effect::Glassmorphism) => &PILL_GLASS,
        (Style::Classic, true, Effect::Default) => &CLASSIC_LIGHT,
        (Style::Classic, true, Effect::Mica) => &CLASSIC_LIGHT_MICA,
        (Style::Classic, true, Effect::Glassmorphism) => &CLASSIC_LIGHT_GLASS,
        (Style::Pill, true, Effect::Default) => &PILL_LIGHT,
        (Style::Pill, true, Effect::Mica) => &PILL_LIGHT_MICA,
        (Style::Pill, true, Effect::Glassmorphism) => &PILL_LIGHT_GLASS,
    }
}

fn is_protected_on_accent(c: Color) -> bool {
    (c.r >= 0.99 && c.g >= 0.99 && (c.b - 0.998).abs() < 0.0005)
        || (c.r <= 0.01 && c.g <= 0.01 && (c.b - 0.002).abs() < 0.0005)
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn rel_lum(c: Color) -> f32 {
    0.2126 * srgb_to_linear(c.r) + 0.7152 * srgb_to_linear(c.g) + 0.0722 * srgb_to_linear(c.b)
}

impl Look {
    /// Transform fills, washes, tracks, and geometric shapes for the active look.
    pub fn paint(&self, c: Color) -> Color {
        if is_protected_on_accent(c) {
            return c;
        }
        if self.light {
            if c.r >= 0.99 && c.g >= 0.99 && c.b >= 0.99 {
                if c.a <= 0.35 {
                    let a = (c.a * self.surface_lift * 1.15).min(0.32);
                    return Color::rgba(0.04, 0.05, 0.08, a);
                }
                return Color::rgba(0.08, 0.085, 0.10, c.a);
            }
            return c;
        }
        if self.surface_lift <= 1.001 {
            return c;
        }
        if c.r >= 0.99 && c.g >= 0.99 && c.b >= 0.99 && c.a >= 0.03 && c.a <= 0.30 {
            return c.with_alpha((c.a * self.surface_lift).min(0.35));
        }
        c
    }

    /// Transform text and icon colors so labels stay crisp on Dark and Light
    /// surfaces (including translucent Mica and Glassmorphism).
    pub fn paint_text(&self, c: Color) -> Color {
        if is_protected_on_accent(c) {
            return c;
        }
        if self.light {
            if c.r >= 0.99 && c.g >= 0.99 && c.b >= 0.99 {
                if c.a <= 0.32 {
                    return Color::rgba(0.06, 0.065, 0.08, (c.a * 1.15).min(0.42));
                }
                let alpha = if c.a >= 0.50 {
                    c.a.powf(self.text_lift).clamp(0.76, 0.96)
                } else {
                    c.a.powf(self.text_lift).clamp(0.58, 0.96)
                };
                return Color::rgba(0.06, 0.065, 0.08, alpha);
            }
            // Slightly deepen bright accent icons so they read cleanly on light glass.
            let lum = rel_lum(c);
            if lum > 0.45 && c.a > 0.5 {
                let k = (0.30 / lum).sqrt().clamp(0.55, 0.85);
                return Color::rgba(c.r * k, c.g * k, c.b * k, c.a);
            }
            return c;
        }
        if self.text_lift >= 0.999 {
            return c;
        }
        if c.r >= 0.99 && c.g >= 0.99 && c.b >= 0.99 && c.a > 0.32 && c.a < 0.99 {
            return c.with_alpha(c.a.powf(self.text_lift).min(0.98));
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::palette;

    fn blend(fg: Color, bg: Color) -> Color {
        let a = fg.a.clamp(0.0, 1.0);
        Color::rgba(
            fg.r * a + bg.r * (1.0 - a),
            fg.g * a + bg.g * (1.0 - a),
            fg.b * a + bg.b * (1.0 - a),
            1.0,
        )
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (la, lb) = (rel_lum(a), rel_lum(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn classic_default_dark_paints_what_it_is_given() {
        for c in [Color::white(0.62), Color::black(1.0), palette::GREEN, Color::rgba(0.16, 0.16, 0.16, 1.0), Color::hex(0x123456)] {
            assert_eq!(CLASSIC.paint(c), c);
            assert_eq!(CLASSIC.paint_text(c), c);
        }
    }

    #[test]
    fn pill_default_dark_has_no_border_and_paints_like_classic() {
        assert_eq!(PILL.shape, Shape::Pill);
        assert_eq!(*of(Style::Pill, false, Effect::Default), PILL);
        assert_eq!(PILL.border.a, 0.0);
        assert_eq!(CLASSIC.border.a, 0.0);
        assert_eq!(PILL_MICA.border.a, 0.0);
        assert_eq!(CLASSIC_MICA.border.a, 0.0);
    }

    #[test]
    fn all_style_theme_and_effect_combinations_are_readable_and_protect_on_accent() {
        for style in [Style::Classic, Style::Pill] {
            for light in [false, true] {
                for effect in Effect::ALL {
                    let look = of(style, light, effect);
                    assert_eq!(look.shape, if style == Style::Pill { Shape::Pill } else { Shape::Notch });
                    assert_eq!((look.light, look.effect), (light, effect));
                    if !matches!(effect, Effect::Glassmorphism | Effect::LiquidCrystal) {
                        assert_eq!(look.border.a, 0.0, "{style:?}/{light}/{effect:?} must be borderless");
                    }
                    // Check contrast on matching & neutral wallpapers (and TEXT on extremes).
                    let neutral = Color::rgba(0.5, 0.5, 0.5, 1.0);
                    let matching = if light { Color::white(1.0) } else { Color::black(1.0) };
                    for wp in [matching, neutral] {
                        let bg = blend(look.ground, wp);
                        for (name, fg) in [("TEXT", palette::TEXT), ("TEXT_DIM", palette::TEXT_DIM)] {
                            let painted = blend(look.paint_text(fg), bg);
                            let cr = contrast(painted, bg);
                            assert!(cr >= 4.5, "{style:?}/light={light}/{effect:?} on {wp:?}: {name} contrast {cr:.2} < 4.5");
                        }
                    }
                    // Protected accent foregrounds never invert.
                    assert_eq!(look.paint_text(palette::ON_ACCENT), palette::ON_ACCENT);
                    assert_eq!(look.paint_text(palette::ON_ACCENT_DARK), palette::ON_ACCENT_DARK);
                    assert_eq!(look.paint(palette::ON_ACCENT), palette::ON_ACCENT);
                    assert_eq!(look.paint(palette::ON_ACCENT_DARK), palette::ON_ACCENT_DARK);
                }
            }
        }
    }

    #[test]
    fn light_mode_inverts_white_text_and_tracks_to_dark_ink() {
        let look = of(Style::Pill, true, Effect::Glassmorphism);
        let text = look.paint_text(palette::TEXT);
        assert!(text.r < 0.2 && text.g < 0.2 && text.b < 0.2, "light text must be dark ink: {text:?}");
        let track = look.paint(palette::TRACK);
        assert!(track.r < 0.2 && track.g < 0.2 && track.b < 0.2, "light track must be dark wash: {track:?}");
        let glyph = look.paint(Color::white(0.95));
        assert!(glyph.r < 0.2 && glyph.a > 0.9);
    }
}
