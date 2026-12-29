//! Expanded-island AI usage page for Codex, Claude Code, and Antigravity.
//!
//! Countdowns tick at minute resolution via `next_wake` — zero `request_anim`.

use crate::commands::Command;
use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::state::AppState;
use crate::ui::{wid, wid_n, PillStyle, Ui};
use lumo_core::aiusage::{
    fmt_duration, fmt_hhmm, fmt_tokens, pace_pct, predict_runout, Provider, ProviderSnapshot,
    ProviderStatus, UsageWindow,
};
use lumo_core::geom::{palette, Color, Rect};
use std::collections::BTreeMap;

const BAR_H: f32 = 6.0;
const WIN_ROW_H: f32 = 44.0;
const HEADER_H: f32 = 28.0;
const CARD_PAD: f32 = 12.0;
const CARD_GAP: f32 = 10.0;
const GROUP_H: f32 = 20.0;
const TOP_BAR_H: f32 = 34.0;

fn local_utc_offset(st: &AppState) -> i64 {
    let l = &st.local;
    let local_secs = i64::from(l.hour) * 3600 + i64::from(l.minute) * 60 + i64::from(l.second);
    let utc_secs = st.unix.rem_euclid(86_400);
    let mut diff = local_secs - utc_secs;
    if diff > 43_200 { diff -= 86_400; }
    if diff < -43_200 { diff += 86_400; }
    diff
}

fn provider_card_height(snap: Option<&ProviderSnapshot>) -> f32 {
    let Some(s) = snap else {
        return CARD_PAD * 2.0 + HEADER_H + 24.0;
    };
    if s.windows.is_empty() {
        return CARD_PAD * 2.0 + HEADER_H + 24.0;
    }
    let groups = distinct_groups(&s.windows);
    let group_headers = if groups.len() > 1 || (groups.len() == 1 && !groups[0].is_empty()) {
        groups.len() as f32 * GROUP_H
    } else {
        0.0
    };
    CARD_PAD * 2.0 + HEADER_H + group_headers + s.windows.len() as f32 * WIN_ROW_H
}

fn distinct_groups(windows: &[UsageWindow]) -> Vec<String> {
    let mut groups = Vec::new();
    for w in windows {
        let g = w.group.clone().unwrap_or_default();
        if !groups.contains(&g) {
            groups.push(g);
        }
    }
    groups
}

pub fn height(st: &AppState) -> f32 {
    let active: Vec<Provider> = st.settings.ai_usage.active().collect();
    if active.is_empty() {
        return 132.0;
    }
    let mut h = TOP_BAR_H + 8.0;
    for (i, p) in active.iter().enumerate() {
        if i > 0 {
            h += CARD_GAP;
        }
        h += provider_card_height(st.store.ai_usage.snapshot(*p));
    }
    h + 4.0
}

/// Wake on the next minute boundary so reset countdowns stay accurate without animation.
pub fn next_wake(st: &AppState) -> Option<f64> {
    if st.settings.ai_usage.active().next().is_none() {
        return None;
    }
    let secs_to_min = (60 - st.local.second as i64).max(1) as f64;
    Some(st.now + secs_to_min + 0.05)
}

fn usage_color(used_pct: f32, accent: Color) -> Color {
    if used_pct >= 99.9 {
        palette::RED
    } else if used_pct >= 90.0 {
        palette::ORANGE
    } else if used_pct >= 75.0 {
        palette::YELLOW
    } else {
        accent
    }
}

pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect) {
    let active: Vec<Provider> = st.settings.ai_usage.active().collect();
    if active.is_empty() {
        let cy = area.center().y - 18.0;
        ui.c.text(
            "All AI services are off",
            Rect::new(area.x, cy, area.w, 24.0),
            &TextStyle::body().weight(Weight::Semibold).center(),
        );
        let btn_w = ui.pill_width("Open settings", false, true);
        let btn = Rect::new(area.center().x - btn_w / 2.0, cy + 32.0, btn_w, 28.0);
        if ui
            .pill(wid("aiusage.open-settings"), btn, "Open settings", None, PillStyle::Primary(st.accent))
            .clicked
        {
            st.cmd(Command::AiUsageSettings);
        }
        return;
    }

    // Top action bar (PILL_SMALL).
    let mut x = area.x;
    let bar_y = area.y;
    let pill_h = 26.0;

    let rw = ui.pill_width("Refresh all", false, true);
    if ui
        .pill(wid("aiusage.refresh-all"), Rect::new(x, bar_y, rw, pill_h), "Refresh all", None, PillStyle::Utility)
        .clicked
    {
        st.cmd(Command::AiUsageRefresh { provider: None });
    }
    x += rw + 8.0;

    let pw = ui.pill_width("Paste /usage", false, true);
    if ui
        .pill(wid("aiusage.paste"), Rect::new(x, bar_y, pw, pill_h), "Paste /usage", None, PillStyle::Utility)
        .clicked
    {
        st.cmd(Command::AiUsagePaste(None));
    }
    x += pw + 8.0;

    let snoozed = st.settings.ai_usage.snooze_until.is_some_and(|u| u > st.unix);
    let snooze_label = if snoozed { "Resume alerts" } else { "Snooze 1 h" };
    let sw = ui.pill_width(snooze_label, false, true);
    if ui
        .pill(wid("aiusage.snooze"), Rect::new(x, bar_y, sw, pill_h), snooze_label, None, PillStyle::Utility)
        .clicked
    {
        let until = if snoozed { None } else { Some(st.unix + 3600) };
        st.cmd(Command::AiUsageSnooze { until });
    }

    let gear = Rect::new(area.right() - 28.0, bar_y, 28.0, pill_h);
    let g_resp = ui.button(wid("aiusage.settings-btn"), gear);
    if g_resp.hovered || g_resp.pressed {
        ui.c.fill_rrect(gear, 8.0, Color::white(if g_resp.pressed { 0.14 } else { 0.08 }));
    }
    ui.c.icon(Icon::Gear, Rect::new(gear.x + 6.0, gear.y + 5.0, 16.0, 16.0), palette::TEXT_DIM);
    if g_resp.clicked {
        st.cmd(Command::AiUsageSettings);
    }

    let off = local_utc_offset(st);
    let mut y = bar_y + TOP_BAR_H + 8.0;
    for (idx, &provider) in active.iter().enumerate() {
        let snap = st.store.ai_usage.snapshot(provider).cloned();
        let h = provider_card_height(snap.as_ref());
        let card = Rect::new(area.x, y, area.w, h);
        ui.c.fill_rrect(card, 12.0, Color::white(0.055));

        draw_provider_card(ui, st, idx, provider, snap.as_ref(), card, off);
        y += h + CARD_GAP;
    }
}

