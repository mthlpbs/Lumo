//! Shared expanded Music player for Classic and Pill, styled after Apple Music
//! on macOS: elevated artwork with an ambient color glow, full-width metadata
//! with a capsule LRC toggle, a clean full-width scrubber with timestamps
//! underneath, a frosted circular play/pause button, and a recessed frosted
//! lyrics stage.

use crate::commands::MediaCmd;
use crate::gfx::{Image, TextStyle, Weight};
use crate::icons::Icon;
use crate::pages::media::{self as classic, Anim, Frame};
use crate::state::AppState;
use crate::ui::{wid, Ui, WidgetId};
use lumo_core::datetime::fmt_duration;
use lumo_core::geom::{palette, Color, Point, Rect};
use lumo_core::svgpath::Seg;

// ---------------------------------------------------------------- layout

/// Content height with a media session (kept fixed across all lyrics states).
const H_SESSION: f32 = classic::H_SESSION;
/// Content height of the empty card: one row matching the artwork height.
const H_EMPTY: f32 = 98.0;

const ART: f32 = 98.0;
const ART_COMPACT: f32 = 82.0;
const ART_RADIUS: f32 = 18.0;
const ART_RADIUS_COMPACT: f32 = 16.0;
/// Soft GPU drop shadow under elevated artwork.
const ART_SHADOW_RAMP: [(f32, f32); 3] = [(-2.0, 0.36), (7.0, 0.12), (16.0, 0.0)];
/// The note on a cover-less tile.
const TILE_ICON: f32 = 28.0;
const GAP_ART: f32 = 16.0;
// Text rows align by their capitals; the third row holds the LRC toggle.
const TITLE_CAP: f32 = 12.0;
const ARTIST_CAP: f32 = 40.0;
// The empty card's two rows, centred on the tile.
const EMPTY_TITLE_CAP: f32 = 26.0;
const EMPTY_HINT_CAP: f32 = 52.0;

/// The system font's vertical metrics per em (Segoe UI): where the capitals
/// start inside a line box, so a row can be set by its cap top.
const FONT_ASCENT: f32 = 1.079;
const FONT_LINE: f32 = 1.330;
const FONT_CAP: f32 = 0.700;

/// Full-width scrubber thickness (`ui.progress_bar` adds 2 under the pointer).
const BAR_H: f32 = 5.5;
/// Tabular timestamps sit directly underneath the scrubber.
const TIME_GAP_Y: f32 = 6.0;
const TIME_SLOT: f32 = 44.0;

// Transport controls: frosted circular play/pause + clean skip glyphs.
const CONTROLS_CY: f32 = 174.0;
const PLAY_HIT: f32 = 48.0;
const SIDE_HIT: f32 = 42.0;
const PAUSE_BAR_W: f32 = 6.5;
const PAUSE_BAR_H: f32 = 22.0;
const PAUSE_GAP: f32 = 6.0;
const PAUSE_R: f32 = 2.0;
const PLAY_W: f32 = 19.0;
const PLAY_H: f32 = 22.0;
/// Optical nudge so a play triangle looks centred inside its circular plate.
const PLAY_NUDGE: f32 = 1.5;
const PLAY_ROUND: f32 = 2.0;
/// Back / forward: two touching triangles.
const SKIP_W: f32 = 22.0;
const SKIP_H: f32 = 16.0;
const SKIP_ROUND: f32 = 1.4;
/// Hover/press wash for side transport buttons.
const HOVER_INK: f32 = 0.10;
const PRESS_INK: f32 = 0.16;

// ---------------------------------------------------------------- page

/// Stable columns while lyrics load; the mini window owns lyrics during a
/// handoff. Non-music media keeps the full-width player.
pub(crate) fn lyrics_rect(st: &AppState, area: Rect) -> Option<Rect> {
    if !st.settings.lyrics || !st.settings.music_lyrics || st.lyrics_popup_open
        || !st.media.as_ref().is_some_and(|m|m.music_source.is_some()) { return None; }
    let width=(area.w*classic::LYRICS_SHARE).min(area.w-238.0-classic::GAP_LYRICS);
    (width>=classic::MIN_LYRICS_W).then(||Rect::new(area.right()-width,area.y,width,H_SESSION))
}

