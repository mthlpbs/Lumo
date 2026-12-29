//! Optional features. Disabled add-ons stay asleep.

use crate::commands::Command;
use crate::gfx::TextStyle;
use crate::state::AppState;
use crate::ui::{wid, Ui};
use lumo_core::addons::ALL;
use lumo_core::geom::{palette, Color, Rect};

const HEIGHT: f32 = 64.0;
const GAP: f32 = 24.0;
const INSET: f32 = 8.0;

pub fn height(_st: &AppState) -> f32 { HEIGHT * 2.0 + GAP }

fn toggle(st: &mut AppState, id: &str) {
    let on = st.settings.addon_on(id);
    st.settings.set_addon(id, !on);
    st.cmd(Command::SaveSettings);
}

pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect) {
    let width = (area.w - GAP) / 2.0;
    // Two equal columns; each whole feature is a click target except AI usage
    // (which mirrors Eye protector: card opens Settings, switch toggles on/off).
    for (i, addon) in ALL.iter().enumerate() {
        let cell = Rect::new(area.x + (i % 2) as f32 * (width + GAP), area.y + (i / 2) as f32 * (HEIGHT + GAP), width, HEIGHT);
        let switch = Rect::new(cell.right() - INSET - 30.0, cell.y + 7.0, 30.0, 18.0);
        if addon.id == "ai_usage" {
            let open = ui.button(wid("addons.ai_usage.settings"), cell);
            let tog = ui.button(wid("addons.ai_usage"), switch.inset(-6.0, -6.0));
            if tog.clicked {
                toggle(st, addon.id);
            } else if open.clicked {
                st.cmd(Command::AiUsageSettings);
            }
            if open.hovered || tog.hovered || open.pressed || tog.pressed {
                ui.c.fill_rrect(cell, 9.0, Color::white(if open.pressed || tog.pressed { 0.10 } else { 0.06 }));
            }
        } else {
            let id = wid(match addon.id {
                "script" => "addons.script",
                "clipboard" => "addons.clipboard",
                _ => "addons.other",
            });
            let response = ui.button(id, cell);
            if response.clicked { toggle(st, addon.id); }
            if response.hovered || response.pressed {
                ui.c.fill_rrect(cell, 9.0, Color::white(if response.pressed { 0.10 } else { 0.06 }));
            }
        }
        let title = Rect::new(cell.x + INSET, cell.y + 4.0, cell.w - 2.0 * INSET - 42.0, 24.0);
        ui.c.text(addon.title, title, &TextStyle::body());
        super::settings::draw_switch(ui.c, switch, st.settings.addon_on(addon.id), st.accent);
        ui.c.text(addon.blurb, Rect::new(cell.x + INSET, cell.y + 30.0, cell.w - 2.0 * INSET, 30.0), &TextStyle::footnote().color(palette::TEXT_DIM).wrap().top());
    }
    let cell = Rect::new(area.x + width + GAP, area.y + HEIGHT + GAP, width, HEIGHT);
    let switch=Rect::new(cell.right()-INSET-30.,cell.y+7.,30.,18.);
    let open=ui.button(wid("addons.eye.settings"),cell);
    let toggle=ui.button(wid("addons.eye.toggle"),switch.inset(-6.,-6.));
    if toggle.clicked {
        st.settings.eyes.enabled=!st.settings.eyes.enabled;
        st.cmd(Command::SaveSettings);
    } else if open.clicked {
        st.cmd(Command::EyeSettings);
    }
    if open.hovered || toggle.hovered {ui.c.fill_rrect(cell,9.,Color::white(0.06));}
    ui.c.text("Eye protector",Rect::new(cell.x+INSET,cell.y+4.,width-54.,24.),&TextStyle::body());
    super::settings::draw_switch(ui.c,switch,st.settings.eyes.enabled,st.accent);
    ui.c.text("Breaks and sounds  ›",Rect::new(cell.x+INSET,cell.y+30.,width-16.,30.),&TextStyle::footnote().color(palette::TEXT_DIM).top());
    ui.c.fill_rect(Rect::new(area.center().x - 0.5, area.y + 8.0, 1.0, HEIGHT - 16.0), palette::BORDER);
    ui.c.fill_rect(Rect::new(area.center().x - 0.5, area.y + HEIGHT + GAP + 8.0, 1.0, HEIGHT - 16.0), palette::BORDER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumo_core::{settings::Settings, store::Store};
    #[test]
    fn script_switch_saves_both_on_and_off() {
        let mut st = AppState::new(Settings::default(), Store::default());
        assert!(!st.settings.addon_on("script"));
        toggle(&mut st, "script");
        assert!(st.settings.addon_on("script"));
        assert!(matches!(st.cmds.last(), Some(Command::SaveSettings)));
        toggle(&mut st, "script");
        assert!(!st.settings.addon_on("script"));
    }
}
