//! Website AI choices share Search's on-demand WebView2 profile.
use crate::{
    commands::Command,
    gfx::TextStyle,
    icons::Icon,
    state::{AppState, NoticeAction},
    ui::{wid, wid_n, KeyInput, Ui},
};
use lumo_core::geom::{palette, Color, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    ChatGpt,
    Gemini,
    Claude,
    Muse,
    Perplexity,
}
impl Site {
    pub fn id(self) -> u64 {
        match self { Self::ChatGpt=>1, Self::Gemini=>2, Self::Claude=>3, Self::Muse=>4, Self::Perplexity=>5 }
    }
    pub fn configured<'a>(self, settings: &'a lumo_core::settings::Settings) -> Option<&'a lumo_core::web::ChatSite> {
        settings.web.chat_sites.iter().find(|s|s.id==self.id())
    }
    pub const ALL: [Self; 4] = [
        Self::ChatGpt,
        Self::Gemini,
        Self::Claude,
        Self::Muse,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::ChatGpt => "chatgpt",
            Self::Gemini => "gemini",
            Self::Claude => "claude",
            Self::Muse => "muse",
            Self::Perplexity => "perplexity",
        }
    }
    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "gemini" => Self::Gemini,
            "claude" => Self::Claude,
            "muse" => Self::Muse,
            _ => Self::ChatGpt,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::Gemini => "Gemini",
            Self::Claude => "Claude",
            Self::Muse => "Muse",
            Self::Perplexity => "Perplexity AI",
        }
    }
    pub fn host(self) -> &'static str {
        match self {
            Self::ChatGpt => "chatgpt.com",
            Self::Gemini => "gemini.google.com",
            Self::Claude => "claude.ai",
            Self::Muse => "muse.ai",
            Self::Perplexity => "www.perplexity.ai",
        }
    }
    pub fn url(self) -> &'static str {
        match self {
            Self::ChatGpt => "https://chatgpt.com/",
            Self::Gemini => "https://gemini.google.com/app",
            Self::Claude => "https://claude.ai/",
            Self::Muse => "https://muse.ai/",
            Self::Perplexity => "https://www.perplexity.ai/",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Self::ChatGpt => Icon::ChatGpt,
            Self::Gemini => Icon::Gemini,
            Self::Claude => Icon::Claude,
            Self::Muse => Icon::Muse,
            Self::Perplexity => Icon::Perplexity,
        }
    }
    pub fn color(self) -> Color {
        match self {
            Self::ChatGpt => palette::TEXT,
            Self::Gemini => Color::hex(0x8AB4F8),
            Self::Claude => Color::hex(0xD97757),
            Self::Muse => Color::hex(0x0082FB),
            Self::Perplexity => Color::hex(0x6CCAD0),
        }
    }
    pub fn accepts(self, url: &str) -> bool {
        let Some(rest) = url.strip_prefix("https://") else {
            return cfg!(test) && url == "about:blank";
        };
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        host == self.host() || (self == Self::Perplexity && host == "perplexity.ai") || (self == Self::Muse && matches!(host,"www.muse.ai"|"app.muse.ai"))
    }
    pub fn script(self) -> String {
        include_str!("ai_sites_bridge.js")
            .replace(
                "__LUMO_SITE__",
                &serde_json::to_string(self.name()).unwrap(),
            )
            .replace(
                "__LUMO_HOST__",
                &serde_json::to_string(self.host()).unwrap(),
            )
            .replace("__LUMO_TEST__", if cfg!(test) { "true" } else { "false" })
    }
}
#[derive(Clone, Debug)]
pub struct Reply {
    pub site: Site,
    pub url: String,
    pub preview: String,
}
#[derive(Default)]
pub struct State {
    pub attempted: bool,
    pub selected: Option<Site>,
    pub menu: bool,
    pub row: usize,
    pub first_row: usize,
    pub hint: Option<&'static str>,
    pub url: String,
    pub error: String,
    pub web_ready: bool,
    pub web_visible: bool,
    pub working: bool,
    pub ready: Option<Reply>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Working,
    Ready(String),
    Idle,
    DismissMenu,
}
pub fn event(site: Site, source: &str, json: &str) -> Option<Event> {
    if !site.accepts(source) || json.len() > 8192 {
        return None;
    }
    let data: serde_json::Value = serde_json::from_str(json).ok()?;
    if data.get("channel")?.as_str()? != "lumo.ai-site" {
        return None;
    }
    match data.get("kind")?.as_str()? {
        "working" => Some(Event::Working),
        "idle" => Some(Event::Idle),
        "dismiss" => Some(Event::DismissMenu),
        "ready" => {
            let preview = data
                .get("text")?
                .as_str()?
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            (!preview.is_empty()).then(|| Event::Ready(preview.chars().take(240).collect()))
        }
        _ => None,
    }
}
pub fn clear_ready(st: &mut AppState) {
    st.ai.sites.ready = None;
    if st
        .notice
        .as_ref()
        .is_some_and(|n| matches!(n.action, Some(NoticeAction::OpenAiSite(_))))
    {
        st.notice = None;
    }
}
pub fn announce_ready(st: &mut AppState) {
    let Some(reply) = st.ai.sites.ready.as_ref() else {
        return;
    };
    let (site, preview) = (reply.site, reply.preview.clone());
    st.notify(
        site.icon(),
        site.color(),
        format!("{} reply ready", site.name()),
        preview,
        0.0,
        Some(NoticeAction::OpenAiSite(site)),
    );
    st.set_notice_inline(crate::state::InlineAction::Hide);
}
pub const BAR_H: f32 = 44.0;
pub fn web_rect(area: Rect) -> Rect {
    Rect::new(
        area.x,
        area.y + BAR_H,
        area.w,
        (area.h - BAR_H).max(1.0),
    )
}

