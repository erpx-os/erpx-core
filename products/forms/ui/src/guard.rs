#[cfg(target_arch = "wasm32")]
use dioxus::prelude::*;

use erpx_client::wire::valid_command_key;

use crate::attempt::View;

pub fn mint_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("pubform-{nonce}");
    valid_command_key(&key).then_some(key)
}

pub fn leave_guard(edits: u64, view: &View) -> bool {
    match view {
        View::Recorded(_, true) => false,
        View::Uncertain(_) | View::Sending => true,
        _ => edits > 0,
    }
}

pub fn guard_install_script() -> &'static str {
    "if(!window.__erpxFormsLeaveGuard){window.__erpxFormsDirty=false;window.__erpxFormsSource=location.href;window.__erpxFormsLeaveGuard=function(e){if(window.__erpxFormsDirty){e.preventDefault();e.returnValue='';}};window.addEventListener('beforeunload',window.__erpxFormsLeaveGuard);window.__erpxFormsPopGuard=function(e){if(window.__erpxFormsDirty&&location.href!==window.__erpxFormsSource){e.stopImmediatePropagation();window.__erpxFormsLeaveDestination=location.href;history.pushState(history.state,'',window.__erpxFormsSource);}};window.addEventListener('popstate',window.__erpxFormsPopGuard,true);window.__erpxFormsClickGuard=function(e){if(!window.__erpxFormsDirty||e.defaultPrevented||e.button!==0||e.metaKey||e.ctrlKey||e.shiftKey||e.altKey||!(e.target instanceof Element))return;const a=e.target.closest('a');if(!a||a.target==='_blank'||a.hasAttribute('download')||(a.getAttribute('href')||'').startsWith('#')||a.href===location.href)return;e.preventDefault();e.stopPropagation();window.__erpxFormsLeaveDestination=a.href;};document.addEventListener('click',window.__erpxFormsClickGuard,true);window.__erpxFormsNavGuard=function(e){if(window.__erpxFormsDirty&&e.cancelable&&e.navigationType==='traverse'&&e.destination&&e.destination.url!==window.__erpxFormsSource){e.preventDefault();window.__erpxFormsLeaveDestination=e.destination.url;}};window.navigation?.addEventListener('navigate',window.__erpxFormsNavGuard);}"
}

pub fn guard_script(active: bool) -> &'static str {
    if active {
        "window.__erpxFormsDirty=true;window.__erpxFormsSource=location.href;"
    } else {
        "window.__erpxFormsDirty=false;"
    }
}

pub fn guard_remove_script() -> &'static str {
    "if(window.__erpxFormsLeaveGuard){window.removeEventListener('beforeunload',window.__erpxFormsLeaveGuard);window.removeEventListener('popstate',window.__erpxFormsPopGuard,true);document.removeEventListener('click',window.__erpxFormsClickGuard,true);window.navigation?.removeEventListener('navigate',window.__erpxFormsNavGuard);delete window.__erpxFormsLeaveGuard;delete window.__erpxFormsPopGuard;delete window.__erpxFormsClickGuard;delete window.__erpxFormsNavGuard;delete window.__erpxFormsDirty;delete window.__erpxFormsSource;delete window.__erpxFormsLeaveDestination;}"
}

pub fn guard_keep_script() -> &'static str {
    "delete window.__erpxFormsLeaveDestination;"
}

pub fn guard_go_script(destination: &str) -> String {
    format!(
        "window.__erpxFormsDirty=false;delete window.__erpxFormsLeaveDestination;location.assign({destination:?});"
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Click {
    pub prevented: bool,
    pub button: i32,
    pub modified: bool,
    pub anchor: bool,
    pub blank: bool,
    pub download: bool,
    pub hash: bool,
    pub same: bool,
}

pub fn leave_click(dirty: bool, click: &Click) -> bool {
    dirty
        && !click.prevented
        && click.button == 0
        && !click.modified
        && click.anchor
        && !click.blank
        && !click.download
        && !click.hash
        && !click.same
}

pub fn leave_pop(source: &str, now: &str) -> bool {
    !source.is_empty() && now != source
}

pub fn leave_trav(cancelable: bool, traverse: bool, destination: &str, source: &str) -> bool {
    cancelable && traverse && destination != source
}

pub fn leave_trap(current: usize, count: usize, reverse: bool) -> usize {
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

pub fn guard_focus_script(id: &str) -> String {
    format!("document.getElementById({id:?})?.focus();")
}

pub fn guard_keep_focus_script(id: &str) -> String {
    format!(
        "(document.getElementById({id:?})||document.getElementById(\"frm-load-error\")||document.getElementById(\"frm-loading\"))?.focus();"
    )
}

pub fn leave_text() -> &'static str {
    "Your newer details have not been submitted. A request with an uncertain result keeps its original body and key while this form stays open."
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn poll_leave(mut destination: Signal<Option<String>>) {
    let mut seen: Option<String> = None;
    loop {
        if let Ok(next) = document::eval("window.__erpxFormsLeaveDestination ?? null")
            .join::<Option<String>>()
            .await
            && next != seen
        {
            seen = next.clone();
            destination.set(next);
        }
        let _ = document::eval("await new Promise(r => setTimeout(r, 200))")
            .join::<serde_json::Value>()
            .await;
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn guard_js(script: &str) {
    document::eval(script);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn guard_js(_script: &str) {}
