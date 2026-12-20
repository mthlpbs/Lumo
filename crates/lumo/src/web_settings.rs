//! Built-in ad-blocking preference rendered inside Settings > Browser.
use crate::{
    commands::Command,
    gfx::TextStyle,
    state::AppState,
    ui::{wid, Ui},
};
use lumo_core::geom::{palette, Rect};

pub fn adblocking(ui: &mut Ui, st: &mut AppState, area: Rect) -> f32 {
    let r = Rect::new(area.x, area.y, area.w, 56.0);
    let enabled = st.settings.web.adblocking;
    ui.c.text("Block ads and trackers", Rect::new(r.x, r.y + 4.0, r.w - 58.0, 24.0), &TextStyle::body());
    ui.c.text(
        "Built-in ad and tracker blocking for Browser, Web Apps, and AI websites",
        Rect::new(r.x, r.y + 28.0, r.w - 58.0, 22.0),
        &TextStyle::footnote().color(palette::TEXT_DIM),
    );
    crate::pages::settings::draw_switch(ui.c, Rect::new(r.right() - 44.0, r.y + 18.0, 36.0, 20.0), enabled, st.accent);
    if ui.button(wid("web.adblocking.enabled"), r).clicked {
        st.settings.web.adblocking = !enabled;
        st.cmd(Command::SaveSettings);
    }
    let note_y = r.bottom() + 8.0;
    ui.c.text(
        "EasyList and EasyPrivacy are built into Lumo core. No downloads required. Reload open pages after changing.",
        Rect::new(r.x, note_y, r.w, 38.0),
        &TextStyle::footnote().wrap().top().color(palette::TEXT_DIM),
    );
    note_y + 46.0
}