pub fn toolbar(area: Rect) -> Rect {
    Rect::new(area.x, area.y, area.w, BAR_H)
}
pub fn hint_rect(area: Rect) -> Rect {
    let w = 136.0_f32.min((area.w - 16.0).max(80.0));
    Rect::new((area.right() - w - 10.0).max(area.x + 8.0), area.y + BAR_H + 4.0, w, 24.0)
}
pub fn menu_rect(area: Rect, _web: bool) -> Rect {
    let width = 220.0_f32.min((area.w - 16.0).max(120.0));
    Rect::new(
        (area.center().x - width * 0.5).clamp(area.x + 8.0, (area.right() - width - 8.0).max(area.x + 8.0)),
        area.y + BAR_H + 4.0,
        width,
        (14.0 + Site::ALL.len() as f32 * 39.0).min((area.h - BAR_H - 12.0).max(60.0)),
    )
}
pub fn covers(area: Rect, web: bool, menu: bool, _hint: bool) -> Vec<Rect> {
    if menu {
        vec![menu_rect(area, web)]
    } else {
        Vec::new()
    }
}
pub fn draw_web(ui: &mut Ui, st: &mut AppState, area: Rect, full: bool) {
    let selected = st.ai.sites.selected.unwrap_or_else(|| Site::from_key(&st.settings.ai.last_site));
    st.ai.sites.selected = Some(selected);
    let win_r = if full {
        crate::ai_window::CORNER_RADIUS
    } else if crate::pill::on(st.settings.theme) {
        30.0
    } else {
        22.0
    };

    ui.c.fill_rrect(area, win_r, Color::black(1.0));
    let bar_cy = area.y + BAR_H * 0.5;
    let mut hint: Option<&'static str> = None;

    let button = |x| Rect::new(area.x+x,bar_cy-13.0,26.0,26.0);
    let r_close = ui.icon_button(wid("ai.close"),button(9.0),Icon::Close,palette::TEXT_DIM,14.0);
    if r_close.clicked {
        st.cmd(Command::CloseAi);
    }
    if r_close.hovered {
        hint = Some("Close");
    }

    let r_exp = ui.icon_button(wid("ai.open-full"),button(37.0),if full { Icon::ExitMiniPlayer } else { Icon::MiniPlayer },palette::TEXT_DIM,15.0);
    if r_exp.clicked {
        st.cmd(if full { Command::ReturnAiToIsland } else { Command::OpenAiWindow });
    }
    if r_exp.hovered {
        hint = Some(if full { "Return to island" } else { "Open window" });
    }

    // Center: island site-switcher pill
    let name = selected.name();
    let name_st = TextStyle::footnote().weight(crate::gfx::Weight::Medium);
    let name_w = ui.c.measure(name, &name_st, 120.0).0;
    let pill_w = (name_w + 52.0).clamp(80.0, (area.w - 168.0).max(80.0));
    let pick = Rect::from_center(lumo_core::geom::Point::new(area.center().x - 10.0, bar_cy), pill_w, 28.0);
    let response = ui.button(wid("ai.providers"), pick);
    ui.c.fill_rrect(
        pick,
        14.0,
        Color::white(if st.ai.sites.menu || response.pressed { 0.12 } else if response.hovered { 0.09 } else { 0.0 }),
    );
    ui.c.icon(selected.icon(), Rect::from_center(lumo_core::geom::Point::new(pick.x + 14.0, bar_cy), 14.0, 14.0), selected.color());
    ui.c.text(name, Rect::new(pick.x + 26.0, pick.y, (pick.w - 44.0).max(10.0), pick.h), &name_st.color(palette::TEXT));
    ui.c.icon(Icon::ChevronDown, Rect::from_center(lumo_core::geom::Point::new(pick.right() - 11.0, bar_cy), 10.0, 10.0), palette::TEXT_DIM);
    if response.clicked {
        st.ai.sites.menu = !st.ai.sites.menu;
        st.ai.sites.row = Site::ALL.iter().position(|s| *s == selected).unwrap_or(0);
    }

    // Right: quiet ghost controls (Mobile/Desktop, Pin, Reload)
    let mut rx = area.right() - 10.0 - 24.0;
    let reload_r = Rect::new(rx, bar_cy - 12.0, 24.0, 24.0);
    rx -= 26.0;
    let pin_r = Rect::new(rx, bar_cy - 12.0, 24.0, 24.0);
    rx -= 26.0;
    let dev_r = Rect::new(rx, bar_cy - 12.0, 24.0, 24.0);

    let r_rel = ui.icon_button(wid("ai.reload"), reload_r, Icon::Refresh, palette::TEXT_DIM, 13.0);
    if r_rel.clicked { st.cmd(Command::ReloadAi); }
    if r_rel.hovered { hint = Some("Reload"); }

    let pinned = st.settings.ai.keep_open;
    let r_pin = ui.icon_button(wid("ai.keep-open"), pin_r, if pinned { Icon::PinFill } else { Icon::Pin }, if pinned { st.accent } else { palette::TEXT_DIM }, 13.0);
    if r_pin.clicked { st.cmd(Command::ToggleAiKeepOpen); }
    if r_pin.hovered { hint = Some(if pinned { "Keep open: On" } else { "Keep open: Off" }); }

    let mobile = st.settings.ai.mobile;
    let r_dev = ui.icon_button(wid("ai.device"), dev_r, if mobile { Icon::Phone } else { Icon::Desktop }, if mobile { st.accent } else { palette::TEXT_DIM }, 13.5);
    if r_dev.clicked { st.cmd(Command::ToggleAiMobile); }
    if r_dev.hovered { hint = Some(if mobile { "Mobile layout" } else { "Desktop layout" }); }

    st.ai.sites.hint = hint;

    // WebView viewport cleanly BELOW the top bar — zero overlap with website UI.
    let page = web_rect(area);
    if st.ai.sites.web_visible && full == st.ai.full_open {
        ui.c.web_aperture(page, 10.0);
    }
    if !st.ai.sites.web_ready && st.ai.sites.error.is_empty() {
        crate::web_chrome::loading(ui,page,selected.color(),st.power.saver);
    }
    if !st.ai.sites.error.is_empty() {
        let r = Rect::new(page.x + 24.0, page.y + 42.0, page.w - 48.0, 120.0);
        ui.c.text(&st.ai.sites.error, r, &TextStyle::body().wrap().top().center());
        if ui
            .pill(
                wid("ai.site.retry"),
                Rect::new(page.center().x - 50.0, r.bottom() + 12.0, 100.0, 32.0),
                "Try again",
                None,
                crate::ui::PillStyle::Utility,
            )
            .clicked
        {
            st.cmd(Command::SelectAiSite(Some(selected)));
        }
    }
    draw_menu(ui, st, area, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_bridge_rejects_other_origins_and_bounds_previews() {
        let data =
            serde_json::json!({"channel":"lumo.ai-site","kind":"ready","text":" λ ".repeat(500)})
                .to_string();
        assert_eq!(
            event(Site::ChatGpt, "https://chatgpt.com/", &data),
            Some(Event::Ready("λ ".repeat(120)))
        );
        for source in [
            "http://chatgpt.com/",
            "https://chatgpt.com.evil.test/",
            "https://chatgpt.com@evil.test/",
            "https://claude.ai/",
            "file:///chatgpt.com",
        ] {
            assert!(event(Site::ChatGpt, source, &data).is_none());
        }
        assert!(event(Site::ChatGpt, Site::ChatGpt.url(), &"x".repeat(8193)).is_none());
        assert!(event(
            Site::Muse,
            Site::Muse.url(),
            r#"{"channel":"wrong","kind":"working"}"#
        )
        .is_none());
    }
    #[test]
    fn overlay_and_menu_fit_short_and_narrow_hosts() {
        for (w, h) in [
            (320.0, 240.0),
            (360.0, 360.0),
            (560.0, 680.0),
            (1400.0, 1000.0),
        ] {
            let area = Rect::new(33.0, 17.0, w, h);
            for r in covers(area, true, true, true) {
                assert!(
                    r.x >= area.x
                        && r.y >= area.y
                        && r.right() <= area.right()
                        && r.bottom() <= area.bottom()
                );
            }
        }
    }
    #[test]
    fn website_ready_notice_is_persistent_and_opens_the_provider() {
        let mut st = AppState::new(Default::default(), Default::default());
        st.ai.sites.ready = Some(Reply {
            site: Site::Muse,
            url: Site::Muse.url().into(),
            preview: "Finished answer".into(),
        });
        announce_ready(&mut st);
        let notice = st.notice.as_ref().unwrap();
        assert!(notice.is_ai_reply());
        assert_eq!(notice.action, Some(NoticeAction::OpenAiSite(Site::Muse)));
        assert_eq!(notice.subtitle, "Finished answer");
        assert_eq!(notice.inline, Some(crate::state::InlineAction::Hide));
        clear_ready(&mut st);
        assert!(st.notice.is_none() && st.ai.sites.ready.is_none());
    }
}
pub fn draw_menu(ui: &mut Ui, st: &mut AppState, area: Rect, web: bool) {
    if !st.ai.sites.menu {
        return;
    }
    let menu = menu_rect(area, web);
    if ui.input.just_pressed
        && ui.input.press_pos.or(ui.input.mouse).is_some_and(|p| {
            !menu.contains(p)
                && !toolbar(area).contains(p)
                && !(!web && Rect::new(area.x, area.y, 90.0, 36.0).contains(p))
        })
    {
        st.ai.sites.menu = false;
        ui.input.clicked = None;
        ui.input.just_pressed = false;
        return;
    }
    let sites = Site::ALL;
    let count = sites.len();
    st.ai.sites.row = st.ai.sites.row.min(count.saturating_sub(1));
    let mut chosen = None;
    if ui.hovered(menu) && ui.input.wheel != 0.0 {
        st.ai.sites.row = if ui.input.wheel < 0.0 {
            (st.ai.sites.row + 1).min(count - 1)
        } else {
            st.ai.sites.row.saturating_sub(1)
        };
        ui.input.wheel = 0.0;
    }
    for key in &ui.input.keys {
        match key {
            KeyInput::Down => st.ai.sites.row = (st.ai.sites.row + 1) % count,
            KeyInput::Up => st.ai.sites.row = (st.ai.sites.row + count - 1) % count,
            KeyInput::Escape => st.ai.sites.menu = false,
            KeyInput::Enter => chosen = Some(st.ai.sites.row),
            _ => {}
        }
    }
    ui.c.fill_rrect(menu, 14.0, Color::hex(0x252529));
    ui.c.stroke_rrect(menu.inset(0.5, 0.5), 14.0, Color::white(0.14), 1.0);
    let visible = count.min(((menu.h - 14.0) / 28.0).floor().max(1.0) as usize).min(8);
    if st.ai.sites.row < st.ai.sites.first_row {
        st.ai.sites.first_row = st.ai.sites.row;
    }
    if st.ai.sites.row >= st.ai.sites.first_row + visible {
        st.ai.sites.first_row = st.ai.sites.row + 1 - visible;
    }
    st.ai.sites.first_row = st.ai.sites.first_row.min(count - visible);
    let row_height = ((menu.h - 14.0) / visible as f32).min(39.0);
    for index in st.ai.sites.first_row..(st.ai.sites.first_row + visible) {
        let site = sites[index];
        let row = Rect::new(
            menu.x + 6.0,
            menu.y + 7.0 + (index - st.ai.sites.first_row) as f32 * row_height,
            menu.w - 12.0,
            row_height - 1.0,
        );
        let response = ui.button(wid_n("ai.provider", index as u64), row);
        if response.hovered || index == st.ai.sites.row {
            ui.c.fill_rrect(row, 9.0, Color::white(0.08));
        }
        ui.c.icon(
            site.icon(),
            Rect::new(row.x + 10.0, row.center().y - 10.0, 20.0, 20.0),
            site.color(),
        );
        ui.c.text(
            site.name(),
            Rect::new(row.x + 42.0, row.y, row.w - 74.0, row.h),
            &TextStyle::body(),
        );
        if Some(site) == st.ai.sites.selected {
            ui.c.icon(
                Icon::Check,
                Rect::new(row.right() - 25.0, row.y + 12.0, 14.0, 14.0),
                palette::BLUE,
            );
        }
        if response.clicked {
            chosen = Some(index);
        }
    }
    if let Some(index) = chosen {
        st.ai.sites.menu = false;
        st.cmd(Command::SelectAiSite(Some(sites[index])));
    }
}
