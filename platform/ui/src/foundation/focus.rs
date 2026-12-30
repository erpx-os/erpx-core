use dioxus::prelude::*;

use super::{
    DRAWER_CANCEL_ID, DRAWER_CLOSE_ID, DRAWER_DONE_ID, DRAWER_RETRY_ID, LinkStamp, REVIEW_ID, Row,
    TASKS_ID,
};

pub(super) fn step(rows: &[Row], selected: Option<u64>, forward: bool) -> Option<u64> {
    if rows.is_empty() {
        return None;
    }
    let current = selected.and_then(|id| rows.iter().position(|row| row.id == id));
    let index = match current {
        Some(index) => {
            if forward {
                (index + 1) % rows.len()
            } else if index == 0 {
                rows.len() - 1
            } else {
                index - 1
            }
        }
        None => 0,
    };
    Some(rows[index].id)
}

pub(super) fn row_id(id: u64) -> String {
    format!("fx-row-{id}")
}

pub(super) fn drawer_targets(done: bool) -> Vec<&'static str> {
    drawer_targets_for(done, false)
}

pub(super) fn drawer_targets_for(done: bool, pending: bool) -> Vec<&'static str> {
    let mut targets = vec![DRAWER_CLOSE_ID, DRAWER_CANCEL_ID];
    if pending && !done {
        targets.push(DRAWER_RETRY_ID);
    } else if !done {
        targets.push(DRAWER_DONE_ID);
    }
    targets
}

pub(super) fn retry_id(id: u64) -> String {
    format!("fx-retry-{id}")
}

pub(super) fn trap_next(current: usize, count: usize, reverse: bool) -> usize {
    if count == 0 {
        return 0;
    }
    if reverse {
        if current == 0 || current >= count {
            count - 1
        } else {
            current - 1
        }
    } else if current + 1 >= count {
        0
    } else {
        current + 1
    }
}