fn draw_provider_card(
    ui: &mut Ui,
    st: &mut AppState,
    idx: usize,
    provider: Provider,
    snap: Option<&ProviderSnapshot>,
    card: Rect,
    off: i64,
) {
    let inner_x = card.x + CARD_PAD;
    let inner_w = card.w - CARD_PAD * 2.0;
    let hy = card.y + CARD_PAD;

    // Header: provider name + optional plan + tokens today.
    let name_w = 96.0;
    ui.c.text(
        provider.display_name(),
        Rect::new(inner_x, hy, name_w, HEADER_H - 4.0),
        &TextStyle::body().weight(Weight::Semibold),
    );

    let mut meta_parts: Vec<String> = Vec::new();
    if let Some(s) = snap {
        if let Some(plan) = &s.plan {
            meta_parts.push(plan.clone());
        }
        if let Some(tok) = &s.tokens_today {
            if tok.total() > 0 {
                meta_parts.push(format!("{} tok today", fmt_tokens(tok.total())));
            }
        }
        if let Some(credits) = &s.credits {
            meta_parts.push(credits.clone());
        }
    }
    let meta = meta_parts.join(" · ");
    let right_controls_w = 104.0;
    if !meta.is_empty() {
        ui.c.text(
            &meta,
            Rect::new(inner_x + name_w, hy + 1.0, (inner_w - name_w - right_controls_w).max(20.0), HEADER_H - 6.0),
            &TextStyle::footnote().color(palette::TEXT_DIM),
        );
    }

    // Quick toggle switch (off), Refresh icon, Open folder icon.
    let sw_rect = Rect::new(card.right() - CARD_PAD - 30.0, hy + 3.0, 30.0, 18.0);
    let sw_resp = ui.button(wid_n("aiusage.provider.toggle", idx as u64), sw_rect.inset(-4.0, -4.0));
    super::settings::draw_switch(ui.c, sw_rect, true, st.accent);
    if sw_resp.clicked {
        st.cmd(Command::AiUsageSetProvider { provider, enabled: false });
    }

    let ref_rect = Rect::new(sw_rect.x - 28.0, hy + 1.0, 22.0, 22.0);
    let ref_resp = ui.button(wid_n("aiusage.provider.refresh", idx as u64), ref_rect);
    if ref_resp.hovered {
        ui.c.fill_rrect(ref_rect, 6.0, Color::white(0.08));
    }
    ui.c.icon(Icon::Reset, Rect::new(ref_rect.x + 4.0, ref_rect.y + 4.0, 14.0, 14.0), palette::TEXT_DIM);
    if ref_resp.clicked {
        st.cmd(Command::AiUsageRefresh { provider: Some(provider) });
    }

    let dir_rect = Rect::new(ref_rect.x - 26.0, hy + 1.0, 22.0, 22.0);
    let dir_resp = ui.button(wid_n("aiusage.provider.folder", idx as u64), dir_rect);
    if dir_resp.hovered {
        ui.c.fill_rrect(dir_rect, 6.0, Color::white(0.08));
    }
    ui.c.icon(Icon::Folder, Rect::new(dir_rect.x + 4.0, dir_rect.y + 4.0, 14.0, 14.0), palette::TEXT_DIM);
    if dir_resp.clicked {
        st.cmd(Command::AiUsageOpenFolder(provider));
    }

    let mut y = hy + HEADER_H;
    let Some(snap) = snap else {
        let msg = empty_state_line(provider, ProviderStatus::NotFound, None);
        ui.c.text(&msg, Rect::new(inner_x, y, inner_w, 20.0), &TextStyle::footnote().color(palette::TEXT_DIM));
        return;
    };

    if snap.windows.is_empty() {
        let msg = empty_state_line(provider, snap.status, snap.status_note.as_deref());
        ui.c.text(&msg, Rect::new(inner_x, y, inner_w, 20.0), &TextStyle::footnote().color(palette::TEXT_DIM));
        return;
    }

    // Group windows (Antigravity groups under "Gemini models" and "Claude models").
    let mut grouped: BTreeMap<String, Vec<&UsageWindow>> = BTreeMap::new();
    let mut group_order: Vec<String> = Vec::new();
    for w in &snap.windows {
        let key = w.group.clone().unwrap_or_default();
        if !grouped.contains_key(&key) {
            group_order.push(key.clone());
        }
        grouped.entry(key).or_default().push(w);
    }
    let show_headers = group_order.len() > 1 || (group_order.len() == 1 && !group_order[0].is_empty());

    for g in group_order {
        if show_headers && !g.is_empty() {
            ui.c.text(
                &g,
                Rect::new(inner_x, y, inner_w, GROUP_H - 2.0),
                &TextStyle::footnote().weight(Weight::Semibold).color(palette::TEXT_DIM),
            );
            y += GROUP_H;
        }
        for w in grouped.get(&g).into_iter().flatten() {
            draw_window_row(ui, st, w, Rect::new(inner_x, y, inner_w, WIN_ROW_H), off);
            y += WIN_ROW_H;
        }
    }
}

