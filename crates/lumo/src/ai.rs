//! Web AI companion workspace state (ChatGPT, Gemini, Claude, Muse).
//! All API-based AI provider state, local chat history and model catalogs
//! have been removed.
use crate::pages::PageKind;

pub struct State {
    pub sites: crate::ai_sites::State,
    pub return_page: PageKind,
    pub island_height: f32,
    pub max_island_height: f32,
    pub canvas_height: f32,
    pub full_open: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            sites: crate::ai_sites::State::default(),
            return_page: PageKind::Media,
            island_height: 640.0,
            max_island_height: 760.0,
            canvas_height: 640.0,
            full_open: false,
        }
    }
}

impl State {
    pub fn close_popovers(&mut self) {
        self.sites.menu = false;
    }
}