/// Also used by native wheel routing so lyrics can retain text scrolling.
pub(crate) fn player_rect(st: &AppState, area: Rect) -> Rect {
    Rect::new(area.x,area.y,lyrics_rect(st,area).map_or(area.w,|r|r.x-area.x-classic::GAP_LYRICS),H_SESSION)
}

/// The page's content height, or `None` for Classic's.
pub fn height(st: &AppState) -> Option<f32> {
    if !super::on(st.settings.style) && st.media.is_none() {
        return None;
    }
    Some(if st.media.is_some() { classic::session_height(st) } else { H_EMPTY })
}

/// Draw the page in `area`. `false` = the Classic page draws.
pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect) -> bool {
    if !super::on(st.settings.style) && st.media.is_none() {
        return false;
    }
    // Classic's animation state (art spring, lyrics scroll, lyric clock): one
    // theme draws at a time, so the two pages share it.
    let mut a = classic::take_anim();
    let fr = a.frame(st.now, ui.c.alpha());
    if st.media.is_some() {
        draw_session(ui, st, area, &mut a, &fr);
    } else {
        a.track = classic::TrackFade::default();
        draw_empty(ui, area);
    }
    classic::put_anim(a);
    true
}

fn draw_session(ui: &mut Ui, st: &mut AppState, area: Rect, a: &mut Anim, fr: &Frame) {
    let now = st.now;
    let accent = eq_color(st.media_accent());
    let Some(m) = st.media.as_ref() else { return };
    if a.track.observe(m, now, fr.opening || st.power.saver) { a.clock.reset(); }

    let scale = ui.c.scale().max(0.5);
    let snap = |v: f32| classic::snap(v, scale);
    let x0 = snap(area.x);
    let y0 = snap(area.y + classic::player_offset(st));
    let lyrics = lyrics_rect(st, area);
    let block = player_rect(st, area);
    let compact = lyrics.is_some();
    let art_size = if compact { ART_COMPACT } else { ART };
    let art_radius = if compact { ART_RADIUS_COMPACT } else { ART_RADIUS };
    let art_rect = Rect::new(x0, y0, art_size, art_size);

    let playing = m.is_playing();
    let tl = m.timeline;
    let pos = tl.position_at(now);
    let has_dur = tl.has_duration();
    let mut acts: Vec<MediaCmd> = Vec::new();
    let mut anim = a.track.moving();

    // Soft album-art ambient glow clipped strictly inside the Music body.
    // Slightly inset and softened so it fades to zero before reaching the clip edges.
    ui.c.clip(area);
    let glow_alpha = if playing { 0.13 } else { 0.06 };
    let glow_center = Point::new(art_rect.center().x + 12.0, art_rect.center().y + 10.0);
    ui.c.fill_radial_glow(glow_center, art_size * 1.25, accent.mul_alpha(glow_alpha));
    ui.c.unclip();

    // Elevated album art, gently shrinking while paused.
    let art_target = if playing { 1.0 } else { classic::ART_PAUSED_SCALE };
    if a.art_scale <= 0.0 || fr.opening || st.power.saver {
        a.art_scale = art_target;
        a.art_vel = 0.0;
    }
    let dt = classic::step_dt(fr.dt, a.art_vel, a.art_scale, art_target);
    classic::follow(&mut a.art_scale, &mut a.art_vel, art_target, classic::ART_OMEGA, dt);
    let art_settled = classic::settle(&mut a.art_scale, &mut a.art_vel, art_target, 0.0005, 0.005);
    anim |= !art_settled;
    a.track.paint_art(ui, now, art_rect, |ui, art, r| {
        draw_art(ui, art, r, art_radius, a.art_scale, art_settled.then_some(scale));
    });

    // Full-width metadata column (no equalizer bar inside the opened player).
    let tx = snap(x0 + art_size + GAP_ART);
    let tw = (block.right() - tx).max(0.0);
    let title_st = TextStyle::new(if compact { 18.0 } else { 21.0 }).weight(Weight::Semibold).color(Color::white(0.97));
    let artist_st = TextStyle::new(if compact { 13.5 } else { 15.5 }).color(Color::white(0.66));
    let title_cap = y0 + if compact { 6.0 } else { TITLE_CAP };
    let artist_cap = y0 + if compact { 30.0 } else { ARTIST_CAP };
    a.track.paint_words(ui, now, |ui, title, artist, dx| {
        ui.c.text(title, row(tx + dx, tw, title_cap, title_st.size), &title_st);
        ui.c.text(artist, row(tx + dx, tw, artist_cap, artist_st.size), &artist_st);
    });

    // Action row aligned with the bottom of the artwork: capsule LRC pill + subtle source name.
    let action_h = 22.0;
    let action_y = snap(y0 + art_size - action_h);
    let has_lrc = m.music_source.is_some();
    let lrc = Rect::new(tx, action_y, 46.0, action_h);
    let toggle_lrc = has_lrc && classic::lrc_toggle(ui, st.settings.island_lyrics, !st.lyrics_popup_open, accent, lrc);
    if tw >= 130.0 {
        let app_name = m.app_name.trim();
        if !app_name.is_empty() {
            let label_x = if has_lrc { lrc.right() + 10.0 } else { tx };
            let label_w = (block.right() - label_x).max(0.0);
            if label_w >= 40.0 {
                let source_st = TextStyle::new(11.0).weight(Weight::Medium).color(Color::white(0.42));
                ui.c.text(app_name, Rect::new(label_x, action_y, label_w, action_h), &source_st);
            }
        }
    }

    // Full-width Apple Music scrubber with tabular timestamps underneath.
    let bar_y = snap(y0 + if compact { 108.0 } else { 118.0 });
    let bar_x = (block.x * scale).ceil() / scale;
    let bar_r = ((block.right() * scale).floor() / scale).max(bar_x);
    let bar = Rect::new(bar_x, bar_y, bar_r - bar_x, BAR_H);
    let mut preview = None;
    if has_dur {
        let scrub = ui.progress_bar(wid("media_seek"), bar, tl.progress_at(now), Color::white(0.90), m.can_seek);
        if scrub.began {
            acts.push(MediaCmd::Prepare);
        }
        if let Some(f) = scrub.released {
            acts.push(MediaCmd::Seek(f as f64 * tl.duration_s));
        }
        let scrubbing = scrub.held.is_some();
        preview = scrub.held.or(scrub.released).map(|f| f as f64 * tl.duration_s);
        let disp_pos = preview.unwrap_or(pos);
        let remaining = (tl.duration_s.floor() - disp_pos.floor()).max(0.0);
        let time_col = Color::white(if scrubbing { 0.92 } else { 0.55 });
        let times = TextStyle::new(11.0).weight(Weight::Medium).tabular().color(time_col);
        let longest = format!("\u{2212}{}", fmt_duration(tl.duration_s));
        let slot = TIME_SLOT.max(ui.c.measure(&longest, &times, 200.0).0.ceil());
        let time_y = snap(bar.bottom() + TIME_GAP_Y);
        ui.c.text(&fmt_duration(disp_pos), Rect::new(block.x, time_y, slot, 16.0), &times);
        ui.c.text(&format!("\u{2212}{}", fmt_duration(remaining)), Rect::new(block.right() - slot, time_y, slot, 16.0), &times.right());
    } else {
        // Unknown length (streams, some browsers): a quiet, inert track.
        ui.c.fill_rrect(bar, BAR_H / 2.0, Color::white(0.14));
    }

    // Transport controls centred under the player column.
    let (cx, cy) = (block.x + block.w / 2.0, y0 + CONTROLS_CY);
    let pitch = (block.w * 0.27).clamp(56.0, 96.0);
    if control(ui, wid("media_prev"), Point::new(cx - pitch, cy), SIDE_HIT, Glyph::Back, m.can_prev) {
        acts.push(MediaCmd::Prev);
    }
    let play = if playing { Glyph::Pause } else { Glyph::Play };
    if control(ui, wid("media_play"), Point::new(cx, cy), PLAY_HIT, play, m.can_play_pause) {
        acts.push(MediaCmd::PlayPause);
    }
    if control(ui, wid("media_next"), Point::new(cx + pitch, cy), SIDE_HIT, Glyph::Forward, m.can_next) {
        acts.push(MediaCmd::Next);
    }

    // Lyrics column sitting cleanly on the island surface (no container background or border).
    if let Some(col) = lyrics {
        let lead = lumo_core::nowplaying::lyrics_lead_s(&m.app_id) + f64::from(st.settings.lyrics_offset_ms) / 1000.0;
        let seek = preview.map(|p| lumo_core::timeline::PendingSeek::new(p, now)).or(st.media_pending_seek);
        let pos = a.clock.tick_with_seek(now, preview.unwrap_or(pos) + lead, playing && has_dur, tl.rate, seek);
        let ctx = classic::LyricsCtx {
            now,
            pos,
            seek,
            live: playing && has_dur && !st.power.saver,
            can_seek: m.can_seek,
            scale,
            track_key: &m.track_key,
            pronounce: st.settings.lyrics_pronunciation,
            word_by_word: st.settings.lyrics_word_by_word,
        };
        anim |= classic::draw_lyrics(ui, &st.lyrics, &mut st.ui, col.inset(4.0, 2.0), a, fr, &ctx, &mut acts).animating;
    }

    // Full-rate frames only during finite artwork/track/lyric transitions;
    // steady progress bar ticks reuse the existing ambient cadence.
    let drifting = playing && has_dur;
    if anim {
        ui.request_anim();
    } else if drifting {
        ui.request_live();
    }

    for c in acts {
        classic::push_media(st, c);
    }
    if toggle_lrc {
        classic::toggle_island_lyrics(st);
    }
}

