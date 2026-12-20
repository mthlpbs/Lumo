//! Redesigned local-only Search inside the island.
//! Empty query shows ONLY pinned apps (including Lumo Browser and installed Web
//! Apps) in a clean tile dock with drag-to-reorder. Typing searches local apps,
//! installed Web Apps, Windows settings, and enabled local integrations.
//! No web search fallback, no search suggestions, and no recent/frequent clutter.
use crate::state::AppState;
use lumo_core::search::{Entry, Group, Target, WindowsSetting};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub struct Scan {
    pub request: u64,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct State {
    pub active: bool,
    pub context_menu: bool,
    pub web_url: Option<String>,
    pub launcher_mode: bool,
    pub home_return: Option<String>,
    pub web_error: String,
    pub web_ready: bool,
    pub web_visible: bool,
    pub detached: bool,
    pub navigation: crate::search_web::Navigation,
    pub address: String,
    pub address_dirty: bool,
    pub address_editing: bool,
    pub address_suggestions: Vec<String>,
    pub address_selected: Option<usize>,
    pub view: Option<View>,
    pub saved_view: Option<View>,
    pub icons: std::collections::HashMap<String, Option<crate::gfx::Image>>,
    pub icon_pending: Option<Scan>,
    pub apps: Vec<Entry>,
    pub integrations: Vec<Entry>,
    pub integrations_pending: Option<Scan>,
    pub integrations_request: u64,
    pub integrations_warning: String,
    pub action_pending: bool,
    pub notice: String,
    pub loaded_at: Option<f64>,
    pub pending: Option<Scan>,
    pub request: u64,
    pub error: String,
    pub suggestions: Lookup,
    pub browser_transition: Option<f64>,
    pub transition_query: String,
}

#[derive(Default)]
pub struct Lookup {
    pub address: bool,
    pub query: String,
    pub due: Option<f64>,
    pub serial: u64,
    pub pending: Option<(u64, Arc<crate::services::http::Cancel>)>,
}

impl Lookup {
    pub fn cancel(&mut self) {
        if let Some((_, cancel)) = self.pending.take() {
            cancel.cancel();
        }
        self.due = None;
        self.query.clear();
        self.serial = self.serial.wrapping_add(1);
    }
}

pub struct SuggestionsEvent {
    pub request: u64,
    pub query: String,
    pub items: Vec<String>,
}

pub struct Event {
    pub request: u64,
    pub result: Result<Vec<Entry>, String>,
}

pub struct IconEvent {
    pub request: u64,
    pub images: Vec<(String, Option<crate::gfx::Image>)>,
}

impl State {
    pub fn embedded(&self) -> bool {
        self.web_url.is_some() && !self.detached && !self.launcher_mode
    }
    pub fn cancel(&mut self) {
        self.suggestions.cancel();
        self.address_suggestions.clear();
        self.address_selected = None;
        self.address_editing = false;
        if let Some(scan) = &self.icon_pending {
            scan.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(scan) = &self.pending {
            scan.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(scan) = &self.integrations_pending {
            scan.cancel.store(true, Ordering::Relaxed);
        }
    }
    pub fn apply(&mut self, event: Event, now: f64, enabled: bool) {
        if self.pending.as_ref().is_none_or(|p| p.request != event.request) {
            return;
        }
        let cancelled = self.pending.take().unwrap().cancel.load(Ordering::Relaxed);
        if cancelled || !enabled {
            return;
        }
        match event.result {
            Ok(apps) => {
                self.apps = apps;
                self.loaded_at = Some(now);
                self.error.clear();
            }
            Err(error) => {
                self.error = error;
                self.loaded_at = Some(now);
            }
        }
    }
}

pub const WIDTH: f32 = 580.0;
const PAD_X: f32 = 18.0;
const INPUT_TOP: f32 = 16.0;
const INPUT_H: f32 = 44.0;
const LIST_TOP: f32 = INPUT_TOP + INPUT_H + 14.0; // 74
const ROW: f32 = 46.0;
const MAX_ROWS: usize = 6;
pub const HEIGHT: f32 = LIST_TOP + ROW * MAX_ROWS as f32 + 16.0;

const TILE_W: f32 = 42.0;
const TILE_H: f32 = 40.0;
const TILE_GAP_X: f32 = 4.0;
const TILE_GAP_Y: f32 = 4.0;
const TILE_COLS: usize = 7;

const MAX_DOCK_ROWS: usize = 2;

pub fn service_action_id(name: &str, start: bool) -> crate::ui::WidgetId {
    crate::ui::wid_n(
        if start { "search.service.start" } else { "search.service.stop" },
        crate::ui::wid(name),
    )
}

fn result_id(entry: &Entry, position: usize) -> crate::ui::WidgetId {
    if matches!(entry.target, Target::AppCommand { .. }) {
        crate::ui::wid_n("search.code-result", crate::ui::wid(&entry.id))
    } else {
        crate::ui::wid_n("search.result", position as u64)
    }
}

pub struct View {
    pub query: String,
    entries: Vec<Entry>,
    results: Vec<usize>,
    pub selected: usize,
    list_scroll: ListScroll,
    dirty: bool,
    pub suggestions: Vec<String>,
    recent_keyboard: bool,
    dock_row_offset: usize,
    hover:Option<(usize,f64)>,
    picking: bool,
    pin_drag: Option<String>,
}

impl View {
    pub fn new(st: &AppState) -> Self {
        let mut view = Self {
            query: String::new(),
            entries: entries(st),
            results: vec![],
            selected: 0,
            list_scroll: ListScroll::default(),
            dirty: true,
            suggestions: vec![],
            recent_keyboard: false,
            dock_row_offset: 0,
            hover:None,
            picking:false,
            pin_drag: None,
        };
        view.rank(st);
        view
    }

    pub fn navigate(&mut self, delta: isize) {
        self.list_scroll.reveal = true;
        self.recent_keyboard = true;
        let count = self.results.len();
        if count == 0 {
            self.selected = 0;
            return;
        }
        self.selected = (self.selected as isize + delta).clamp(0, count.saturating_sub(1) as isize) as usize;
    }

    pub fn width(&self)->f32 {
        if !self.query.trim().is_empty(){return WIDTH;}
        let slots=self.results.len().clamp(1,TILE_COLS);
        24. + (slots+1) as f32*(TILE_W+TILE_GAP_X) - TILE_GAP_X
    }

    pub fn height(&self, st: &AppState) -> f32 {
        let notice = if st.search.notice.is_empty() { 0.0 } else { 28.0 };
        let base = if self.query.trim().is_empty() {
            let rows = self.results.len().div_ceil(TILE_COLS).clamp(1, MAX_DOCK_ROWS);
            18. + rows as f32 * TILE_H + (rows-1) as f32*TILE_GAP_Y
                + if self.hover.is_some() || self.recent_keyboard {19.}else{0.}
        } else if !self.results.is_empty() {
            LIST_TOP + ROW * self.results.len().min(MAX_ROWS) as f32 + 16.0
        } else {
            LIST_TOP + 96.0
        };
        base + notice
    }

    pub fn selected(&self) -> Option<Entry> {
        self.results.get(self.selected).and_then(|&i| self.entries.get(i).cloned())
    }

    pub fn result_at(&mut self, id: crate::ui::WidgetId) -> Option<Entry> {
        if let Some(pos) = self
            .results
            .iter()
            .position(|i| id == crate::ui::wid_n("search.recent", crate::ui::wid(&self.entries[*i].id)))
        {
            self.selected = pos;
            return self.selected();
        }
        let pos = self
            .results
            .iter()
            .enumerate()
            .position(|(p, i)| result_id(&self.entries[*i], p) == id)?;
        self.selected = pos;
        self.selected()
    }

    fn rank(&mut self, st: &AppState) {
        let old = self.entries.len();
        self.entries.retain(|e| crate::services::search_integrations::target_available(&e.target));
        if self.entries.len() != old {
            self.dirty = true;
        }
        if self.dirty {
            self.results = if self.picking {
                self.entries.iter().enumerate().filter(|(_,e)|e.pinnable() && e.enabled(&st.settings.search) && !st.store.search_pins.contains(&e.id)).map(|(i,_)|i).collect()
            }else if self.query.trim().is_empty() {
                lumo_core::search::launch_strip(
                    &self.entries,
                    &st.settings.search,
                    &st.store.search_usage,
                    &st.store.search_pins,
                )
            } else {
                lumo_core::search::ranked_with_pins(
                    &self.entries,
                    &self.query,
                    None,
                    &st.settings.search,
                    &st.store.search_pins,
                )
            };
            self.selected = self.selected.min(self.results.len().saturating_sub(1));
            self.dirty = false;
        }
    }
}

#[derive(Default)]
struct ListScroll {
    position: f32,
    target: f32,
    velocity: f32,
    last: Option<f64>,
    reveal: bool,
}

impl ListScroll {
    fn update(&mut self, wheel: f32, height: f32, count: usize, selected: usize, now: f64, animate: bool) -> bool {
        let max = (count as f32 * ROW - height).max(0.0);
        self.target = (self.target - wheel * ROW).clamp(0.0, max);
        if self.reveal {
            let top = selected as f32 * ROW;
            if top < self.target {
                self.target = top;
            }
            if top + ROW > self.target + height {
                self.target = top + ROW - height;
            }
            self.target = self.target.clamp(0.0, max);
            self.reveal = false;
        }
        self.position = self.position.clamp(0.0, max);
        let dt = self.last.map_or(1.0 / 60.0, |last| (now - last).clamp(0.0, 0.05) as f32);
        self.last = Some(now);
        if !animate {
            self.position = self.target;
            self.velocity = 0.0;
            return false;
        }
        let dt = crate::pages::media::step_dt(dt, self.velocity, self.position, self.target);
        crate::pages::media::follow(&mut self.position, &mut self.velocity, self.target, 26.0, dt);
        if self.position < 0.0 || self.position > max {
            self.position = self.position.clamp(0.0, max);
            self.velocity = 0.0;
        }
        !crate::pages::media::settle(&mut self.position, &mut self.velocity, self.target, 0.15, 2.0)
    }
}

pub fn apply_suggestions(_st: &mut AppState, _event: SuggestionsEvent) {}
pub fn suggestion_query(_st: &mut AppState) -> Option<String> {
    None
}

pub fn refresh(st: &mut AppState) {
    let entries = entries(st);
    if let Some(view) = st.search.view.as_mut() {
        view.entries = entries.clone();
        view.dirty = true;
    }
    if let Some(view) = st.search.saved_view.as_mut() {
        view.entries = entries;
        view.dirty = true;
    }
}

pub fn entries(st: &AppState) -> Vec<Entry> {
    let mut entries = Vec::new();
    if st.settings.search.web {
        entries.push(lumo_core::search::browser_entry());
        for wa in &st.store.web_apps {
            let host = wa.host();
            let kw = format!("{host} web app {}", wa.url);
            entries.push(Entry::new(
                wa.entry_id(),
                wa.name.clone(),
                host,
                &kw,
                Group::WebApp,
                Target::WebApp {
                    id: wa.id.clone(),
                    url: wa.url.clone(),
                },
            ));
        }
    }
    entries.extend(st.search.apps.iter().cloned());
    for setting in WindowsSetting::ALL {
        entries.push(Entry::new(
            format!("windows-{setting:?}"),
            setting.title().into(),
            "Windows Settings".into(),
            &format!("{} settings", setting.keywords()),
            Group::Settings,
            Target::Windows(setting),
        ));
    }
    entries.extend(
        st.search
            .integrations
            .iter()
            .filter(|e| e.enabled(&st.settings.search) && crate::services::search_integrations::target_available(&e.target))
            .cloned(),
    );
    entries
}

pub fn site_icon(c:&mut crate::gfx::Canvas,image:&crate::gfx::Image,r:lumo_core::geom::Rect){
    let size=r.w.min((image.width as f32/c.scale()*1.45).max(20.));
    c.image(image,lumo_core::geom::Rect::from_center(r.center(),size,size),size*0.14);
}

fn draw_entry_icon(
    ui: &mut crate::ui::Ui,
    st: &AppState,
    entry: &Entry,
    r: lumo_core::geom::Rect,
    missing: &mut Vec<(String, Target)>,
) {
    use crate::{
        gfx::{TextStyle, Weight},
        icons::Icon,
    };
    use lumo_core::geom::{palette, Color};

    if entry.is_browser() {
        ui.c.icon(Icon::Globe, r.inset(3.0, 3.0), st.accent);
    } else if let Some(Some(image)) = st.search.icons.get(&entry.id) {
        if entry.is_web_app(){site_icon(ui.c,image,r);}else{ui.c.image(image,r,5.0);}
    } else if entry.is_web_app() {
        let letter = entry
            .title
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "W".into());
        ui.c.fill_rrect(r, 7.0, st.accent.mul_alpha(0.22));
        ui.c.text(&letter, r, &TextStyle::new(14.0).weight(Weight::Semibold).center().color(st.accent));
        if !st.search.icons.contains_key(&entry.id) {
            missing.push((entry.id.clone(), entry.target.clone()));
        }
    } else {
        let icon = match entry.target {
            Target::App(_) => Icon::App,
            Target::Windows(_) | Target::Service(_) => Icon::Gear,
            _ if entry.group == Group::PowerToys => power_toy_glyph(&entry.id),
            Target::Launch { .. } | Target::AppCommand { .. } => Icon::App,
            _ => Icon::Search,
        };
        ui.c.icon(
            icon,
            r.inset(3.0, 3.0),
            if entry.group == Group::PowerToys { Color::hex(0xA6C9FA) } else { palette::TEXT_DIM },
        );
        if st.search.active && st.search.icon_pending.is_none() && !st.power.saver && !st.search.icons.contains_key(&entry.id) {
            if matches!(entry.target, Target::App(_)) {
                missing.push((entry.id.clone(), entry.target.clone()));
            } else if let Some(path) = &entry.icon_path {
                missing.push((
                    entry.id.clone(),
                    Target::Launch {
                        path: path.clone(),
                        arguments: String::new(),
                    },
                ));
            }
        }
    }
}

pub fn draw(ui: &mut crate::ui::Ui, st: &mut AppState, body: lumo_core::geom::Rect) {
    use crate::{
        commands::Command,
        gfx::{TextStyle, Weight},
        icons::Icon,
        ui::{wid, wid_n},
    };
    use lumo_core::geom::{palette, Color, Rect};

    let Some(mut view) = st.search.view.take() else {
        return;
    };
    let rect = |x, y, w, h| Rect::new(body.x + x, body.y + y, w, h);

    let input=crate::ui::TextInputResp{
        submitted:ui.input.keys.iter().any(|k|matches!(k,crate::ui::KeyInput::Enter)),
        ..Default::default()
    };
    let mut missing = Vec::new();
    let mut execute = None;

    if view.query.trim().is_empty() {
        view.rank(st);
        let cols=view.results.len().clamp(1,TILE_COLS);
        let pitch=((body.w-24.)/(cols+1) as f32).clamp(1.,TILE_W+TILE_GAP_X);
        let grid_w=pitch*cols as f32;
        let origin=body.center().x-(grid_w+pitch)*0.5;
        let header_y=body.y+9.;
        let add=Rect::from_center(lumo_core::geom::Point::new(origin+grid_w+pitch*0.5,header_y+TILE_H*0.5),34.,34.);
        let b=ui.button(wid("launcher.add"),add);
        ui.c.fill_rrect(add,17.,Color::white(if b.hovered{0.20}else{0.105}));
        ui.c.icon(if view.picking{Icon::Close}else{Icon::Plus},add.inset(8.,8.),palette::TEXT);
        let mut caption=None;
        if b.hovered {
            caption=Some(if view.picking{"Done".into()}else{"Add apps".into()});
            view.hover=Some((usize::MAX,ui.now));
        }else if view.hover.is_some_and(|h|h.0==usize::MAX){view.hover=None;}
        if b.clicked {
            view.hover=None;view.picking=!view.picking;
            view.dirty=true;view.selected=0;view.dock_row_offset=0;
            view.rank(st);
        }
        if view.results.is_empty(){
            ui.c.text(if view.picking{"All set"}else{"Apps"},Rect::new(origin,header_y,grid_w,TILE_H),&TextStyle::footnote().center().color(palette::TEXT_DIM));
        }else{
            let total_rows = view.results.len().div_ceil(TILE_COLS);
            let max_offset = total_rows.saturating_sub(MAX_DOCK_ROWS);
            let dock_y = header_y;
            let dock_h = MAX_DOCK_ROWS as f32 * TILE_H + TILE_GAP_Y;
            let dock_rect = Rect::new(origin, dock_y, grid_w, dock_h);
            let wheel = ui.wheel_in(dock_rect);
            if wheel != 0.0 && max_offset > 0 {
                view.recent_keyboard = false;
                view.dock_row_offset = (view.dock_row_offset as isize - if wheel > 0.0 { 1 } else { -1 })
                    .clamp(0, max_offset as isize) as usize;
            }
            if view.recent_keyboard {
                let sel_row = view.selected / TILE_COLS;
                if sel_row < view.dock_row_offset {
                    view.dock_row_offset = sel_row;
                } else if sel_row >= view.dock_row_offset + MAX_DOCK_ROWS {
                    view.dock_row_offset = sel_row + 1 - MAX_DOCK_ROWS;
                }
            }
            view.dock_row_offset = view.dock_row_offset.min(max_offset);

            let pointer = ui.input.released.map(|(_, p)| p).or(ui.input.mouse);
            let owner = ui.input.pressed_id.or(ui.input.released.map(|(id, _)| id));
            if let Some((start, point)) = ui.input.press_pos.zip(pointer) {
                if (point.x - start.x).hypot(point.y - start.y) >= 5.0 && (ui.input.down || ui.input.released.is_some()) {
                    if let Some(index) = view
                        .results
                        .iter()
                        .find(|i| owner == Some(wid_n("search.recent", wid(&view.entries[**i].id))))
                    {
                        view.pin_drag = Some(view.entries[*index].id.clone());
                    }
                }
            }
            let dragging = view.pin_drag.is_some();
            let mut drop_target = None;

            let start_idx = view.dock_row_offset * TILE_COLS;
            let take_n = MAX_DOCK_ROWS * TILE_COLS;
            for (pos, &entry_idx) in view.results.iter().enumerate().skip(start_idx).take(take_n) {
                let entry = &view.entries[entry_idx];
                let rel = pos - start_idx;
                let col = rel % TILE_COLS;
                let row = rel / TILE_COLS;
                let tx=origin+col as f32*pitch;
                let ty = dock_y + row as f32 * (TILE_H + TILE_GAP_Y);
                let tile = Rect::new(tx+1.,ty,(pitch-2.).max(1.),TILE_H);
                let resp = ui.button(wid_n("search.recent", wid(&entry.id)), tile);

                if resp.hovered || resp.pressed {
                    ui.c.fill_rrect(tile, 12.0, Color::white(if resp.pressed { 0.11 } else { 0.065 }));
                }
                if view.recent_keyboard && view.selected == pos {
                    ui.c.stroke_rrect(tile.inset(0.5, 0.5), 12.0, st.accent, 1.2);
                }
                let card = Rect::from_center(tile.center(),tile.w.min(40.),tile.w.min(40.));
                let mut pad=6.;
                if resp.hovered && !st.power.saver {
                    if view.hover.map(|v|v.0)!=Some(pos){view.hover=Some((pos,ui.now));}
                    let t=((ui.now-view.hover.unwrap().1)/0.16).clamp(0.,1.) as f32;
                    pad-=2.5*(1.-(1.-t).powi(3));
                    if t<1.{ui.request_anim();}
                }else if view.hover.map(|v|v.0)==Some(pos){view.hover=None;}
                draw_entry_icon(ui,st,entry,card.inset(pad,pad),&mut missing);
                if resp.hovered || (view.recent_keyboard && view.selected==pos) {
                    caption=Some(entry.title.clone());
                    if resp.hovered && st.power.saver {view.hover=Some((pos,ui.now));}
                }

                if dragging && pointer.is_some_and(|p| tile.contains(p)) {
                    drop_target = Some(entry.id.clone());
                    ui.c.stroke_rrect(tile.inset(0.5, 0.5), 12.0, st.accent, 1.5);
                }
                if resp.clicked && view.picking {
                    if lumo_core::search::set_pinned(&mut st.store.search_pins,entry,true){
                        st.save();view.dirty=true;view.picking=false;view.dock_row_offset=0;
                    }else{st.search.notice="Up to 32 apps can be pinned.".into();}
                }else if resp.clicked && !input.changed && !dragging {
                    execute = Some(entry.target.clone());
                }
            }

            if ui.input.down {
                if let Some(entry) = view.pin_drag.as_ref().and_then(|id| view.entries.iter().find(|e| e.id == *id)) {
                    if let Some(point) = pointer {
                        let r = Rect::from_center(point, 44.0, 44.0);
                        ui.c.fill_rrect(r, 12.0, Color::hex(0x202026));
                        ui.c.stroke_rrect(r, 12.0, st.accent, 1.2);
                        draw_entry_icon(ui, st, entry, r.inset(8.0, 8.0), &mut missing);
                    }
                }
            }
            if ui.input.released.is_some() {
                if let Some(source) = view.pin_drag.take() {
                    if let Some(target) = drop_target {
                        st.cmd(Command::ReorderSearchPin { source, target });
                    }
                    execute = None;
                }
            } else if !ui.input.down {
                view.pin_drag = None;
            }
        }

        if let Some(text)=caption {
            let rows=view.results.len().div_ceil(TILE_COLS).clamp(1,MAX_DOCK_ROWS);
            ui.c.text(&text,Rect::new(body.x+10.,header_y+(TILE_H+TILE_GAP_Y)*rows as f32-3.,body.w-20.,18.),&TextStyle::caption().center().color(palette::TEXT));
        }else{view.hover=None;}
        if input.submitted {
            execute = view.selected().map(|e| e.target);
        }
        if input.cancelled {
            st.cmd(Command::Collapse);
        } else if let Some(target) = execute {
            st.cmd(Command::ExecuteSearch(target));
        }
        if !missing.is_empty() {
            st.cmd(Command::SearchIcons(missing));
        }
        if !st.search.notice.is_empty() {
            ui.c.text(&st.search.notice, rect(PAD_X, body.h - 26.0, body.w - PAD_X * 2.0, 20.0), &TextStyle::footnote().color(palette::TEXT_DIM));
        }
        st.search.view = Some(view);
        return;
    }

    // Typed query results
    view.rank(st);
    let notice_h = if st.search.notice.is_empty() { 0.0 } else { 28.0 };
    let viewport = rect(
        PAD_X,
        LIST_TOP,
        body.w - PAD_X * 2.0,
        (body.h - LIST_TOP - 14.0 - notice_h).max(0.0),
    );
    let visible = (viewport.h / ROW).floor().max(1.0) as usize;
    if view.list_scroll.update(ui.input.wheel, viewport.h, view.results.len(), view.selected, ui.now, !st.power.saver) {
        ui.request_anim();
    }

    if view.results.is_empty() {
        let c = viewport.center();
        ui.c.icon(Icon::Search, Rect::from_center(lumo_core::geom::Point::new(c.x, c.y - 16.0), 22.0, 22.0), Color::white(0.28));
        ui.c.text(
            "No matching apps or settings",
            Rect::new(viewport.x, c.y + 4.0, viewport.w, 22.0),
            &TextStyle::body().center().color(palette::TEXT_DIM),
        );
    } else {
        ui.c.clip(viewport);
        for (pos, &entry_idx) in view.results.iter().enumerate() {
            let y = viewport.y + pos as f32 * ROW - view.list_scroll.position;
            if y + ROW < viewport.y || y > viewport.bottom() {
                continue;
            }
            let entry = &view.entries[entry_idx];
            let r = Rect::new(viewport.x, y, viewport.w - if view.results.len() > visible { 8.0 } else { 0.0 }, ROW - 2.0);
            let resp = ui.button(result_id(entry, pos), r);
            let is_sel = pos == view.selected;
            if is_sel || resp.hovered {
                ui.c.fill_rrect(r, 10.0, Color::white(if is_sel { 0.095 } else { 0.055 }));
            }
            if is_sel {
                ui.c.fill_rrect(Rect::new(r.x + 2.0, r.y + 10.0, 3.0, r.h - 20.0), 1.5, st.accent);
            }
            let badge = Rect::new(r.x + 12.0, r.center().y - 16.0, 32.0, 32.0);
            ui.c.fill_rrect(badge, 8.0, Color::white(0.055));
            draw_entry_icon(ui, st, entry, badge.inset(5.0, 5.0), &mut missing);

            let is_service = matches!(entry.target, Target::Service(_));
            let pinned = st.store.search_pins.contains(&entry.id);
            let category = match entry.group {
                Group::WebApp => "Web App",
                Group::App if entry.is_browser() => "Browser",
                Group::App => "App",
                Group::Settings => "Settings",
                Group::Service => "Service",
                Group::PowerToys => "PowerToys",
                Group::VSCode => "VS Code",
            };
            let right_reserve = if is_service { 142.0 } else { 96.0 };
            let title_w = (r.w - 54.0 - right_reserve).max(40.0);
            let has_sub = !entry.subtitle.is_empty() && entry.group != Group::Settings;
            ui.c.text(
                &entry.title,
                Rect::new(r.x + 54.0, if has_sub { r.y + 4.0 } else { r.y }, title_w, if has_sub { 20.0 } else { r.h }),
                &TextStyle::body().weight(Weight::Medium),
            );
            if has_sub {
                ui.c.text(
                    &entry.subtitle,
                    Rect::new(r.x + 54.0, r.y + 23.0, title_w, 16.0),
                    &TextStyle::caption().color(palette::TEXT_FAINT),
                );
            }
            if pinned {
                ui.c.icon(Icon::PinFill, Rect::new(r.right() - right_reserve + 8.0, r.center().y - 6.0, 12.0, 12.0), st.accent);
            }
            ui.c.text(
                category,
                Rect::new(r.right() - 80.0, r.y, 70.0, r.h),
                &TextStyle::caption().right().color(palette::TEXT_FAINT),
            );

            let mut service_clicked = false;
            if let Target::Service(service) = &entry.target {
                let action = if service.can_start() {
                    Some((true, "Start"))
                } else if service.can_stop() {
                    Some((false, "Stop"))
                } else {
                    None
                };
                if let Some((start, label)) = action.filter(|_| r.y >= viewport.y && r.bottom() <= viewport.bottom()) {
                    let at = Rect::new(r.right() - 140.0, r.center().y - 13.0, 62.0, 26.0);
                    if !st.search.action_pending
                        && ui.pill(service_action_id(&service.name, start), at, label, None, crate::ui::PillStyle::Utility).clicked
                    {
                        st.cmd(Command::SearchService {
                            name: service.name.clone(),
                            start,
                        });
                        service_clicked = true;
                    }
                }
            }
            if resp.clicked && !input.changed && !service_clicked {
                execute = Some(entry.target.clone());
            }
        }
        if view.results.len() > visible {
            let total = view.results.len() as f32 * ROW;
            let h = (viewport.h * viewport.h / total).max(18.0).min(viewport.h);
            let y = viewport.y + (viewport.h - h) * view.list_scroll.position / (total - viewport.h).max(1.0);
            ui.c.fill_rrect(Rect::new(body.right() - 10.0, y, 2.5, h), 1.25, Color::white(0.22));
        }
        ui.c.unclip();
    }

    if input.submitted {
        execute = view.selected().map(|e| e.target);
    }
    if st.search.active {
        ui.input.focused = Some(wid("search.query"));
        if input.cancelled {
            st.cmd(Command::Collapse);
        } else if let Some(target) = execute {
            st.cmd(Command::ExecuteSearch(target));
        }
        if !missing.is_empty() {
            st.cmd(Command::SearchIcons(missing));
        }
    }
    if !st.search.notice.is_empty() {
        ui.c.text(&st.search.notice, rect(PAD_X, body.h - 26.0, body.w - PAD_X * 2.0, 20.0), &TextStyle::footnote().color(palette::TEXT_DIM));
    }
    st.search.view = Some(view);
}

pub(crate) fn browser_target(query: &str, engine: lumo_core::search::Engine) -> Target {
    let url = address_target(query, engine).unwrap_or_else(|| crate::browser_home::URL.into());
    Target::Web {
        query: query.trim().into(),
        url,
    }
}

fn power_toy_glyph(id: &str) -> crate::icons::Icon {
    use crate::icons::Icon;
    if id.contains("ColorPicker") {
        Icon::Eyedropper
    } else if id.contains("FancyZones") || id.contains("Workspaces") {
        Icon::App
    } else if id.contains("Awake") {
        Icon::Coffee
    } else if id.contains("PowerOcr") {
        Icon::Script
    } else if id.contains("Image") || id.contains("Peek") {
        Icon::Image
    } else if id.contains("Paste") {
        Icon::Clipboard
    } else if id.contains("AlwaysOnTop") {
        Icon::Pin
    } else {
        Icon::Bolt
    }
}

pub fn web_radius(_st: &AppState) -> f32 {
    10.0
}

pub fn web_rect(body: lumo_core::geom::Rect) -> lumo_core::geom::Rect {
    let top = 78.0;
    lumo_core::geom::Rect::new(body.x + 6.0, body.y + top, (body.w - 12.0).max(1.0), (body.h - top - 6.0).max(1.0))
}

pub fn snapped_web_rect(body: lumo_core::geom::Rect, scale: f32) -> lumo_core::geom::Rect {
    let r = web_rect(body);
    let x = (r.x * scale).round() / scale;
    let y = (r.y * scale).round() / scale;
    lumo_core::geom::Rect::new(x, y, (r.right() * scale).round() / scale - x, (r.bottom() * scale).round() / scale - y)
}

pub fn address_cover(_st: &AppState, _body: lumo_core::geom::Rect, _scale: f32) -> i32 {
    0
}

pub fn direct_address(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let explicit = value.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        || value.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("http://"));
    let rest = if explicit { value.split_once("://")?.1 } else { value };
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('\\') {
        return None;
    }
    if explicit {
        let (scheme, _) = value.split_once("://")?;
        return Some(format!("{}://{rest}", scheme.to_ascii_lowercase()));
    }
    if authority.contains('@') {
        return None;
    }
    let host = if let Some((host, port)) = authority.rsplit_once(':') {
        port.parse::<u16>().ok()?;
        host
    } else {
        authority
    };
    let valid_label = |label: &str| {
        !label.is_empty() && !label.starts_with('-') && !label.ends_with('-') && label.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    let valid_host = host.split('.').all(valid_label);
    let is_domain = host.split_once('.').is_some_and(|(_, tail)| !tail.is_empty());
    if !valid_host || (!is_domain && !host.eq_ignore_ascii_case("localhost")) {
        return None;
    }
    Some(format!("https://{value}"))
}

pub fn address_target(value: &str, engine: lumo_core::search::Engine) -> Option<String> {
    if let Some(url) = direct_address(value) {
        return Some(url);
    }
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if value.is_empty()
        || value.chars().any(char::is_control)
        || value.contains("://")
        || lower.starts_with("javascript:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
    {
        return None;
    }
    engine.url(value)
}

pub(crate) fn cancel_address_edit(st: &mut AppState, input: &mut crate::ui::Input) {
    input.focused = None;
    input.selection_all = false;
    input.selection_anchor = None;
    st.search.address_editing = false;
    st.search.address_dirty = false;
    st.search.address = if crate::browser_home::is_home(st) {
        String::new()
    } else {
        st.search.navigation.url.clone()
    };
    st.search.address_suggestions.clear();
    st.search.address_selected = None;
    st.search.suggestions.cancel();
}

pub(crate) fn draw_browser(_ui: &mut crate::ui::Ui, _st: &mut AppState, _body: lumo_core::geom::Rect) {
    // Embedded island browser is replaced by the standalone redesigned floating
    // BrowserWindow (`crate::web_chrome`).
}


#[cfg(test)]
mod dock_tests {
    use super::*;
    #[test]
    fn compact_two_app_launcher(){
        let mut st=AppState::new(Default::default(),Default::default());
        st.settings.search.web=true;
        let app=lumo_core::web_apps::WebApp{id:"fixture".into(),name:"Calendar".into(),url:"https://example.com/".into(),..Default::default()};
        st.store.search_pins=vec![lumo_core::search::browser_entry().id,app.entry_id()];
        st.store.web_apps.push(app);
        let view=View::new(&st);
        assert_eq!(view.width(),158.);
        assert_eq!(view.height(&st),58.);
    }
}