fn draw_window_row(ui: &mut Ui, st: &AppState, w: &UsageWindow, r: Rect, off: i64) {
    let col = usage_color(w.used_pct, st.accent);
    let label = w.kind.label();
    let pct_text = format!("{:.0}%", w.used_pct.round());

    ui.c.text(&label, Rect::new(r.x, r.y, 120.0, 16.0), &TextStyle::footnote().weight(Weight::Semibold));
    ui.c.text(
        &pct_text,
        Rect::new(r.right() - 56.0, r.y, 56.0, 16.0),
        &TextStyle::footnote().weight(Weight::Semibold).tabular().right().color(col),
    );

    // Progress bar + even-usage pace marker.
    let bar = Rect::new(r.x, r.y + 19.0, r.w, BAR_H);
    ui.c.fill_rrect(bar, BAR_H / 2.0, Color::white(0.12));
    let frac = (w.used_pct / 100.0).clamp(0.0, 1.0);
    if frac > 0.0 {
        ui.c.fill_rrect(
            Rect::new(bar.x, bar.y, (bar.w * frac).max(4.0), bar.h),
            BAR_H / 2.0,
            col,
        );
    }
    if let Some(pace) = pace_pct(w, st.unix) {
        let px = (bar.x + bar.w * (pace / 100.0)).clamp(bar.x + 1.0, bar.right() - 2.0);
        ui.c.fill_rect(Rect::new(px, bar.y - 2.0, 1.5, bar.h + 4.0), Color::white(0.75));
    }

    // Subline: resets HH:MM (in X h Y m) · as of HH:MM · source · optional runout.
    let mut parts = Vec::new();
    if w.resets_at > 0 {
        let in_txt = fmt_duration(w.resets_at - st.unix);
        parts.push(format!("resets {} (in {in_txt})", fmt_hhmm(w.resets_at, off)));
    }
    if w.observed_at > 0 {
        parts.push(format!("as of {} · {}", fmt_hhmm(w.observed_at, off), w.source.label()));
    } else {
        parts.push(w.source.label().to_string());
    }
    if let Some(runout) = predict_runout(w, &st.store.ai_usage.history, st.unix) {
        parts.push(format!("runs out ~{}", fmt_hhmm(runout, off)));
    }
    let sub = parts.join(" · ");
    ui.c.text(
        &sub,
        Rect::new(r.x, r.y + 27.0, r.w, 15.0),
        &TextStyle::new(10.5).color(palette::TEXT_DIM),
    );
}

fn empty_state_line(provider: Provider, status: ProviderStatus, note: Option<&str>) -> String {
    if let Some(n) = note.filter(|s| !s.is_empty()) {
        return n.to_string();
    }
    match (provider, status) {
        (Provider::Codex, ProviderStatus::NotFound) => "Codex not found on this PC".into(),
        (Provider::Codex, _) => "No limits reported yet: run a Codex task".into(),
        (Provider::ClaudeCode, ProviderStatus::AuthExpired) => "Claude sign-in expired: open Claude Code".into(),
        (Provider::ClaudeCode, ProviderStatus::NotFound) => "Claude Code not found on this PC".into(),
        (Provider::ClaudeCode, _) => "Activity tracked · paste /usage for plan limits".into(),
        (Provider::Antigravity, ProviderStatus::NotFound) => "Antigravity not found on this PC".into(),
        (Provider::Antigravity, _) => "Open Antigravity, run /usage & paste to update".into(),
        (_, ProviderStatus::RateLimited) => "Rate-limited, retrying later".into(),
        _ => format!("{} waiting for data", provider.display_name()),
    }
}