fn draw_empty(ui: &mut Ui, area: Rect) {
    let scale = ui.c.scale().max(0.5);
    let (x0, y0) = (classic::snap(area.x, scale), classic::snap(area.y, scale));
    let art = Rect::new(x0, y0, ART, ART);
    ui.c.rrect_shadow(art.offset(0.0, 3.0), ART_RADIUS, Color::black(0.65), &ART_SHADOW_RAMP);
    tile(ui, art, ART_RADIUS, 1.0);
    let tx = classic::snap(x0 + ART + GAP_ART, scale);
    let tw = (area.right() - tx).max(0.0);
    let title = TextStyle::new(18.0).weight(Weight::Semibold).color(Color::white(0.95));
    ui.c.text("Nothing playing", row(tx, tw, y0 + EMPTY_TITLE_CAP, title.size), &title);
    let hint = TextStyle::body().color(Color::white(0.55));
    ui.c.text("Play music in Apple Music, Spotify, or a browser", row(tx, tw, y0 + EMPTY_HINT_CAP, hint.size), &hint);
}

fn row(x: f32, w: f32, cap_top: f32, size: f32) -> Rect {
    Rect::new(x, cap_top - (FONT_ASCENT - FONT_CAP) * size, w, FONT_LINE * size)
}

/// The cover (or a blank tile) scaled about its centre by `k`, with a soft
/// drop shadow and crisp specular rim; snapped to whole pixels at rest.
fn draw_art(ui: &mut Ui, art: Option<&Image>, r: Rect, base_radius: f32, k: f32, px_scale: Option<f32>) {
    let mut rr = Rect::from_center(r.center(), r.w * k, r.h * k);
    if let Some(s) = px_scale {
        let (x0, y0) = (classic::snap(rr.x, s), classic::snap(rr.y, s));
        rr = Rect::new(x0, y0, classic::snap(rr.right(), s) - x0, classic::snap(rr.bottom(), s) - y0);
    }
    let radius = base_radius * k;
    ui.c.rrect_shadow(rr.offset(0.0, 3.0), radius, Color::black(0.75 * k), &ART_SHADOW_RAMP);
    match art {
        Some(img) => {
            ui.c.image(img, rr, radius);
            // Crisp specular rim so dark covers separate cleanly from the island.
            ui.c.stroke_rrect(rr, radius, Color::white(0.14), 1.0);
        }
        None => tile(ui, rr, radius, k),
    }
}

