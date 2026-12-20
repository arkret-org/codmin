//! Keep the authenticated application mounted when changing admin pages.
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};

use super::*;
use crate::utils::drafts::{self, State};

thread_local! {
    static ACTIVE: std::cell::RefCell<Option<(Cage<Route>,String)>>=const { std::cell::RefCell::new(None) };
}

fn internal(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains(['?', '#', '\\'])
        && !matches!(
            resolve(path).page,
            Page::Login | Page::Callback | Page::NotFound
        )
}

pub(super) fn refresh() {
    let path = current_path();
    let active = ACTIVE.with_borrow_mut(|slot| {
        slot.as_mut().map(|(active, previous)| {
            *previous = path.clone();
            *active
        })
    });
    if let Some(active) = active {
        active.revise(|route| *route = resolve(&path));
    }
}

pub(super) fn visit(path: &str) -> bool {
    if !internal(path)
        || drafts::state() != State::Clean
        || !auth::is_authenticated()
        || ACTIVE.with_borrow(Option::is_none)
    {
        return false;
    }
    if path != current_path()
        && web_sys::window()
            .and_then(|w| w.history().ok())
            .and_then(|history| {
                history
                    .push_state_with_url(&JsValue::NULL, "", Some(path))
                    .ok()
            })
            .is_none()
    {
        return false;
    }
    refresh();
    true
}

pub(super) fn listen(scope: &Scope, active: Cage<Route>) -> glory::ui::Result {
    let fail = || glory::render::Error::Unsupported("admin history unavailable");
    let window = web_sys::window().ok_or_else(fail)?;
    let pop = Closure::<dyn FnMut(web_sys::PopStateEvent)>::new(move |_| {
        let Some(window) = web_sys::window() else {
            return;
        };
        let previous = ACTIVE.with_borrow(|slot| slot.as_ref().map(|(_, path)| path.clone()));
        let Some(previous) = previous else {
            return;
        };
        match drafts::state() {
            State::Clean => refresh(),
            State::Unsaved
                if window
                    .confirm_with_message(&t("preferences.reload_warning"))
                    .unwrap_or(false) =>
            {
                refresh()
            }
            _ => {
                let _ = window.history().and_then(|history| {
                    history.push_state_with_url(&JsValue::NULL, "", Some(&previous))
                });
            }
        }
    });
    let click =
        Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |event: web_sys::MouseEvent| {
            if event.default_prevented()
                || event.button() != 0
                || event.ctrl_key()
                || event.meta_key()
                || event.alt_key()
                || event.shift_key()
            {
                return;
            }
            let Some(anchor) = event
                .target()
                .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
                .and_then(|element| {
                    element
                        .closest("a[href]:not([download]):not([target])")
                        .ok()
                        .flatten()
                })
            else {
                return;
            };
            if let Some(path) = anchor.get_attribute("href")
                && visit(&path)
            {
                event.prevent_default();
            }
        });
    let listeners = HistoryListeners { window, pop, click };
    listeners
        .window
        .add_event_listener_with_callback("popstate", listeners.pop.as_ref().unchecked_ref())
        .map_err(|_| fail())?;
    listeners
        .window
        .add_event_listener_with_callback("click", listeners.click.as_ref().unchecked_ref())
        .map_err(|_| fail())?;
    scope.on_cleanup(move || {
        ACTIVE.with_borrow_mut(|slot| *slot = None);
        drop(listeners);
    })?;
    ACTIVE.with_borrow_mut(|slot| *slot = Some((active, current_path())));
    Ok(())
}

// Remove partially installed listeners if either registration or scope setup fails.
struct HistoryListeners {
    window: web_sys::Window,
    pop: Closure<dyn FnMut(web_sys::PopStateEvent)>,
    click: Closure<dyn FnMut(web_sys::MouseEvent)>,
}

impl Drop for HistoryListeners {
    fn drop(&mut self) {
        let _ = self
            .window
            .remove_event_listener_with_callback("popstate", self.pop.as_ref().unchecked_ref());
        let _ = self
            .window
            .remove_event_listener_with_callback("click", self.click.as_ref().unchecked_ref());
    }
}