pub(super) fn rove(current: usize, count: usize, key: &Key) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match key {
        Key::Named(NamedKey::ArrowDown | NamedKey::ArrowRight) => {
            Some(trap_next(current, count, false))
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowLeft) => {
            Some(trap_next(current, count, true))
        }
        Key::Named(NamedKey::Home) => Some(0),
        Key::Named(NamedKey::End) => Some(count - 1),
        _ => None,
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DomFocus {
    Focused,
    Disabled,
    Missing,
    Unknown,
}

#[cfg(target_arch = "wasm32")]
pub(super) fn dom_el(id: &str) -> Option<web_sys::Element> {
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(id))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn focus_dom(id: &str) -> DomFocus {
    use web_sys::wasm_bindgen::JsCast;
    let Some(el) = dom_el(id) else {
        return DomFocus::Missing;
    };
    if el.has_attribute("disabled") {
        return DomFocus::Disabled;
    }
    let Ok(el) = el.dyn_into::<web_sys::HtmlElement>() else {
        return DomFocus::Missing;
    };
    if el.focus().is_ok() {
        DomFocus::Focused
    } else {
        DomFocus::Missing
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn focus_dom(_id: &str) -> DomFocus {
    DomFocus::Unknown
}

#[cfg(target_arch = "wasm32")]
pub(super) fn dom_probe(id: &str) -> DomFocus {
    match dom_el(id) {
        None => DomFocus::Missing,
        Some(el) if el.has_attribute("disabled") => DomFocus::Disabled,
        Some(_) => DomFocus::Focused,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn dom_probe(_id: &str) -> DomFocus {
    DomFocus::Unknown
}

#[cfg(target_arch = "wasm32")]
pub(super) fn focus_id(id: &str) {
    let _ = focus_dom(id);
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn focus_id(_id: &str) {}

#[derive(Default)]
pub(super) struct FocusMounts {
    pub(super) mounted: std::collections::HashMap<String, std::rc::Rc<dioxus::html::MountedData>>,
    pub(super) pending: Option<String>,
    pub(super) stamp: u64,
    pub(super) closed: bool,
}

pub(super) fn mount_take_pending(
    mounts: &mut FocusMounts,
    id: &str,
    data: std::rc::Rc<dioxus::html::MountedData>,
) -> bool {
    mounts.mounted.insert(id.to_owned(), data);
    if mounts.pending.as_deref() == Some(id) {
        mounts.pending = None;
        true
    } else {
        false
    }
}

pub(super) fn focus_take_mount(
    mounts: &mut FocusMounts,
    id: &str,
) -> Option<std::rc::Rc<dioxus::html::MountedData>> {
    match mounts.mounted.get(id) {
        Some(data) => {
            if mounts.pending.as_deref() == Some(id) {
                mounts.pending = None;
            }
            Some(data.clone())
        }
        None => {
            mounts.pending = Some(id.to_owned());
            None
        }
    }
}

pub(super) fn evict_stale_mount(
    mounts: &mut FocusMounts,
    id: &str,
    data: &std::rc::Rc<dioxus::html::MountedData>,
) -> bool {
    match mounts.mounted.get(id) {
        Some(current) if std::rc::Rc::ptr_eq(current, data) => {
            mounts.mounted.remove(id);
            true
        }
        _ => false,
    }
}

pub(super) fn forget_focus_mounts(mounts: &mut FocusMounts, ids: &[&str]) {
    for id in ids {
        mounts.mounted.remove(*id);
    }
    if mounts
        .pending
        .as_deref()
        .is_some_and(|pending| ids.contains(&pending))
    {
        mounts.pending = None;
    }
}

pub(super) fn register_focus_mount(
    mut mounts: Signal<FocusMounts>,
    id: &str,
    evt: dioxus::html::MountedEvent,
) {
    let data = evt.data();
    let take = {
        let mut guard = mounts.write();
        mount_take_pending(&mut guard, id, data.clone())
    };
    if take && dom_probe(id) != DomFocus::Disabled {
        let owned = id.to_owned();
        spawn(async move {
            if data.set_focus(true).await.is_err() {
                let mut guard = mounts.write();
                evict_stale_mount(&mut guard, &owned, &data);
            }
        });
    }
}

pub(super) fn focus_target(mut mounts: Signal<FocusMounts>, id: &str) {
    if DRAWER_IDS.contains(&id) && mounts.read().closed {
        return;
    }
    match focus_dom(id) {
        DomFocus::Focused => {
            let mut guard = mounts.write();
            if guard.pending.as_deref() == Some(id) {
                guard.pending = None;
            }
            return;
        }
        DomFocus::Disabled => return,
        DomFocus::Missing | DomFocus::Unknown => {}
    }
    let hit = {
        let mut guard = mounts.write();
        focus_take_mount(&mut guard, id)
    };
    if let Some(data) = hit {
        let owned = id.to_owned();
        spawn(async move {
            if data.set_focus(true).await.is_err() {
                let mut guard = mounts.write();
                evict_stale_mount(&mut guard, &owned, &data);
            }
        });
    }
}

pub(super) const DRAWER_IDS: [&str; 4] = [
    DRAWER_CLOSE_ID,
    DRAWER_CANCEL_ID,
    DRAWER_RETRY_ID,
    DRAWER_DONE_ID,
];

pub(super) fn open_mounts(mounts: &mut FocusMounts) -> u64 {
    mounts.stamp += 1;
    mounts.closed = false;
    mounts.stamp
}

pub(super) fn open_drawer(mut mounts: Signal<FocusMounts>) -> u64 {
    let mut guard = mounts.write();
    open_mounts(&mut guard)
}

pub(super) fn focus_deferred(mounts: Signal<FocusMounts>, stamp: u64, id: &str) {
    if mounts.read().stamp == stamp {
        focus_target(mounts, id);
    }
}

pub(super) fn pick_return(probe: DomFocus, has_review: bool, preferred: &str) -> &'static str {
    if preferred != REVIEW_ID {
        return TASKS_ID;
    }
    match probe {
        DomFocus::Focused => REVIEW_ID,
        DomFocus::Disabled | DomFocus::Missing => TASKS_ID,
        DomFocus::Unknown => {
            if has_review {
                REVIEW_ID
            } else {
                TASKS_ID
            }
        }
    }
}

pub(super) fn shut_mounts(mounts: &mut FocusMounts) {
    mounts.stamp += 1;
    mounts.closed = true;
    forget_focus_mounts(mounts, &DRAWER_IDS);
    if mounts.pending.as_deref() == Some(REVIEW_ID) {
        mounts.pending = None;
    }
}

pub(super) fn close_mounts(mounts: &mut FocusMounts, preferred: &str) -> &'static str {
    shut_mounts(mounts);
    let target = pick_return(
        dom_probe(REVIEW_ID),
        mounts.mounted.contains_key(REVIEW_ID),
        preferred,
    );
    if target == TASKS_ID && preferred == REVIEW_ID {
        mounts.mounted.remove(REVIEW_ID);
    }
    target
}

pub(super) fn close_focus(mut mounts: Signal<FocusMounts>, preferred: &str) {
    let target = {
        let mut guard = mounts.write();
        close_mounts(&mut guard, preferred)
    };
    focus_target(mounts, target);
}

pub(super) fn close_drawer(mut drawer: Signal<bool>, mounts: Signal<FocusMounts>) {
    if *drawer.read() {
        drawer.set(false);
        close_focus(mounts, REVIEW_ID);
    }
}

pub(super) fn cancel_link(
    mut want: Signal<Option<String>>,
    mut pages: Signal<usize>,
    mut stamp: Signal<Option<LinkStamp>>,
) {
    want.set(None);
    pages.set(0);
    stamp.set(None);
}