/// A frosted blank tile with a note: no cover, or nothing playing.
fn tile(ui: &mut Ui, r: Rect, radius: f32, k: f32) {
    ui.c.fill_rrect(r, radius, Color::white(0.065));
    ui.c.stroke_rrect(r, radius, Color::white(0.10), 1.0);
    let s = TILE_ICON * k;
    ui.c.icon(Icon::Music, Rect::from_center(r.center(), s, s), Color::white(0.45));
}

/// The album's colour lifted so a dark or dull cover still reads clearly on
/// dark surfaces (HSL lightness at least 0.62, saturation at least 0.55); a
/// grey cover stays grey. Reused by the collapsed pill equalizer (`pill::media`).
pub fn eq_color(c: Color) -> Color {
    let (h, s, l) = to_hsl(c);
    let s = if s < 0.08 { s } else { s.max(0.55) };
    from_hsl(h, s, l.max(0.62)).with_alpha(c.a)
}

fn to_hsl(c: Color) -> (f32, f32, f32) {
    let (r, g, b) = (c.r.clamp(0.0, 1.0), c.g.clamp(0.0, 1.0), c.b.clamp(0.0, 1.0));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s.min(1.0), l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    Color::rgba(r + m, g + m, b + m, 1.0)
}

// ---------------------------------------------------------------- controls

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Glyph {
    Play,
    Pause,
    Back,
    Forward,
}

