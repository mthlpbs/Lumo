//! Built-in core Brave ad-blocking engine, shared weakly across all open web
//! views (Browser, Web Apps, AI websites). Zero memory or threads at rest:
//! the compressed rules embedded in `lumo-core` are inflated lazily when the
//! first web view opens and freed once the last web view closes.
use lumo_core::adblocking::Engine;
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

thread_local! {
    static ENGINE: RefCell<Weak<Engine>> = const { RefCell::new(Weak::new()) };
}

pub fn invalidate() {
    ENGINE.with(|e| *e.borrow_mut() = Weak::new());
}

pub fn load(enabled: bool) -> Result<Option<Rc<Engine>>, String> {
    if !enabled {
        return Ok(None);
    }
    ENGINE.with(|shared| {
        if let Some(engine) = shared.borrow().upgrade() {
            return Ok(Some(engine));
        }
        let engine = Rc::new(Engine::core_default()?);
        *shared.borrow_mut() = Rc::downgrade(&engine);
        Ok(Some(engine))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn engine_is_shared_only_while_views_hold_it() {
        invalidate();
        assert!(load(false).unwrap().is_none());
        let first = Rc::new(Engine::from_lists(["||ads.test^".into()], "[]").unwrap());
        ENGINE.with(|shared| *shared.borrow_mut() = Rc::downgrade(&first));
        assert!(load(false).unwrap().is_none());
        let second = load(true).unwrap().unwrap();
        assert!(Rc::ptr_eq(&first, &second));
        let weak = Rc::downgrade(&first);
        drop(first);
        drop(second);
        assert!(weak.upgrade().is_none());
    }
}
