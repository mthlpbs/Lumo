//! Web AI companion workspace layout and settings (no API-based AI).
use crate::{
    commands::Command,
    gfx::TextStyle,
    pages::settings::draw_switch,
    state::AppState,
    ui::{wid, PillStyle, Ui},
};
use lumo_core::geom::{palette, Color, Rect};

const CARD: Color = Color::rgba(0.155, 0.155, 0.165, 1.0);

pub fn height(st: &AppState) -> f32 {
    st.ai.island_height.clamp(240.0, st.ai.max_island_height.max(240.0))
}

pub fn workspace_area(body: Rect) -> Rect {
    body.inset(12.0, 12.0)
}

pub fn next_wake(_st: &AppState) -> Option<f64> {
    None
}

pub fn settings(ui: &mut Ui, st: &mut AppState, area: Rect) -> f32 {
    let mut y = area.y;
    let x = area.x;
    let w = area.w;

    ui.c.text("Workspace", Rect::new(x + 4.0, y, w, 20.0), &TextStyle::footnote().color(palette::TEXT_DIM));
    y += 26.0;
    let card_h = 4.0 * 62.0;
    ui.c.fill_rrect(Rect::new(x, y, w, card_h), 13.0, CARD);

    let toggle = |ui: &mut Ui, id: &str, row_y: f32, label: &str, hint: &str, on: bool| -> bool {
        let r = Rect::new(x + 16.0, row_y, w - 32.0, 62.0);
        let resp = ui.button(wid(id), r);
        if resp.hovered {
            ui.c.fill_rrect(r, 7.0, Color::white(0.025));
        }
        ui.c.text(label, Rect::new(r.x, r.y + 10.0, r.w - 66.0, 22.0), &TextStyle::body());
        ui.c.text(hint, Rect::new(r.x, r.y + 33.0, r.w - 66.0, 18.0), &TextStyle::footnote().color(palette::TEXT_DIM));
        draw_switch(ui.c, Rect::new(r.right() - 46.0, r.y + 18.0, 46.0, 26.0), on, Color::rgba(0.16, 0.77, 0.36, 1.0));
        resp.clicked
    };

    if toggle(
        ui,
        "preferences.ai-gesture",
        y,
        "Open with left scroll",
        "Scroll left on the closed island to open AI websites.",
        st.settings.ai.horizontal_scroll,
    ) {
        st.settings.ai.horizontal_scroll = !st.settings.ai.horizontal_scroll;
        st.cmd(Command::SaveSettings);
    }
    y += 62.0;

    if toggle(
        ui,
        "preferences.ai-mobile",
        y,
        "Mobile layout",
        "Render AI websites in a clean mobile portrait layout.",
        st.settings.ai.mobile,
    ) {
        st.settings.ai.mobile = !st.settings.ai.mobile;
        st.cmd(Command::SaveSettings);
    }
    y += 62.0;

    if toggle(
        ui,
        "preferences.ai-keep-open",
        y,
        "Keep open",
        "Stay open when switching to another window.",
        st.settings.ai.keep_open,
    ) {
        st.settings.ai.keep_open = !st.settings.ai.keep_open;
        st.cmd(Command::SaveSettings);
    }
    y += 62.0;

    let size_row = Rect::new(x + 16.0, y, w - 32.0, 62.0);
    ui.c.text("Mini window size", Rect::new(size_row.x, size_row.y + 10.0, size_row.w - 86.0, 22.0), &TextStyle::body());
    ui.c.text(
        &format!("{} × {} · Resize freely from window edges", st.settings.ai.mini_width, st.settings.ai.mini_height),
        Rect::new(size_row.x, size_row.y + 33.0, size_row.w - 86.0, 18.0),
        &TextStyle::footnote().color(palette::TEXT_DIM),
    );
    if ui.pill(wid("preferences.ai-size-reset"), Rect::new(size_row.right() - 64.0, size_row.y + 17.0, 64.0, 28.0), "Reset", None, PillStyle::Utility).clicked {
        st.settings.ai.mini_width = 412;
        st.settings.ai.mini_height = 700;
        st.cmd(Command::SaveSettings);
    }
    y += 80.0;

    ui.c.text(
        "Built-in websites: ChatGPT, Gemini, Claude, and Muse. API keys and local provider chat have been removed.",
        Rect::new(x + 4.0, y, w - 8.0, 42.0),
        &TextStyle::footnote().color(palette::TEXT_DIM).wrap().top(),
    );
    y + 48.0
}