/// Transport control: Play/Pause sits on a borderless circular button (dark
/// plate with white glyph in Light mode, frosted plate in Dark mode); Previous
/// and Next are bare glyphs with a faint circular hover/press plate.
fn control(ui: &mut Ui, id: WidgetId, c: Point, hit: f32, g: Glyph, enabled: bool) -> bool {
    let is_play = matches!(g, Glyph::Play | Glyph::Pause);
    let light = ui.c.look().light;
    if !enabled {
        if is_play {
            let bg = if light { Color::rgba(0.11, 0.11, 0.13, 0.25) } else { Color::white(0.06) };
            ui.c.fill_circle(c, hit / 2.0, bg);
        }
        glyph(ui, g, c, palette::DISABLED);
        return false;
    }
    let resp = ui.button(id, Rect::from_center(c, hit, hit));
    if is_play {
        if light {
            let a = if resp.pressed { 0.78 } else if resp.hovered { 0.96 } else { 0.88 };
            ui.c.fill_circle(c, hit / 2.0, Color::rgba(0.11, 0.11, 0.13, a));
            glyph(ui, g, c, palette::ON_ACCENT);
        } else {
            let bg = if resp.pressed { 0.28 } else if resp.hovered { 0.22 } else { 0.14 };
            ui.c.fill_circle(c, hit / 2.0, Color::white(bg));
            glyph(ui, g, c, if resp.pressed { palette::TEXT.mul_alpha(0.82) } else { palette::TEXT });
        }
    } else {
        if resp.pressed || resp.hovered {
            ui.c.fill_circle(c, hit / 2.0, Color::white(if resp.pressed { PRESS_INK } else { HOVER_INK }));
        }
        glyph(ui, g, c, if resp.pressed { palette::TEXT.mul_alpha(0.82) } else { palette::TEXT });
    }
    resp.clicked
}

/// Draw `g` centred on `c`, its straight edges on whole pixels.
fn glyph(ui: &mut Ui, g: Glyph, c: Point, color: Color) {
    let s = ui.c.scale().max(0.5);
    let snap = |v: f32| classic::snap(v, s);
    match g {
        Glyph::Pause => {
            let (x, y) = (snap(c.x - PAUSE_GAP / 2.0 - PAUSE_BAR_W), snap(c.y - PAUSE_BAR_H / 2.0));
            for dx in [0.0, PAUSE_BAR_W + PAUSE_GAP] {
                ui.c.fill_rrect(Rect::new(x + dx, y, PAUSE_BAR_W, PAUSE_BAR_H), PAUSE_R, color);
            }
        }
        Glyph::Play => {
            let x = snap(c.x - PLAY_W / 2.0 + PLAY_NUDGE);
            let (top, bottom) = (snap(c.y - PLAY_H / 2.0), snap(c.y + PLAY_H / 2.0));
            let tri = [(x, top), (x + PLAY_W, (top + bottom) / 2.0), (x, bottom)];
            ui.c.path(&rounded(&tri, PLAY_ROUND), Some(color), None);
        }
        Glyph::Back | Glyph::Forward => {
            let half = SKIP_W / 2.0;
            let x0 = snap(c.x - half);
            let (top, bottom) = (snap(c.y - SKIP_H / 2.0), snap(c.y + SKIP_H / 2.0));
            let mid = (top + bottom) / 2.0;
            for i in 0..2 {
                let x = x0 + i as f32 * half;
                let tri = if g == Glyph::Forward { [(x, top), (x + half, mid), (x, bottom)] } else { [(x + half, top), (x, mid), (x + half, bottom)] };
                ui.c.path(&rounded(&tri, SKIP_ROUND), Some(color), None);
            }
        }
    }
}

/// A closed polygon with its corners rounded by about `r` (a quadratic
/// through each corner).
fn rounded(pts: &[(f32, f32)], r: f32) -> Vec<Seg> {
    let n = pts.len();
    let toward = |p: (f32, f32), q: (f32, f32)| {
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let k = (r / (dx * dx + dy * dy).sqrt().max(1e-3)).min(0.5);
        (p.0 + dx * k, p.1 + dy * k)
    };
    let mut segs = Vec::with_capacity(2 * n + 1);
    for i in 0..n {
        let p = pts[i];
        let a = toward(p, pts[(i + n - 1) % n]);
        let b = toward(p, pts[(i + 1) % n]);
        segs.push(if i == 0 { Seg::MoveTo(a.0, a.1) } else { Seg::LineTo(a.0, a.1) });
        segs.push(Seg::QuadTo(p.0, p.1, b.0, b.1));
    }
    segs.push(Seg::Close);
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_start_their_capitals_where_asked() {
        let r = row(0.0, 100.0, 24.0, 18.0);
        // The line box is centred in the row, so the capitals start ascent − cap below its top.
        assert!((r.y + (FONT_ASCENT - FONT_CAP) * 18.0 - 24.0).abs() < 1e-4);
        assert!((r.h - FONT_LINE * 18.0).abs() < 1e-4);
    }

    #[test]
    fn the_equalizer_lifts_dark_covers_and_keeps_grey_ones_grey() {
        let (_, s, l) = to_hsl(eq_color(Color::hex(0x5A1020)));
        assert!(l >= 0.619 && s >= 0.549, "lifted to s {s} l {l}");
        // Already bright and vivid: unchanged.
        let pink = Color::hex(0xFF78B0);
        let out = eq_color(pink);
        assert!((out.r - pink.r).abs() < 0.01 && (out.g - pink.g).abs() < 0.01 && (out.b - pink.b).abs() < 0.01);
        // Grey stays grey (no hue to lift into).
        let grey = eq_color(Color::rgba(0.3, 0.3, 0.3, 1.0));
        assert!((grey.r - grey.g).abs() < 1e-4 && (grey.g - grey.b).abs() < 1e-4 && grey.r >= 0.619);
        // Round trip.
        let c = Color::hex(0x3478F6);
        let (h, s, l) = to_hsl(c);
        let back = from_hsl(h, s, l);
        assert!((back.r - c.r).abs() < 1e-3 && (back.g - c.g).abs() < 1e-3 && (back.b - c.b).abs() < 1e-3);
    }

    #[test]
    fn rounded_corners_stay_inside_the_polygon() {
        let segs = rounded(&[(0.0, 0.0), (20.0, 12.0), (0.0, 24.0)], 2.5);
        assert_eq!(segs.len(), 7);
        assert!(matches!(segs[0], Seg::MoveTo(..)) && matches!(segs[6], Seg::Close));
        for s in &segs {
            if let Seg::LineTo(x, y) | Seg::MoveTo(x, y) | Seg::QuadTo(_, _, x, y) = *s {
                assert!((0.0..=20.0).contains(&x) && (0.0..=24.0).contains(&y), "{x}, {y}");
            }
        }
    }
}
