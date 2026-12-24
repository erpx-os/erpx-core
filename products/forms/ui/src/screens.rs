use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport;
use erpx_client::wire::{escape, valid_command_key};

use crate::port::{
    Config, Field, FormError, FormPort, HttpFormPort, Presentation, Receipt, Submission,
    tracking_from_query, usable_campaign, usable_source, valid_id, valid_slug,
};

const CSS: &str = ".frm-root{font-family:var(--ui-font-sans,system-ui,sans-serif);color:var(--ui-ink-strong,#17202b);background:var(--ui-card,#fff)}\
.frm-card{max-width:680px;margin:3rem auto;padding:var(--ui-space-4,1rem)}\
.frm-title{font-size:var(--ui-type-page,1.75rem);margin:0 0 .5rem}\
.frm-muted{color:var(--ui-muted,#4b5b6b)}\
.frm-input{width:100%;box-sizing:border-box;padding:.5rem;margin:.25rem 0 .75rem;border:1px solid var(--ui-line-strong,#9db0c3);border-radius:var(--ui-radius-md,.375rem);background:var(--ui-card,#fff);color:var(--ui-ink-strong,#17202b);font:inherit}\
.frm-label{display:block;font-weight:600;margin-top:.5rem}\
.frm-btn{background:var(--ui-brand,#1450a0);color:var(--ui-on-brand,#fff);border:0;border-radius:var(--ui-radius-md,.375rem);padding:.5rem 1rem;cursor:pointer;font:inherit}\
.frm-btn-ghost{background:var(--ui-card,#fff);color:var(--ui-brand,#1450a0);border:1px solid var(--ui-brand,#1450a0);margin-left:.5rem}\
.frm-btn:disabled{opacity:.55;cursor:not-allowed}\
.frm-btn[aria-disabled=\"true\"]{opacity:.55;cursor:not-allowed}\
.frm-root :focus-visible{outline:3px solid var(--ui-brand,#1450a0);outline-offset:2px}\
.frm-error{color:var(--ui-red,#a11d21)}\
.frm-load-error{border:1px solid var(--ui-line-strong,#e5b4b6);background:var(--ui-red-soft,#fdf1f1);border-radius:var(--ui-radius-md,.375rem);padding:.75rem;margin:1rem 0}\
.frm-media{width:100%;height:auto;object-fit:contain}\
.frm-note{color:var(--ui-muted,#4b5b6b);font-size:.875rem}\
.frm-leave{border:1px solid var(--ui-line-strong,#9db0c3);border-radius:var(--ui-radius-md,.375rem);padding:.75rem;margin:1rem 0}\
.frm-btn-danger{background:var(--ui-red,#a11d21);color:var(--ui-on-brand,#fff);margin-left:.5rem}\
@media (prefers-reduced-motion:reduce){.frm-root,.frm-root *{transition:none!important;animation:none!important;scroll-behavior:auto!important}}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub config: Config,
    pub form_version: i64,
    pub submission: Submission,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Ready,
    Sending,
    Uncertain(FormError),
    Failed(FormError),
    Recorded(Receipt, bool),
}

pub fn view_for(
    attempt: Option<&Attempt>,
    result: Option<&Result<Option<Receipt>, FormError>>,
    edits: u64,
) -> View {
    let Some(attempt) = attempt else {
        return View::Ready;
    };
    match result {
        None | Some(Ok(None)) => View::Sending,
        Some(Ok(Some(receipt))) => View::Recorded(receipt.clone(), edits == attempt.edits),
        Some(Err(error)) if error.retryable() => View::Uncertain(error.clone()),
        Some(Err(error)) => View::Failed(error.clone()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptPlan {
    Replay,
    Mint,
    Blocked,
}

pub fn attempt_plan(view: &View, same: bool) -> AttemptPlan {
    match view {
        View::Uncertain(_) if same => AttemptPlan::Replay,
        View::Uncertain(_) => AttemptPlan::Blocked,
        View::Recorded(_, _) if same => AttemptPlan::Replay,
        View::Sending => AttemptPlan::Blocked,
        _ => AttemptPlan::Mint,
    }
}

pub fn version_altered(attempt: Option<&Attempt>, version_now: i64) -> bool {
    attempt.is_some_and(|current| current.form_version != version_now)
}

pub fn uncertain_text(view: &View, altered: bool) -> Option<&'static str> {
    match view {
        View::Uncertain(_) if altered => Some(
            "The result is uncertain. Retry sends the exact submitted request. This form has changed since that request was sent, so a new request cannot be sent yet. Retry the submitted request to get a definite result first; your newer details are still here.",
        ),
        View::Uncertain(_) => {
            Some("The result is uncertain. Retry sends the exact submitted request.")
        }
        _ => None,
    }
}

pub fn blocked_text(view: &View, altered: bool) -> &'static str {
    match view {
        View::Uncertain(_) if altered => {
            "Retry the submitted request first. This form has changed since it was sent, and its result is still unconfirmed. Your newer details are still here."
        }
        _ => "Retry the submitted request first. Your newer details are still here.",
    }
}

pub fn same_form(left: &Config, right: &Config) -> bool {
    left.base_url == right.base_url
        && left.holding_slug == right.holding_slug
        && left.form_id == right.form_id
}

pub fn held_attempt(view: &View, attempt: Option<&Attempt>) -> Option<Attempt> {
    match view {
        View::Sending | View::Uncertain(_) => attempt.cloned(),
        _ => None,
    }
}

pub fn stash_held(list: &mut Vec<Attempt>, attempt: Attempt) {
    list.retain(|other| !same_form(&other.config, &attempt.config));
    list.push(attempt);
}

pub fn unstash_held(list: &mut Vec<Attempt>, config: &Config) -> Option<Attempt> {
    let found = list.iter().position(|other| same_form(&other.config, config))?;
    Some(list.remove(found))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub config: Config,
    pub contact_name: String,
    pub contact_detail: String,
    pub brief: String,
    pub consent: bool,
    pub edits: u64,
}

pub fn held_draft(view: &View, draft: &Draft) -> Option<Draft> {
    match view {
        View::Sending | View::Uncertain(_) => None,
        View::Recorded(_, true) => None,
        _ if draft.edits > 0 => Some(draft.clone()),
        _ => None,
    }
}

pub fn held_draft_for(view: &View, draft: &Draft, held: Option<&Attempt>) -> Option<Draft> {
    match held {
        Some(attempt) if draft.edits > attempt.edits => Some(draft.clone()),
        Some(_) => None,
        None => held_draft(view, draft),
    }
}

pub fn stash_draft(list: &mut Vec<Draft>, draft: Draft) {
    list.retain(|other| !same_form(&other.config, &draft.config));
    list.push(draft);
}

pub fn unstash_draft(list: &mut Vec<Draft>, config: &Config) -> Option<Draft> {
    let found = list.iter().position(|other| same_form(&other.config, config))?;
    Some(list.remove(found))
}

pub fn effective_view(
    attempt: Option<&Attempt>,
    result: Option<&Result<Option<Receipt>, FormError>>,
    edits: u64,
    held: Option<&FormError>,
) -> View {
    let view = view_for(attempt, result, edits);
    let Some(error) = held else {
        return view;
    };
    if attempt.is_none() {
        return view;
    }
    match view {
        View::Sending => View::Uncertain(error.clone()),
        View::Failed(latest)
            if matches!(
                latest,
                FormError::Gone(_) | FormError::NotReady(_) | FormError::PresentationInvalid(_)
            ) =>
        {
            View::Uncertain(latest)
        }
        other => other,
    }
}

pub fn fail_reload(error: &FormError) -> bool {
    matches!(
        error,
        FormError::Conflict(_)
            | FormError::Gone(_)
            | FormError::NotReady(_)
            | FormError::PresentationInvalid(_)
    )
}

pub fn fail_hint(error: &FormError) -> Option<&'static str> {
    match error {
        FormError::RateLimited(_) => Some(
            "Too many submissions. Wait a moment, then try again. Your details are still here.",
        ),
        FormError::Campaign(_) => Some(
            "This link's campaign is no longer available. Your details are still here.",
        ),
        FormError::NoBranch(_) => Some(
            "This form is not accepting requests right now. Your details are still here.",
        ),
        FormError::Gone(_) => Some(
            "This form is no longer available. Your details are still here.",
        ),
        FormError::NotReady(_) => Some(
            "This form is not ready to receive requests right now. Your details are still here.",
        ),
        FormError::PresentationInvalid(_) => Some(
            "This form is unavailable right now. Your details are still here.",
        ),
        _ => None,
    }
}

pub fn fail_campaign(error: &FormError) -> bool {
    matches!(error, FormError::Campaign(_))
}

pub fn can_send_another(view: &View) -> bool {
    matches!(view, View::Recorded(_, true))
}

pub fn intro_text(presentation: &Presentation) -> String {
    presentation
        .headline
        .clone()
        .or_else(|| presentation.summary.clone())
        .unwrap_or_else(|| "Contact our team.".to_owned())
}

pub fn show_approved(presentation: &Presentation) -> bool {
    presentation.approved_text || presentation.media.is_some()
}

fn approved_lines(presentation: &Presentation) -> (Option<String>, Option<String>) {
    if presentation.approved_text {
        (presentation.headline.clone(), presentation.summary.clone())
    } else {
        (None, None)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Invalid {
    pub name: bool,
    pub detail: bool,
    pub brief: bool,
    pub consent: bool,
}

pub fn invalid_fields(field: Option<Field>) -> Invalid {
    match field {
        Some(Field::Name) => Invalid {
            name: true,
            ..Default::default()
        },
        Some(Field::Detail) => Invalid {
            detail: true,
            ..Default::default()
        },
        Some(Field::Brief) => Invalid {
            brief: true,
            ..Default::default()
        },
        Some(Field::Consent) => Invalid {
            consent: true,
            ..Default::default()
        },
        _ => Invalid::default(),
    }
}

pub fn error_focus(
    local: Option<&(Option<Field>, FormError)>,
    view: &View,
) -> Option<(&'static str, String)> {
    if let Some((field, error)) = local {
        let target = match field {
            Some(Field::Name) => "frm-name",
            Some(Field::Detail) => "frm-detail",
            Some(Field::Brief) => "frm-brief",
            Some(Field::Consent) => "frm-consent",
            _ => "frm-form-error",
        };
        return Some((target, format!("local:{field:?}:{}", error.message())));
    }
    match view {
        View::Failed(error) => Some((
            "frm-submit-error",
            format!("failed:{}", error.message()),
        )),
        View::Uncertain(error) => Some((
            "frm-submit-error",
            format!("uncertain:{}", error.message()),
        )),
        View::Recorded(receipt, true) => Some((
            "frm-thanks",
            format!("recorded:{}:{}", receipt.id, receipt.status),
        )),
        _ => None,
    }
}

pub fn media_url(base_url: &str, holding_slug: &str, media_id: &str) -> String {
    format!(
        "{}/api/public/holdings/{}/media-publications/{}/content",
        base_url.trim_end_matches('/'),
        escape(holding_slug),
        escape(media_id)
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryView {
    Guidance,
    NotFound,
}

pub fn entry_view(host_key: Option<&str>) -> EntryView {
    match host_key {
        Some("forms") => EntryView::Guidance,
        _ => EntryView::NotFound,
    }
}

pub fn entry_text(view: EntryView) -> Option<(&'static str, &'static str)> {
    match view {
        EntryView::Guidance => Some((
            "Forms",
            "Use the published form link supplied by the company.",
        )),
        EntryView::NotFound => None,
    }
}

fn loopback_http(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some(bracket) = authority.strip_prefix('[') {
        bracket.split(']').next().unwrap_or_default()
    } else {
        authority.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn authority_of(origin: &str) -> Option<&str> {
    let authority = origin.strip_prefix("https://").or_else(|| {
        origin
            .strip_prefix("http://")
            .filter(|_| loopback_http(origin))
    })?;
    let authority = authority.split('/').next()?;
    (!authority.is_empty()).then_some(authority)
}

fn origin_supported(origin: &str) -> bool {
    let Some(authority) = authority_of(origin) else {
        return false;
    };
    if origin.contains(['?', '#', '@'])
        || origin
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        || authority.len() > 253
        || authority.starts_with(['-', '.', ':', ']'])
        || (!authority.starts_with('[') && authority.ends_with(['-', '.', ':', ']']))
        || (authority.starts_with('[') && !authority.ends_with(']') && !authority.contains("]:"))
    {
        return false;
    }
    authority.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b':' | b'[' | b']')
    })
}

pub fn route_config(
    base_url: &str,
    host_key: Option<&str>,
    holding_slug: &str,
    form_id: &str,
    origin: Option<&str>,
    utm_source: Option<&str>,
    campaign_id: Option<&str>,
) -> Option<Config> {
    if entry_view(host_key) != EntryView::Guidance {
        return None;
    }
    if !valid_slug(holding_slug) || !valid_id(form_id) {
        return None;
    }
    if origin.is_some_and(|value| !origin_supported(value)) {
        return None;
    }
    let mut config =
        Config::new(base_url.to_owned(), holding_slug.to_owned(), form_id.to_owned())
            .with_tracking(utm_source, campaign_id);
    if let Some(origin) = origin {
        config = config.with_origin(origin.to_owned());
    }
    Some(config)
}

fn decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push((high << 4) | low);
                        index += 3;
                    }
                    _ => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn tracking_conflict(query: &str) -> bool {
    let query = query
        .trim_start_matches('?')
        .split('#')
        .next()
        .unwrap_or_default();
    for name in ["utm_source", "campaignId", "campaign_id"] {
        let mut seen: Vec<String> = Vec::new();
        for pair in query.split('&') {
            let Some((key, raw)) = pair.split_once('=') else {
                continue;
            };
            if decode(key) != name {
                continue;
            }
            let (source, campaign) = tracking_from_query(&format!("{name}={raw}"));
            let usable = if name == "utm_source" {
                source
            } else {
                campaign
            };
            if let Some(value) = usable
                && !seen.contains(&value)
            {
                seen.push(value);
            }
        }
        if seen.len() > 1 {
            return true;
        }
    }
    false
}

pub fn route_config_from_query(
    base_url: &str,
    host_key: Option<&str>,
    holding_slug: &str,
    form_id: &str,
    origin: Option<&str>,
    query: Option<&str>,
) -> Option<Config> {
    if query.is_some_and(tracking_conflict) {
        return None;
    }
    let (source, campaign) = query.map(tracking_from_query).unwrap_or_default();
    route_config(
        base_url,
        host_key,
        holding_slug,
        form_id,
        origin,
        source.as_deref(),
        campaign.as_deref(),
    )
}

pub fn loaded_for<'a>(
    config: &Config,
    loaded: Option<&'a (Config, Result<Presentation, FormError>)>,
) -> Option<&'a Result<Presentation, FormError>> {
    match loaded {
        Some((loaded_config, result)) if loaded_config == config => Some(result),
        _ => None,
    }
}

pub fn port_changed(current: &Arc<dyn FormPort>, next: &Arc<dyn FormPort>) -> bool {
    !Arc::ptr_eq(current, next)
}

pub type LoadedFlight = (
    u64,
    Arc<dyn FormPort>,
    Config,
    Result<Presentation, FormError>,
);

pub fn loaded_for_port<'a>(
    generation: u64,
    port: &Arc<dyn FormPort>,
    config: &Config,
    loaded: Option<&'a LoadedFlight>,
) -> Option<&'a Result<Presentation, FormError>> {
    match loaded {
        Some((flight_generation, flight_port, flight_config, result))
            if *flight_generation == generation
                && Arc::ptr_eq(flight_port, port)
                && flight_config == config =>
        {
            Some(result)
        }
        _ => None,
    }
}

pub type SubmitFlight = (
    u64,
    Arc<dyn FormPort>,
    Option<Attempt>,
    Result<Option<Receipt>, FormError>,
);

pub fn submit_for<'a>(
    generation: u64,
    port: &Arc<dyn FormPort>,
    attempt: Option<&Attempt>,
    tagged: Option<&'a SubmitFlight>,
) -> Option<&'a Result<Option<Receipt>, FormError>> {
    match tagged {
        Some((flight_generation, flight_port, Some(flight_attempt), result))
            if *flight_generation == generation
                && Arc::ptr_eq(flight_port, port)
                && attempt == Some(flight_attempt) =>
        {
            Some(result)
        }
        _ => None,
    }
}

pub fn route_live(
    live_config: &Config,
    route_config: &Config,
    live_port: &Arc<dyn FormPort>,
    route_port: &Arc<dyn FormPort>,
) -> bool {
    live_config == route_config && Arc::ptr_eq(live_port, route_port)
}

fn not_found_element() -> Element {
    rsx! {
        div { class: "frm-root",
            style { "{CSS}" }
            main { class: "frm-card", aria_label: "Forms", role: "alert",
                h1 { class: "frm-title", "Not found" }
                p { class: "frm-muted", "This page is not available." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FormsEntry(host_key: Option<String>) -> Element {
    match entry_text(entry_view(host_key.as_deref())) {
        Some((title, message)) => rsx! {
            div { class: "frm-root",
                style { "{CSS}" }
                main { class: "frm-card", aria_label: "Forms",
                    h1 { class: "frm-title", "{title}" }
                    p { class: "frm-muted", "{message}" }
                }
            }
        },
        None => not_found_element(),
    }
}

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
async fn poll_leave(mut destination: Signal<Option<String>>) {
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
fn guard_js(script: &str) {
    document::eval(script);
}

#[cfg(not(target_arch = "wasm32"))]
fn guard_js(_script: &str) {}

#[allow(non_snake_case)]
pub fn PublicForm(port: Arc<dyn FormPort>, config: Config) -> Element {
    let mut live_config = use_signal(|| config.clone());
    let mut live_port = use_signal(|| port.clone());
    let mut load_gen = use_signal(|| 0u64);
    let mut submit_gen = use_signal(|| 0u64);
    let loaded = use_resource(move || async move {
        let p = live_port.read().clone();
        let c = live_config.read().clone();
        let generation = *load_gen.read();
        let got = p.load(&c);
        (generation, p, c, got)
    });
    let mut attempt = use_signal(|| None::<Attempt>);
    let mut local_error = use_signal(|| None::<(Option<Field>, FormError)>);
    let mut contact_name = use_signal(String::new);
    let mut contact_detail = use_signal(String::new);
    let mut brief = use_signal(String::new);
    let mut consent = use_signal(|| false);
    let mut edits = use_signal(|| 0u64);
    let mut pending = use_signal(|| false);
    let mut guard_sent = use_signal(|| None::<bool>);
    let mut held = use_signal(Vec::<Attempt>::new);
    let mut drafts = use_signal(Vec::<Draft>::new);
    let mut held_error = use_signal(|| None::<FormError>);
    let mut drop_campaign = use_signal(|| false);
    let mut leave_dest = use_signal(|| None::<String>);
    let leave_focus = use_signal(|| 0usize);
    let last_focus = use_signal(|| "frm-name");
    use_resource(move || {
        let destination = leave_dest;
        async move {
            #[cfg(target_arch = "wasm32")]
            poll_leave(destination).await;
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = destination;
                std::future::pending::<()>().await;
            }
        }
    });
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let generation = *submit_gen.read();
            let want = attempt.read().clone();
            let hold = held_error.read().is_some() && !*pending.peek();
            if hold {
                return (generation, p, want, Ok(None));
            }
            match want {
                Some(sent) => {
                    let outcome = p
                        .submit(&sent.config, sent.form_version, &sent.submission, &sent.key)
                        .map(Some);
                    (generation, p, Some(sent), outcome)
                }
                None => (generation, p, None, Ok(None)),
            }
        }
    });
    use_effect(move || {
        let settled = matches!(
            submit_for(
                *submit_gen.read(),
                &live_port.read(),
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            Some(Ok(Some(_))) | Some(Err(_))
        );
        if settled && *pending.read() {
            pending.set(false);
        }
        if settled
            && matches!(
                effective_view(
                    attempt.read().as_ref(),
                    submit_for(
                        *submit_gen.read(),
                        &live_port.read(),
                        attempt.read().as_ref(),
                        (*submit.read()).as_ref(),
                    ),
                    *edits.read(),
                    held_error.read().as_ref(),
                ),
                View::Recorded(_, true)
            )
            && leave_dest.read().is_some()
        {
            leave_dest.set(None);
            guard_js(guard_keep_script());
        }
    });
    let mut focus_seen = use_signal(|| None::<String>);
    use_effect(move || {
        let view_now = effective_view(
            attempt.read().as_ref(),
            submit_for(
                *submit_gen.read(),
                &live_port.read(),
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            *edits.read(),
            held_error.read().as_ref(),
        );
        let target = error_focus(local_error.read().as_ref(), &view_now);
        let seen = focus_seen.read().clone();
        match target {
            Some((id, signature)) if seen.as_deref() != Some(signature.as_str()) => {
                focus_seen.set(Some(signature));
                guard_js(&guard_focus_script(id));
            }
            None if seen.is_some() => focus_seen.set(None),
            _ => {}
        }
    });
    use_effect(move || {
        let active = leave_guard(
            *edits.read(),
            &effective_view(
                attempt.read().as_ref(),
                submit_for(
                    *submit_gen.read(),
                    &live_port.read(),
                    attempt.read().as_ref(),
                    (*submit.read()).as_ref(),
                ),
                *edits.read(),
                held_error.read().as_ref(),
            ),
        );
        if *guard_sent.read() != Some(active) {
            if guard_sent.read().is_none() {
                guard_js(guard_install_script());
            }
            guard_js(guard_script(active));
            guard_sent.set(Some(active));
        }
    });
    use_drop(|| guard_js(guard_remove_script()));
    let config_changed = *live_config.read() != config;
    if config_changed {
        let now_view = effective_view(
            attempt.read().as_ref(),
            submit_for(
                *submit_gen.read(),
                &live_port.read(),
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            *edits.read(),
            held_error.read().as_ref(),
        );
        let hold = held_attempt(&now_view, attempt.read().as_ref());
        if let Some(hold) = &hold {
            let mut list = held.read().clone();
            stash_held(&mut list, hold.clone());
            held.set(list);
        }
        if let Some(draft) = held_draft_for(
            &now_view,
            &Draft {
                config: live_config.read().clone(),
                contact_name: contact_name.read().clone(),
                contact_detail: contact_detail.read().clone(),
                brief: brief.read().clone(),
                consent: *consent.read(),
                edits: *edits.read(),
            },
            hold.as_ref(),
        ) {
            let mut list = drafts.read().clone();
            stash_draft(&mut list, draft);
            drafts.set(list);
        }
        live_config.set(config.clone());
        attempt.set(None);
        local_error.set(None);
        contact_name.set(String::new());
        contact_detail.set(String::new());
        brief.set(String::new());
        consent.set(false);
        edits.set(0);
        pending.set(false);
        held_error.set(None);
        drop_campaign.set(false);
        leave_dest.set(None);
        let back = {
            let mut list = held.read().clone();
            let found = unstash_held(&mut list, &config);
            held.set(list);
            found
        };
        if let Some(back) = back {
            contact_name.set(back.submission.contact_name.clone());
            contact_detail.set(back.submission.contact_detail.clone());
            brief.set(back.submission.brief.clone());
            consent.set(back.submission.consent);
            edits.set(back.edits);
            attempt.set(Some(back));
            held_error.set(Some(FormError::Unavailable(
                "You returned to this form before its result was confirmed.".into(),
            )));
        }
        let draft = {
            let mut list = drafts.read().clone();
            let found = unstash_draft(&mut list, &config);
            drafts.set(list);
            found
        };
        if let Some(draft) = draft {
            contact_name.set(draft.contact_name);
            contact_detail.set(draft.contact_detail);
            brief.set(draft.brief);
            consent.set(draft.consent);
            edits.set(draft.edits);
        }
        let n = *load_gen.read() + 1;
        load_gen.set(n);
        let n = *submit_gen.read() + 1;
        submit_gen.set(n);
        let mut r = loaded;
        r.restart();
        let mut s = submit;
        s.restart();
        s.clear();
    }
    let current_port = live_port.peek().clone();
    if port_changed(&current_port, &port) {
        live_port.set(port.clone());
        let now_view = effective_view(
            attempt.read().as_ref(),
            submit_for(
                *submit_gen.read(),
                &current_port,
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            *edits.read(),
            held_error.read().as_ref(),
        );
        let hold = held_attempt(&now_view, attempt.read().as_ref());
        if let Some(saved) = &hold {
            let mut list = held.read().clone();
            stash_held(&mut list, saved.clone());
            held.set(list);
        }
        attempt.set(None);
        local_error.set(None);
        pending.set(false);
        held_error.set(None);
        drop_campaign.set(false);
        leave_dest.set(None);
        if hold.is_some() {
            let back = {
                let mut list = held.read().clone();
                let found = unstash_held(&mut list, &config);
                held.set(list);
                found
            };
            if let Some(back) = back {
                attempt.set(Some(back));
                held_error.set(Some(FormError::Unavailable(
                    "The connection changed before this request's result was confirmed.".into(),
                )));
            }
        }
        let n = *load_gen.read() + 1;
        load_gen.set(n);
        let n = *submit_gen.read() + 1;
        submit_gen.set(n);
        let mut r = loaded;
        r.restart();
        let mut s = submit;
        s.restart();
        s.clear();
    }
    let reload = Callback::new(move |_: ()| {
        let now_view = effective_view(
            attempt.read().as_ref(),
            submit_for(
                *submit_gen.read(),
                &live_port.read(),
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            *edits.read(),
            held_error.read().as_ref(),
        );
        let hold = held_attempt(&now_view, attempt.read().as_ref());
        attempt.set(None);
        held_error.set(None);
        local_error.set(None);
        pending.set(false);
        leave_dest.set(None);
        if let Some(back) = hold {
            attempt.set(Some(back));
            held_error.set(Some(FormError::Unavailable(
                "You returned to this form before its result was confirmed.".into(),
            )));
        }
        let n = *load_gen.read() + 1;
        load_gen.set(n);
        let mut r = loaded;
        r.restart();
    });
    let on_keep = Callback::new(move |_: ()| {
        leave_dest.set(None);
        guard_js(guard_keep_script());
        guard_js(&guard_keep_focus_script(*last_focus.read()));
    });
    let on_leave = Callback::new(move |_: ()| {
        let destination = leave_dest.read().clone().unwrap_or_default();
        leave_dest.set(None);
        guard_js(&guard_go_script(&destination));
    });
    let got = loaded.read();
    let got = loaded_for_port(*load_gen.read(), &port, &config, (*got).as_ref());
    match got {
        None => {
            let dest = leave_dest.read().clone();
            rsx! {
                div { class: "frm-root",
                    style { "{CSS}" }
                    main { class: "frm-card", aria_label: "Public form",
                        p { class: "frm-muted", id: "frm-loading", tabindex: "-1", role: "status", "Loading form…" }
                        {leave_dialog(dest, on_keep, on_leave, leave_focus)}
                    }
                }
            }
        }
        Some(Err(error)) => {
            let text = error.message().to_owned();
            let can_retry = error.load_retryable();
            let dest = leave_dest.read().clone();
            rsx! {
                div { class: "frm-root",
                    style { "{CSS}" }
                    main { class: "frm-card", aria_label: "Public form",
                        div { class: "frm-load-error", id: "frm-load-error", tabindex: "-1", role: "alert",
                            p { class: "frm-error", "{text}" }
                            if can_retry {
                                button {
                                    class: "frm-btn frm-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload.call(()),
                                    "Try again"
                                }
                            }
                        }
                        {leave_dialog(dest, on_keep, on_leave, leave_focus)}
                    }
                }
            }
        }
        Some(Ok(presentation)) => {
            let presentation = presentation.clone();
            let got_submit = submit.read();
            let attempt_now = attempt.read().clone();
            let edits_now = *edits.read();
            let view_now = effective_view(
                attempt_now.as_ref(),
                submit_for(
                    *submit_gen.read(),
                    &live_port.read(),
                    attempt_now.as_ref(),
                    (*got_submit).as_ref(),
                ),
                edits_now,
                held_error.read().as_ref(),
            );
            let retry_config = config.clone();
            let retry_port = port.clone();
            let retry_attempt = Callback::new(move |_: ()| {
                if *pending.read()
                    || !route_live(
                        &live_config.read(),
                        &retry_config,
                        &live_port.read(),
                        &retry_port,
                    )
                {
                    return;
                }
                if attempt.read().is_some() {
                    let current = {
                        let got = submit.read();
                        effective_view(
                            attempt.read().as_ref(),
                            submit_for(
                                *submit_gen.read(),
                                &live_port.read(),
                                attempt.read().as_ref(),
                                (*got).as_ref(),
                            ),
                            *edits.read(),
                            held_error.read().as_ref(),
                        )
                    };
                    if let View::Uncertain(error) = current {
                        held_error.set(Some(error));
                    }
                    pending.set(true);
                    let n = *submit_gen.read() + 1;
                    submit_gen.set(n);
                    let mut s = submit;
                    s.restart();
                    s.clear();
                }
            });
            let form_config = config.clone();
            let version_now = presentation.version;
            let submit_port = port.clone();
            let on_submit = Callback::new(move |_: ()| {
                if *pending.read()
                    || !route_live(
                        &live_config.read(),
                        &form_config,
                        &live_port.read(),
                        &submit_port,
                    )
                {
                    return;
                }
                let live_view = {
                    let got = submit.read();
                    effective_view(
                        attempt.read().as_ref(),
                        submit_for(
                            *submit_gen.read(),
                            &live_port.read(),
                            attempt.read().as_ref(),
                            (*got).as_ref(),
                        ),
                        *edits.read(),
                        held_error.read().as_ref(),
                    )
                };
                if matches!(live_view, View::Sending) {
                    return;
                }
                pending.set(true);
                let draft = Submission {
                    contact_name: contact_name.read().clone(),
                    contact_detail: contact_detail.read().clone(),
                    brief: brief.read().clone(),
                    consent: *consent.read(),
                    source: form_config
                        .source
                        .as_deref()
                        .and_then(usable_source)
                        .unwrap_or_else(|| "Direct web form".to_owned()),
                    campaign_id: if *drop_campaign.read() {
                        None
                    } else {
                        form_config
                            .campaign_id
                            .as_deref()
                            .and_then(usable_campaign)
                    },
                };
                let normalized = match draft.normalized() {
                    Ok(value) => value,
                    Err(error) => {
                        pending.set(false);
                        local_error.set(Some((draft.invalid_field(), error)));
                        return;
                    }
                };
                let same = attempt.read().clone().is_some_and(|current| {
                    current.submission == normalized
                        && current.config.holding_slug == form_config.holding_slug
                        && current.config.form_id == form_config.form_id
                        && current.form_version == version_now
                });
                match attempt_plan(&live_view, same) {
                    AttemptPlan::Replay => {
                        local_error.set(None);
                        match &live_view {
                            View::Uncertain(error) => held_error.set(Some(error.clone())),
                            _ => held_error.set(None),
                        }
                        let n = *submit_gen.read() + 1;
                        submit_gen.set(n);
                        let mut s = submit;
                        s.restart();
                        s.clear();
                        return;
                    }
                    AttemptPlan::Blocked => {
                        pending.set(false);
                        local_error.set(Some((
                            None,
                            FormError::Invalid(
                                blocked_text(
                                    &live_view,
                                    version_altered(attempt.read().as_ref(), version_now),
                                )
                                .to_owned(),
                            ),
                        )));
                        return;
                    }
                    AttemptPlan::Mint => {}
                }
                match mint_key() {
                    Some(key) => {
                        local_error.set(None);
                        held_error.set(None);
                        attempt.set(Some(Attempt {
                            config: form_config.clone(),
                            form_version: version_now,
                            submission: normalized,
                            key,
                            edits: *edits.read(),
                        }));
                        let n = *submit_gen.read() + 1;
                        submit_gen.set(n);
                        let mut s = submit;
                        s.restart();
                        s.clear();
                    }
                    None => {
                        pending.set(false);
                        local_error.set(Some((None, unavailable_key())));
                    }
                }
            });
            let campaign_config = config.clone();
            let campaign_port = port.clone();
            let on_campaign_retry = Callback::new(move |_: ()| {
                if *pending.read()
                    || !route_live(
                        &live_config.read(),
                        &campaign_config,
                        &live_port.read(),
                        &campaign_port,
                    )
                {
                    return;
                }
                drop_campaign.set(true);
                on_submit.call(());
            });
            let again_config = config.clone();
            let again_port = port.clone();
            let on_again = Callback::new(move |_: ()| {
                if *pending.read()
                    || !route_live(
                        &live_config.read(),
                        &again_config,
                        &live_port.read(),
                        &again_port,
                    )
                {
                    return;
                }
                let live_view = {
                    let got = submit.read();
                    effective_view(
                        attempt.read().as_ref(),
                        submit_for(
                            *submit_gen.read(),
                            &live_port.read(),
                            attempt.read().as_ref(),
                            (*got).as_ref(),
                        ),
                        *edits.read(),
                        held_error.read().as_ref(),
                    )
                };
                if !can_send_another(&live_view) {
                    return;
                }
                attempt.set(None);
                local_error.set(None);
                contact_name.set(String::new());
                contact_detail.set(String::new());
                brief.set(String::new());
                consent.set(false);
                edits.set(0);
                held_error.set(None);
                drop_campaign.set(false);
                leave_dest.set(None);
                let n = *load_gen.read() + 1;
                load_gen.set(n);
                let n = *submit_gen.read() + 1;
                submit_gen.set(n);
                let mut r = loaded;
                r.restart();
                let mut s = submit;
                s.restart();
                s.clear();
            });
            form_element(
                &presentation,
                &config,
                &view_now,
                local_error.read().as_ref(),
                version_altered(attempt_now.as_ref(), version_now),
                contact_name.read().clone(),
                contact_detail.read().clone(),
                brief.read().clone(),
                *consent.read(),
                on_submit,
                retry_attempt,
                reload,
                on_campaign_retry,
                on_again,
                contact_name,
                contact_detail,
                brief,
                consent,
                edits,
                local_error,
                leave_dest.read().clone(),
                on_keep,
                on_leave,
                leave_focus,
                last_focus,
            )
        }
    }
}

pub struct PublicFormRouteProps {
    pub host_key: Option<String>,
    pub base_url: String,
    pub holding_slug: String,
    pub form_id: String,
    pub origin: Option<String>,
    pub utm_source: Option<String>,
    pub campaign_id: Option<String>,
}

#[allow(non_snake_case)]
pub fn PublicFormRoute<T: Transport + Send + Sync + 'static>(
    transport: T,
    props: PublicFormRouteProps,
) -> Element {
    let PublicFormRouteProps {
        host_key,
        base_url,
        holding_slug,
        form_id,
        origin,
        utm_source,
        campaign_id,
    } = props;
    let mut memo = use_signal(|| None::<Arc<dyn FormPort>>);
    match route_config(
        &base_url,
        host_key.as_deref(),
        &holding_slug,
        &form_id,
        origin.as_deref(),
        utm_source.as_deref(),
        campaign_id.as_deref(),
    ) {
        Some(config) => {
            if memo.peek().is_none() {
                let made: Arc<dyn FormPort> = Arc::new(HttpFormPort::new(transport));
                memo.set(Some(made));
            }
            let port = memo.peek().clone().unwrap();
            PublicForm(port, config)
        }
        None => not_found_element(),
    }
}

#[allow(non_snake_case)]
pub fn PublicFormRouteFromQuery<T: Transport + Send + Sync + 'static>(
    transport: T,
    host_key: Option<String>,
    base_url: String,
    holding_slug: String,
    form_id: String,
    origin: Option<String>,
    query: Option<String>,
) -> Element {
    let mut memo = use_signal(|| None::<Arc<dyn FormPort>>);
    match route_config_from_query(
        &base_url,
        host_key.as_deref(),
        &holding_slug,
        &form_id,
        origin.as_deref(),
        query.as_deref(),
    ) {
        Some(config) => {
            if memo.peek().is_none() {
                let made: Arc<dyn FormPort> = Arc::new(HttpFormPort::new(transport));
                memo.set(Some(made));
            }
            let port = memo.peek().clone().unwrap();
            PublicForm(port, config)
        }
        None => not_found_element(),
    }
}

fn clear_stale(mut local: Signal<Option<(Option<Field>, FormError)>>) {
    let stale = local
        .read()
        .as_ref()
        .is_some_and(|(field, _)| field.is_some());
    if stale {
        local.set(None);
    }
}

fn unavailable_key() -> FormError {
    FormError::Unavailable(
        "Secure request key is unavailable. Reload the page, then try again.".into(),
    )
}

fn leave_dialog(
    dest: Option<String>,
    on_keep: Callback<()>,
    on_leave: Callback<()>,
    mut leave_focus_sig: Signal<usize>,
) -> Element {
    if dest.is_none() {
        return rsx! {
            span {}
        };
    }
    let keep_escape = on_keep;
    rsx! {
        div { class: "frm-leave", id: "frm-leave", role: "dialog", aria_modal: "true", aria_label: "Leave this request?",
            onkeydown: move |event| {
                if event.key() == Key::Named(NamedKey::Escape) {
                    keep_escape.call(());
                } else if event.key() == Key::Named(NamedKey::Tab) {
                    event.prevent_default();
                    let targets = ["frm-leave-keep", "frm-leave-leave"];
                    let next = leave_trap(
                        *leave_focus_sig.read(),
                        targets.len(),
                        event.modifiers().contains(Modifiers::SHIFT),
                    );
                    leave_focus_sig.set(next);
                    if let Some(id) = targets.get(next) {
                        guard_js(&guard_focus_script(id));
                    }
                }
            },
            h2 { "Leave this request?" }
            p { class: "frm-muted", "{leave_text()}" }
            div {
                button {
                    class: "frm-btn",
                    id: "frm-leave-keep",
                    type: "button",
                    autofocus: true,
                    onfocus: move |_| leave_focus_sig.set(0),
                    onclick: move |_| on_keep.call(()),
                    "Keep editing"
                }
                button {
                    class: "frm-btn frm-btn-danger",
                    id: "frm-leave-leave",
                    type: "button",
                    onfocus: move |_| leave_focus_sig.set(1),
                    onclick: move |_| on_leave.call(()),
                    "Leave this form"
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn form_element(
    presentation: &Presentation,
    config: &Config,
    view: &View,
    local: Option<&(Option<Field>, FormError)>,
    altered: bool,
    name_now: String,
    detail_now: String,
    brief_now: String,
    consent_now: bool,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_reload: Callback<()>,
    on_campaign_retry: Callback<()>,
    on_again: Callback<()>,
    mut name_sig: Signal<String>,
    mut detail_sig: Signal<String>,
    mut brief_sig: Signal<String>,
    mut consent_sig: Signal<bool>,
    mut edits_sig: Signal<u64>,
    local_sig: Signal<Option<(Option<Field>, FormError)>>,
    leave_dest: Option<String>,
    on_keep: Callback<()>,
    on_leave: Callback<()>,
    leave_focus_sig: Signal<usize>,
    mut last_focus_sig: Signal<&'static str>,
) -> Element {
    if let View::Recorded(receipt, true) = view {
        return rsx! {
            div { class: "frm-root",
                style { "{CSS}" }
                main { class: "frm-card", aria_label: "Public form", role: "status",
                    h2 { id: "frm-thanks", tabindex: "-1", "Thank you" }
                    p { class: "frm-muted", "Your message is awaiting review." }
                    p { class: "frm-note", "Reference {receipt.id} ({receipt.status})." }
                    button {
                        class: "frm-btn",
                        r#type: "button",
                        onclick: move |_| on_again.call(()),
                        "Send another request"
                    }
                }
            }
        };
    }
    let submitting = matches!(view, View::Sending);
    let note = uncertain_text(view, altered);
    let intro = intro_text(presentation);
    let (approved_headline, approved_summary) = approved_lines(presentation);
    let summary = if presentation.approved_text {
        None
    } else {
        presentation
            .headline
            .as_ref()
            .and_then(|_| presentation.summary.clone())
    };
    let media_src = presentation
        .media
        .as_ref()
        .map(|media| media_url(&config.base_url, &config.holding_slug, &media.id));
    let media_alt = presentation
        .media
        .as_ref()
        .map(|media| media.alt_text.clone());
    let button_label = if submitting {
        "Submitting…"
    } else {
        "Send request"
    };
    let bad = local
        .map(|(field, _)| invalid_fields(*field))
        .unwrap_or_default();
    let name_by = if bad.name { "frm-form-error" } else { "" };
    let detail_by = if bad.detail { "frm-form-error" } else { "" };
    let brief_by = if bad.brief { "frm-form-error" } else { "" };
    let consent_by = if bad.consent { "frm-form-error" } else { "" };
    rsx! {
        div { class: "frm-root",
            style { "{CSS}" }
            main { class: "frm-card", aria_label: "Public form",
                h1 { class: "frm-title", "{presentation.name}" }
                if !presentation.approved_text {
                    p { class: "frm-muted", "{intro}" }
                }
                if let Some(text) = summary {
                    p { class: "frm-muted", "{text}" }
                }
                if show_approved(presentation) {
                    section { aria_label: "Approved form content",
                        if let Some(text) = approved_headline {
                            h2 { "{text}" }
                        }
                        if let Some(text) = approved_summary {
                            p { "{text}" }
                        }
                        if let (Some(src), Some(alt)) = (media_src, media_alt) {
                            img {
                                class: "frm-media",
                                src: "{src}",
                                alt: "{alt}",
                                width: "640",
                                height: "400",
                            }
                        }
                    }
                }
                form {
                    onsubmit: move |event| {
                        event.prevent_default();
                        on_submit.call(());
                    },
                    label { class: "frm-label", r#for: "frm-name", "Name" }
                    input {
                        id: "frm-name",
                        name: "name",
                        class: "frm-input",
                        r#type: "text",
                        autocomplete: "name",
                        minlength: "2",
                        maxlength: "160",
                        aria_invalid: bad.name,
                        aria_describedby: "{name_by}",
                        value: "{name_now}",
                        onfocus: move |_| last_focus_sig.set("frm-name"),
                        oninput: move |event| {
                            clear_stale(local_sig);
                            name_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "frm-label", r#for: "frm-detail", "How can we contact you?" }
                    textarea {
                        id: "frm-detail",
                        name: "detail",
                        class: "frm-input",
                        rows: "3",
                        minlength: "3",
                        maxlength: "2000",
                        aria_invalid: bad.detail,
                        aria_describedby: "{detail_by}",
                        value: "{detail_now}",
                        onfocus: move |_| last_focus_sig.set("frm-detail"),
                        oninput: move |event| {
                            clear_stale(local_sig);
                            detail_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "frm-label", r#for: "frm-brief", "How can we help?" }
                    textarea {
                        id: "frm-brief",
                        name: "brief",
                        class: "frm-input",
                        rows: "3",
                        minlength: "3",
                        maxlength: "3000",
                        aria_invalid: bad.brief,
                        aria_describedby: "{brief_by}",
                        value: "{brief_now}",
                        onfocus: move |_| last_focus_sig.set("frm-brief"),
                        oninput: move |event| {
                            clear_stale(local_sig);
                            brief_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "frm-note", r#for: "frm-consent",
                        input {
                            id: "frm-consent",
                            name: "consent",
                            r#type: "checkbox",
                            checked: consent_now,
                            aria_invalid: bad.consent,
                            aria_describedby: "{consent_by}",
                            onfocus: move |_| last_focus_sig.set("frm-consent"),
                            onclick: move |_| {
                                clear_stale(local_sig);
                                let now = *consent_sig.read();
                                consent_sig.set(!now);
                                let n = *edits_sig.read();
                                edits_sig.set(n + 1);
                            },
                        }
                        span { "I agree to be contacted about this request." }
                    }
                    div {
                        button {
                            class: "frm-btn",
                            type: "submit",
                            aria_disabled: submitting,
                            "{button_label}"
                        }
                        if matches!(view, View::Uncertain(_)) {
                            button {
                                class: "frm-btn frm-btn-ghost",
                                type: "button",
                                disabled: submitting,
                                onclick: move |_| on_retry.call(()),
                                "Retry submitted request"
                            }
                        }
                    }
                    match view {
                        View::Uncertain(error) => rsx! {
                            div { class: "frm-load-error", id: "frm-submit-error", tabindex: "-1", role: "alert",
                                p { class: "frm-error", "{error.message()}" }
                                if let Some(text) = note {
                                    p { class: "frm-note", "{text}" }
                                }
                            }
                        },
                        View::Failed(error) => rsx! {
                            div { class: "frm-load-error", id: "frm-submit-error", tabindex: "-1", role: "alert",
                                p { class: "frm-error", "{error.message()}" }
                                if let Some(hint) = fail_hint(error) {
                                    p { class: "frm-note", "{hint}" }
                                }
                                if fail_campaign(error) {
                                    button {
                                        class: "frm-btn frm-btn-ghost",
                                        type: "button",
                                        disabled: submitting,
                                        onclick: move |_| on_campaign_retry.call(()),
                                        "Send without campaign"
                                    }
                                }
                                if fail_reload(error) {
                                    button {
                                        class: "frm-btn frm-btn-ghost",
                                        type: "button",
                                        onclick: move |_| on_reload.call(()),
                                        "Reload form"
                                    }
                                }
                            }
                        },
                        View::Recorded(_, false) => rsx! {
                            p { class: "frm-note", role: "status", "Your submitted request is awaiting review. Your newer details are still here." }
                        },
                        _ => rsx! { span {} },
                    }
                    if let Some((_, error)) = local {
                        p { id: "frm-form-error", class: "frm-error", tabindex: "-1", role: "alert", "{error.message()}" }
                    }
                }
                {leave_dialog(leave_dest, on_keep, on_leave, leave_focus_sig)}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AttemptPlan, Click, Draft, View, approved_lines, attempt_plan, blocked_text,
        can_send_another,
        effective_view,
        error_focus, fail_campaign, fail_hint, fail_reload,
        guard_focus_script, guard_go_script, guard_install_script, guard_keep_focus_script,
        guard_keep_script,
        guard_remove_script, guard_script, held_attempt, held_draft, held_draft_for, intro_text,
        leave_click,
        leave_guard, leave_pop, leave_text, leave_trap, leave_trav, loaded_for, loaded_for_port,
        port_changed,
        route_config, route_config_from_query, route_live,
        same_form, show_approved, stash_draft,
        stash_held, submit_for, uncertain_text, unstash_draft, unstash_held, version_altered,
        view_for,
    };
    use crate::port::{Config, Field, FormError, Media, Presentation, Receipt, Submission};

    fn receipt() -> Receipt {
        Receipt {
            id: "lead-1".into(),
            status: "pending".into(),
        }
    }

    fn presentation(
        headline: Option<&str>,
        summary: Option<&str>,
        approved: bool,
    ) -> Presentation {
        Presentation {
            id: "form-1".into(),
            name: "Contact".into(),
            version: 2,
            headline: headline.map(ToOwned::to_owned),
            summary: summary.map(ToOwned::to_owned),
            media: None,
            approved_text: approved,
        }
    }

    #[test]
    fn error_focus_targets_the_invalid_field_then_the_submit_error_then_thanks() {
        let consent = FormError::Invalid("Agree to be contacted ".into());
        let local_consent = (Some(Field::Consent), consent.clone());
        let focused = error_focus(Some(&local_consent), &View::Ready).unwrap();
        assert_eq!(focused.0, "frm-consent");
        for (field, target) in [
            (Field::Name, "frm-name"),
            (Field::Detail, "frm-detail"),
            (Field::Brief, "frm-brief"),
        ] {
            let local = (Some(field), consent.clone());
            assert_eq!(error_focus(Some(&local), &View::Ready).unwrap().0, target);
        }
        let local_none = (None, consent.clone());
        assert_eq!(
            error_focus(Some(&local_none), &View::Ready).unwrap().0,
            "frm-form-error"
        );
        assert_ne!(
            error_focus(Some(&local_consent), &View::Ready).unwrap().1,
            error_focus(Some(&local_none), &View::Ready).unwrap().1
        );
        let source_local = (Some(Field::Source), consent.clone());
        assert_eq!(
            error_focus(Some(&source_local), &View::Ready).unwrap().0,
            "frm-form-error"
        );
        let denied = FormError::Denied("Use the form website.".into());
        assert_eq!(
            error_focus(Some(&local_consent), &View::Failed(denied.clone()))
                .unwrap()
                .0,
            "frm-consent"
        );
        assert_eq!(
            error_focus(None, &View::Failed(denied.clone())).unwrap().0,
            "frm-submit-error"
        );
        let down = FormError::Unavailable("Form service is unavailable.".into());
        let uncertain = error_focus(None, &View::Uncertain(down)).unwrap();
        assert_eq!(uncertain.0, "frm-submit-error");
        assert_ne!(
            uncertain.1,
            error_focus(None, &View::Failed(denied)).unwrap().1
        );
        assert_eq!(
            error_focus(None, &View::Recorded(receipt(), true)).unwrap().0,
            "frm-thanks"
        );
        assert_eq!(error_focus(None, &View::Ready), None);
        assert_eq!(error_focus(None, &View::Sending), None);
        assert_eq!(error_focus(None, &View::Recorded(receipt(), false)), None);
    }

    #[test]
    fn send_another_opens_only_after_a_recorded_send() {
        assert!(can_send_another(&View::Recorded(receipt(), true)));
        assert!(!can_send_another(&View::Recorded(receipt(), false)));
        assert!(!can_send_another(&View::Ready));
        assert!(!can_send_another(&View::Sending));
        assert!(!can_send_another(&View::Uncertain(FormError::Unavailable(
            "Down.".into()
        ))));
        assert!(!can_send_another(&View::Failed(FormError::Denied(
            "No.".into()
        ))));
    }

    #[test]
    fn intro_uses_the_single_approved_line_without_preview_mixing() {
        assert_eq!(
            intro_text(&presentation(Some("Approved hi"), None, true)),
            "Approved hi"
        );
        assert_eq!(
            intro_text(&presentation(None, Some("Approved sum"), true)),
            "Approved sum"
        );
        assert_eq!(
            intro_text(&presentation(Some("Preview hi"), Some("Preview sum"), false)),
            "Preview hi"
        );
        assert_eq!(intro_text(&presentation(None, None, false)), "Contact our team.");
        assert!(show_approved(&presentation(None, Some("Approved sum"), true)));
        assert!(!show_approved(&presentation(Some("Preview hi"), None, false)));
    }

    #[test]
    fn approved_lines_carry_only_the_approved_pair() {
        assert_eq!(
            approved_lines(&presentation(Some("Approved hi"), Some("Approved sum"), true)),
            (
                Some("Approved hi".to_owned()),
                Some("Approved sum".to_owned())
            )
        );
        assert_eq!(
            approved_lines(&presentation(None, Some("Approved sum"), true)),
            (None, Some("Approved sum".to_owned()))
        );
        assert_eq!(
            approved_lines(&presentation(Some("Preview hi"), Some("Preview sum"), false)),
            (None, None)
        );
    }

    #[test]
    fn leave_guard_tracks_unsent_and_uncertain_work() {
        assert!(!leave_guard(0, &View::Ready));
        assert!(leave_guard(1, &View::Ready));
        assert!(!leave_guard(0, &View::Recorded(receipt(), true)));
        assert!(!leave_guard(3, &View::Recorded(receipt(), true)));
        assert!(leave_guard(4, &View::Recorded(receipt(), false)));
        assert!(leave_guard(0, &View::Sending));
        assert!(leave_guard(0, &View::Uncertain(FormError::Unavailable("Down.".into()))));
        assert!(leave_guard(2, &View::Failed(FormError::Denied("No.".into()))));
        assert!(!leave_guard(0, &View::Failed(FormError::Denied("No.".into()))));
    }

    #[test]
    fn leave_guard_scripts_install_toggle_and_remove() {
        let install = guard_install_script();
        assert!(install.contains("beforeunload"));
        assert!(install.contains("__erpxFormsLeaveGuard"));
        assert!(install.contains("__erpxFormsDirty=false"));
        assert_eq!(
            guard_script(true),
            "window.__erpxFormsDirty=true;window.__erpxFormsSource=location.href;"
        );
        assert_eq!(guard_script(false), "window.__erpxFormsDirty=false;");
        let remove = guard_remove_script();
        assert!(remove.contains("removeEventListener('beforeunload'"));
        assert!(remove.contains("delete window.__erpxFormsLeaveGuard"));
    }

    #[test]
    fn route_from_query_carries_legacy_campaign_tracking() {
        let config = route_config_from_query(
            "https://acme.example.test",
            Some("forms"),
            "acme",
            "form-1",
            Some("https://acme.example.test"),
            Some("utm_source=spring+sale&campaignId=camp-1"),
        )
        .unwrap();
        assert_eq!(
            config,
            Config::new("https://acme.example.test", "acme", "form-1")
                .with_origin("https://acme.example.test")
                .with_tracking(Some("spring sale"), Some("camp-1"))
        );
        let bare = route_config_from_query("", Some("forms"), "acme", "form-1", None, None).unwrap();
        assert_eq!(bare.source, None);
        assert_eq!(bare.campaign_id, None);
        assert_eq!(
            route_config_from_query("", Some("portal"), "acme", "form-1", None, Some("campaignId=c1")),
            None
        );
        assert_eq!(
            route_config_from_query("", Some("forms"), "Acme", "form-1", None, Some("campaignId=c1")),
            None
        );
    }

    #[test]
    fn route_from_query_rejects_conflicting_duplicate_tracking() {
        for query in [
            "utm_source=spring&utm_source=autumn",
            "campaignId=camp-1&campaignId=camp-2",
            "campaign_id=camp-1&campaign_id=camp-2",
            "campaignId=camp-1&campaign%49d=camp-2",
            "campaignId=camp-1&campaign%49d=camp-2&campaign_id=snake",
            "utm%5Fsource=spring&utm_source=autumn",
            "utm_source=spring&utm%5fsource=autumn",
        ] {
            assert_eq!(
                route_config_from_query("", Some("forms"), "acme", "form-1", None, Some(query)),
                None,
                "{query}"
            );
        }
        let same = route_config_from_query(
            "",
            Some("forms"),
            "acme",
            "form-1",
            None,
            Some("campaignId=camp-1&campaignId=camp-1&utm_source=spring+sale&utm_source=spring%20sale"),
        )
        .unwrap();
        assert_eq!(same.campaign_id.as_deref(), Some("camp-1"));
        assert_eq!(same.source.as_deref(), Some("spring sale"));
        let encoded_same = route_config_from_query(
            "",
            Some("forms"),
            "acme",
            "form-1",
            None,
            Some("campaignId=camp-1&campaign%49d=camp-1&utm%5Fsource=spring&utm_source=spring"),
        )
        .unwrap();
        assert_eq!(encoded_same.campaign_id.as_deref(), Some("camp-1"));
        assert_eq!(encoded_same.source.as_deref(), Some("spring"));
    }

    #[test]
    fn route_selection_allows_only_supported_origin_scopes() {
        for origin in [
            "https://acme.example.test",
            "https://acme.example.test:8443",
            "http://127.0.0.1:3100",
            "http://localhost:3100",
            "http://[::1]:3100",
        ] {
            let config = route_config(
                "https://acme.example.test",
                Some("forms"),
                "acme",
                "form-1",
                Some(origin),
                None,
                None,
            )
            .unwrap_or_else(|| panic!("{origin}"));
            assert_eq!(config.origin.as_deref(), Some(origin));
        }
        assert!(
            route_config(
                "https://acme.example.test",
                Some("forms"),
                "acme",
                "form-1",
                None,
                None,
                None,
            )
            .is_some()
        );
        for origin in [
            "",
            "ftp://acme.example.test",
            "http://acme.example.test",
            "https://user@acme.example.test",
            "https://acme.example.test?x=1",
            "https://acme.example.test#top",
            "https://",
            "https://-acme.example.test",
            "https://acme.example.test ",
        ] {
            assert_eq!(
                route_config(
                    "https://acme.example.test",
                    Some("forms"),
                    "acme",
                    "form-1",
                    Some(origin),
                    None,
                    None,
                ),
                None,
                "{origin}"
            );
        }
    }

    fn attempt(config: Config, key: &str) -> super::Attempt {
        super::Attempt {
            config,
            form_version: 2,
            submission: Submission {
                contact_name: "Test guest".into(),
                contact_detail: "guest@example.invalid".into(),
                brief: "Room inquiry".into(),
                consent: true,
                source: "hotel site".into(),
                campaign_id: None,
            },
            key: key.into(),
            edits: 3,
        }
    }

    fn form_config() -> Config {
        Config::new("https://acme.example.test", "acme", "form-1")
            .with_origin("https://acme.example.test")
    }

    #[test]
    fn held_attempt_keeps_only_unknown_outcomes() {
        let held = attempt(form_config(), "pubform-0123456789abcdef0123456789abcdef");
        assert_eq!(held_attempt(&View::Sending, Some(&held)), Some(held.clone()));
        assert_eq!(
            held_attempt(
                &View::Uncertain(FormError::Unavailable("Down.".into())),
                Some(&held)
            ),
            Some(held.clone())
        );
        assert_eq!(held_attempt(&View::Ready, Some(&held)), None);
        assert_eq!(
            held_attempt(
                &View::Failed(FormError::Denied("Use the form website.".into())),
                Some(&held)
            ),
            None
        );
        assert_eq!(
            held_attempt(&View::Recorded(receipt(), true), Some(&held)),
            None
        );
        assert_eq!(held_attempt(&View::Sending, None), None);
    }

    #[test]
    fn stash_replaces_same_form_and_unstash_matches_by_identity() {
        let first = attempt(form_config(), "pubform-0123456789abcdef0123456789abcdef");
        let second = attempt(
            form_config().with_source("spring sale"),
            "pubform-fedcba9876543210fedcba9876543210",
        );
        let other = attempt(
            Config::new("https://acme.example.test", "acme", "form-2")
                .with_origin("https://acme.example.test"),
            "pubform-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        );
        assert!(same_form(&first.config, &second.config));
        assert!(!same_form(&first.config, &other.config));
        let mut list = Vec::new();
        stash_held(&mut list, first);
        stash_held(&mut list, other.clone());
        stash_held(&mut list, second.clone());
        assert_eq!(list.len(), 2);
        assert_eq!(unstash_held(&mut list, &form_config()), Some(second));
        assert_eq!(unstash_held(&mut list, &form_config()), None);
        assert_eq!(unstash_held(&mut list, &other.config), Some(other));
        assert!(list.is_empty());
    }

    #[test]
    fn loaded_for_drops_the_prior_forms_result_after_a_switch() {
        let loaded = (form_config(), Ok(ready()));
        assert_eq!(loaded_for(&form_config(), Some(&loaded)), Some(&loaded.1));
        assert_eq!(loaded_for(&other_config(), Some(&loaded)), None);
        let failed = (form_config(), Err(FormError::Denied("No.".into())));
        assert_eq!(loaded_for(&other_config(), Some(&failed)), None);
        assert_eq!(
            loaded_for(&form_config(), Some(&failed)),
            Some(&failed.1)
        );
        let empty: Option<&(Config, Result<Presentation, FormError>)> = None;
        assert_eq!(loaded_for(&form_config(), empty), None);
    }

    #[test]
    fn port_changed_only_for_a_new_port_instance() {
        let first: Arc<dyn FormPort> = Fake::new(vec![], vec![]);
        assert!(!port_changed(&first, &first.clone()));
        let second: Arc<dyn FormPort> = Fake::new(vec![], vec![]);
        assert!(port_changed(&first, &second));
    }

    #[test]
    fn loaded_for_port_drops_prior_port_generation_and_config_results() {
        let first: Arc<dyn FormPort> = Fake::new(vec![], vec![]);
        let second: Arc<dyn FormPort> = Fake::new(vec![], vec![]);
        let loaded = (7, first.clone(), form_config(), Ok(ready()));
        assert_eq!(
            loaded_for_port(7, &first, &form_config(), Some(&loaded)),
            Some(&loaded.3)
        );
        assert_eq!(
            loaded_for_port(7, &second, &form_config(), Some(&loaded)),
            None
        );
        assert_eq!(
            loaded_for_port(8, &first, &form_config(), Some(&loaded)),
            None
        );
        assert_eq!(
            loaded_for_port(7, &first, &other_config(), Some(&loaded)),
            None
        );
        let refreshed = (8, first.clone(), form_config(), Ok(ready()));
        assert_eq!(
            loaded_for_port(8, &first, &form_config(), Some(&refreshed)),
            Some(&refreshed.3)
        );
        let failed = (
            7,
            first.clone(),
            form_config(),
            Err(FormError::Denied("No.".into())),
        );
        assert_eq!(
            loaded_for_port(7, &second, &form_config(), Some(&failed)),
            None
        );
        assert_eq!(
            loaded_for_port(8, &first, &form_config(), Some(&failed)),
            None
        );
        assert_eq!(
            loaded_for_port(7, &first, &form_config(), Some(&failed)),
            Some(&failed.3)
        );
        assert_eq!(loaded_for_port(7, &first, &form_config(), None), None);
    }

    #[test]
    fn submit_for_drops_prior_attempt_port_and_generation_results() {
        let first: Arc<dyn FormPort> = Fake::new(vec![], vec![]);
        let second: Arc<dyn FormPort> = Fake::new(vec![], vec![]);
        let sent = attempt(form_config(), "pubform-0123456789abcdef0123456789abcdef");
        let other = attempt(other_config(), "pubform-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let recorded = (3, first.clone(), Some(sent.clone()), Ok(Some(receipt())));
        assert_eq!(
            submit_for(3, &first, Some(&sent), Some(&recorded)),
            Some(&recorded.3)
        );
        assert_eq!(submit_for(3, &first, Some(&other), Some(&recorded)), None);
        assert_eq!(submit_for(3, &second, Some(&sent), Some(&recorded)), None);
        assert_eq!(submit_for(4, &first, Some(&sent), Some(&recorded)), None);
        assert_eq!(submit_for(3, &first, None, Some(&recorded)), None);
        let replayed = (4, first.clone(), Some(sent.clone()), Ok(Some(receipt())));
        assert_eq!(
            submit_for(4, &first, Some(&sent), Some(&replayed)),
            Some(&replayed.3)
        );
        let failed = (
            3,
            first.clone(),
            Some(sent.clone()),
            Err(FormError::Denied("No.".into())),
        );
        assert_eq!(submit_for(3, &first, Some(&other), Some(&failed)), None);
        assert_eq!(submit_for(3, &second, Some(&sent), Some(&failed)), None);
        assert_eq!(
            submit_for(3, &first, Some(&sent), Some(&failed)),
            Some(&failed.3)
        );
        let idle = (3, first.clone(), None, Ok(None));
        assert_eq!(submit_for(3, &first, Some(&sent), Some(&idle)), None);
        assert_eq!(submit_for(3, &first, Some(&sent), None), None);
    }

    #[test]
    fn route_live_only_for_the_current_route_and_port() {
        let first: Arc<dyn FormPort> = Fake::new(vec![], vec![]);
        let second: Arc<dyn FormPort> = Fake::new(vec![], vec![]);
        assert!(route_live(
            &form_config(),
            &form_config(),
            &first,
            &first.clone()
        ));
        assert!(!route_live(
            &other_config(),
            &form_config(),
            &first,
            &first.clone()
        ));
        assert!(!route_live(
            &form_config().with_source("spring sale"),
            &form_config(),
            &first,
            &first.clone()
        ));
        assert!(!route_live(
            &form_config(),
            &form_config(),
            &second,
            &first.clone()
        ));
    }

    #[test]
    fn effective_view_held_error_wins_only_with_an_attempt() {
        let held = attempt(form_config(), "pubform-0123456789abcdef0123456789abcdef");
        let held_error = FormError::Unavailable(
            "You returned to this form before its result was confirmed.".into(),
        );
        assert_eq!(
            effective_view(Some(&held), None, held.edits, Some(&held_error)),
            View::Uncertain(held_error.clone())
        );
        assert_eq!(effective_view(None, None, 0, Some(&held_error)), View::Ready);
        assert_eq!(
            effective_view(Some(&held), None, held.edits, None),
            View::Sending
        );
        let denied = FormError::Denied("Use the form website.".into());
        assert_eq!(
            effective_view(Some(&held), Some(&Err(denied.clone())), held.edits, None),
            View::Failed(denied)
        );
        assert_eq!(
            effective_view(
                Some(&held),
                Some(&Ok(Some(receipt()))),
                held.edits,
                None
            ),
            View::Recorded(receipt(), true)
        );
        assert_eq!(
            view_for(Some(&held), Some(&Ok(Some(receipt()))), held.edits + 1),
            View::Recorded(receipt(), false)
        );
        let gone = FormError::Gone("Form not found.".into());
        assert_eq!(
            effective_view(
                Some(&held),
                Some(&Err(gone.clone())),
                held.edits,
                Some(&held_error)
            ),
            View::Uncertain(gone.clone())
        );
        assert_eq!(
            effective_view(Some(&held), Some(&Err(gone.clone())), held.edits, None),
            View::Failed(gone)
        );
        for latest in [
            FormError::NotReady("Not ready.".into()),
            FormError::PresentationInvalid("Invalid presentation.".into()),
        ] {
            assert_eq!(
                effective_view(
                    Some(&held),
                    Some(&Err(latest.clone())),
                    held.edits,
                    Some(&held_error)
                ),
                View::Uncertain(latest.clone())
            );
            assert_eq!(
                effective_view(Some(&held), Some(&Err(latest.clone())), held.edits, None),
                View::Failed(latest)
            );
        }
        assert_eq!(
            effective_view(
                Some(&held),
                Some(&Ok(Some(receipt()))),
                held.edits,
                Some(&held_error)
            ),
            View::Recorded(receipt(), true)
        );
        let ambiguous = FormError::Unavailable("Form service is unavailable.".into());
        assert_eq!(
            effective_view(
                Some(&held),
                Some(&Err(ambiguous.clone())),
                held.edits,
                Some(&held_error)
            ),
            View::Uncertain(ambiguous)
        );
        assert_eq!(
            effective_view(Some(&held), Some(&Ok(None)), held.edits, Some(&held_error)),
            View::Uncertain(held_error)
        );
    }

    #[test]
    fn returned_attempt_replays_only_the_exact_submission() {
        let sent = attempt(form_config(), "pubform-0123456789abcdef0123456789abcdef");
        let uncertain = View::Uncertain(FormError::Unavailable("Down.".into()));
        let mut list = Vec::new();
        stash_held(&mut list, held_attempt(&uncertain, Some(&sent)).unwrap());
        let elsewhere = Config::new("https://acme.example.test", "acme", "form-2")
            .with_origin("https://acme.example.test");
        assert_eq!(unstash_held(&mut list, &elsewhere), None);
        let returned_config = form_config().with_source("spring sale");
        let back = unstash_held(&mut list, &returned_config).unwrap();
        assert_eq!(back, sent);
        assert_eq!(back.key, "pubform-0123456789abcdef0123456789abcdef");
        let held_error = FormError::Unavailable(
            "You returned to this form before its result was confirmed.".into(),
        );
        let view = effective_view(Some(&back), None, back.edits, Some(&held_error));
        assert_eq!(view, View::Uncertain(held_error));
        assert_eq!(attempt_plan(&view, true), AttemptPlan::Replay);
        assert_eq!(attempt_plan(&view, false), AttemptPlan::Blocked);
        assert!(leave_guard(back.edits, &view));
    }

    #[test]
    fn recorded_identical_resend_replays_instead_of_minting_a_duplicate() {
        assert_eq!(
            attempt_plan(&View::Recorded(receipt(), false), true),
            AttemptPlan::Replay
        );
        assert_eq!(
            attempt_plan(&View::Recorded(receipt(), true), true),
            AttemptPlan::Replay
        );
        assert_eq!(
            attempt_plan(&View::Recorded(receipt(), false), false),
            AttemptPlan::Mint
        );
        assert_eq!(
            attempt_plan(&View::Failed(FormError::Denied("No.".into())), true),
            AttemptPlan::Mint
        );
        assert_eq!(
            attempt_plan(&View::Sending, true),
            AttemptPlan::Blocked
        );
    }

    #[test]
    fn uncertain_altered_version_stays_locked_to_frozen_retry() {
        let sent = attempt(form_config(), "pubform-0123456789abcdef0123456789abcdef");
        let uncertain = View::Uncertain(FormError::Unavailable("Down.".into()));
        assert!(version_altered(Some(&sent), 3));
        assert!(!version_altered(Some(&sent), 2));
        assert!(!version_altered(None, 3));
        let recovery = uncertain_text(&uncertain, true).unwrap();
        assert!(recovery.contains("Retry sends the exact submitted request."));
        assert!(recovery.contains("cannot be sent yet"));
        assert!(recovery.contains("definite result first"));
        assert_eq!(
            uncertain_text(&uncertain, false),
            Some("The result is uncertain. Retry sends the exact submitted request.")
        );
        assert_eq!(uncertain_text(&View::Ready, true), None);
        assert_eq!(
            uncertain_text(&View::Failed(FormError::Denied("No.".into())), true),
            None
        );
        assert_eq!(attempt_plan(&uncertain, false), AttemptPlan::Blocked);
        assert!(
            blocked_text(&uncertain, true)
                .contains("has changed since it was sent, and its result is still unconfirmed")
        );
        assert_eq!(
            blocked_text(&uncertain, false),
            "Retry the submitted request first. Your newer details are still here."
        );
        let mut list = Vec::new();
        stash_held(&mut list, sent.clone());
        let back = unstash_held(&mut list, &form_config()).unwrap();
        assert_eq!(back, sent);
        assert_eq!(back.key, "pubform-0123456789abcdef0123456789abcdef");
        assert_eq!(back.form_version, 2);
    }

    #[test]
    fn fail_guidance_reload_matrix() {
        assert!(fail_reload(&FormError::Conflict(
            "The approved form changed. Reload before submitting.".into()
        )));
        assert!(!fail_reload(&FormError::Denied(
            "Use the form website.".into()
        )));
        assert!(!fail_reload(&FormError::Invalid(
            "Use one bounded public form submission.".into()
        )));
        assert!(!fail_reload(&FormError::RateLimited(
            "Too many submissions. Try again later.".into()
        )));
        assert!(!fail_reload(&FormError::NotFound("Form not found.".into())));
        assert_eq!(
            fail_hint(&FormError::RateLimited(
                "Too many submissions. Try again later.".into()
            )),
            Some(
                "Too many submissions. Wait a moment, then try again. Your details are still here."
            )
        );
        assert_eq!(fail_hint(&FormError::Conflict("Changed.".into())), None);
        assert_eq!(fail_hint(&FormError::Denied("No.".into())), None);
        let campaign = FormError::Campaign("Campaign ID is unavailable.".into());
        assert!(fail_campaign(&campaign));
        assert!(!fail_campaign(&FormError::Invalid("Bad.".into())));
        assert!(!fail_reload(&campaign));
        assert_eq!(
            fail_hint(&campaign),
            Some("This link's campaign is no longer available. Your details are still here.")
        );
        let branch = FormError::NoBranch("The form has no active receiving branch.".into());
        assert!(!fail_reload(&branch));
        assert!(!fail_campaign(&branch));
        assert_eq!(
            fail_hint(&branch),
            Some("This form is not accepting requests right now. Your details are still here.")
        );
        let gone = FormError::Gone("Form not found.".into());
        assert!(fail_reload(&gone));
        assert!(!fail_campaign(&gone));
        assert_eq!(
            fail_hint(&gone),
            Some("This form is no longer available. Your details are still here.")
        );
        assert!(!gone.retryable());
        assert!(!gone.load_retryable());
        assert_eq!(attempt_plan(&View::Failed(gone), true), AttemptPlan::Mint);
        let not_ready = FormError::NotReady(
            "The approved form presentation is currently unavailable.".into(),
        );
        assert!(fail_reload(&not_ready));
        assert!(!fail_campaign(&not_ready));
        assert_eq!(
            fail_hint(&not_ready),
            Some("This form is not ready to receive requests right now. Your details are still here.")
        );
        assert!(!not_ready.retryable());
        assert_eq!(
            attempt_plan(&View::Failed(not_ready), true),
            AttemptPlan::Mint
        );
        let broken =
            FormError::PresentationInvalid("Review the saved form presentation.".into());
        assert!(fail_reload(&broken));
        assert!(!fail_campaign(&broken));
        assert_eq!(
            fail_hint(&broken),
            Some("This form is unavailable right now. Your details are still here.")
        );
        assert!(!broken.retryable());
        assert!(broken.load_retryable());
        assert_eq!(
            attempt_plan(&View::Failed(broken), true),
            AttemptPlan::Mint
        );
    }

    fn draft(config: Config, edits: u64) -> Draft {
        Draft {
            config,
            contact_name: "Ada Lovelace".into(),
            contact_detail: "ada@example.invalid".into(),
            brief: "Room inquiry".into(),
            consent: true,
            edits,
        }
    }

    #[test]
    fn held_draft_keeps_only_unsent_drafts() {
        let kept = draft(form_config(), 2);
        assert_eq!(held_draft(&View::Ready, &kept), Some(kept.clone()));
        assert_eq!(held_draft(&View::Ready, &draft(form_config(), 0)), None);
        assert_eq!(held_draft(&View::Sending, &kept), None);
        assert_eq!(
            held_draft(
                &View::Uncertain(FormError::Unavailable("Down.".into())),
                &kept
            ),
            None
        );
        assert_eq!(
            held_draft(
                &View::Failed(FormError::Denied("Use the form website.".into())),
                &kept
            ),
            Some(kept.clone())
        );
        assert_eq!(
            held_draft(
                &View::Failed(FormError::Denied("Use the form website.".into())),
                &draft(form_config(), 0)
            ),
            None
        );
        assert_eq!(
            held_draft(&View::Recorded(receipt(), true), &kept),
            None
        );
        assert_eq!(
            held_draft(&View::Recorded(receipt(), false), &kept),
            Some(kept)
        );
    }

    #[test]
    fn held_draft_for_keeps_newer_edits_beside_a_held_attempt() {
        let held = attempt(form_config(), "pubform-0123456789abcdef0123456789abcdef");
        let uncertain = View::Uncertain(FormError::Unavailable("Down.".into()));
        let mut newer = draft(form_config(), held.edits + 1);
        newer.brief = "A newer room inquiry".into();
        assert_eq!(
            held_draft_for(&uncertain, &newer, Some(&held)),
            Some(newer.clone())
        );
        assert_eq!(
            held_draft_for(
                &uncertain,
                &draft(form_config(), held.edits),
                Some(&held)
            ),
            None
        );
        assert_eq!(
            held_draft_for(&View::Sending, &newer, Some(&held)),
            Some(newer.clone())
        );
        assert_eq!(
            held_draft_for(&View::Ready, &draft(form_config(), 2), None),
            Some(draft(form_config(), 2))
        );
        assert_eq!(held_draft_for(&uncertain, &newer, None), None);
    }

    #[test]
    fn stash_draft_replaces_same_form_and_unstash_matches_by_identity() {
        let first = draft(form_config(), 1);
        let mut second = draft(form_config().with_source("spring sale"), 3);
        second.brief = "A newer room inquiry".into();
        let other = draft(
            Config::new("https://acme.example.test", "acme", "form-2")
                .with_origin("https://acme.example.test"),
            1,
        );
        let mut list = Vec::new();
        stash_draft(&mut list, first);
        stash_draft(&mut list, other.clone());
        stash_draft(&mut list, second.clone());
        assert_eq!(list.len(), 2);
        assert_eq!(unstash_draft(&mut list, &form_config()), Some(second));
        assert_eq!(unstash_draft(&mut list, &form_config()), None);
        assert_eq!(unstash_draft(&mut list, &other.config), Some(other));
        assert!(list.is_empty());
        assert!(leave_guard(3, &View::Ready));
    }

    fn click() -> Click {
        Click {
            anchor: true,
            ..Default::default()
        }
    }

    #[test]
    fn leave_click_intercepts_only_a_plain_dirty_anchor_navigation() {
        assert!(leave_click(true, &click()));
        assert!(!leave_click(false, &click()));
        let mut changed = click();
        changed.prevented = true;
        assert!(!leave_click(true, &changed));
        let mut changed = click();
        changed.button = 1;
        assert!(!leave_click(true, &changed));
        let mut changed = click();
        changed.modified = true;
        assert!(!leave_click(true, &changed));
        let mut changed = click();
        changed.anchor = false;
        assert!(!leave_click(true, &changed));
        let mut changed = click();
        changed.blank = true;
        assert!(!leave_click(true, &changed));
        let mut changed = click();
        changed.download = true;
        assert!(!leave_click(true, &changed));
        let mut changed = click();
        changed.hash = true;
        assert!(!leave_click(true, &changed));
        let mut changed = click();
        changed.same = true;
        assert!(!leave_click(true, &changed));
    }

    #[test]
    fn leave_pop_and_traverse_follow_the_captured_source() {
        assert!(leave_pop("https://acme.example.test/forms/a/f1", "https://acme.example.test/"));
        assert!(!leave_pop("https://acme.example.test/forms/a/f1", "https://acme.example.test/forms/a/f1"));
        assert!(!leave_pop("", "https://acme.example.test/"));
        assert!(leave_trav(true, true, "https://acme.example.test/", "https://acme.example.test/forms/a/f1"));
        assert!(!leave_trav(false, true, "https://acme.example.test/", "https://acme.example.test/forms/a/f1"));
        assert!(!leave_trav(true, false, "https://acme.example.test/", "https://acme.example.test/forms/a/f1"));
        assert!(!leave_trav(true, true, "https://acme.example.test/forms/a/f1", "https://acme.example.test/forms/a/f1"));
    }

    #[test]
    fn leave_trap_cycles_both_ways_and_wraps_at_the_edges() {
        assert_eq!(leave_trap(0, 2, false), 1);
        assert_eq!(leave_trap(1, 2, false), 0);
        assert_eq!(leave_trap(0, 2, true), 1);
        assert_eq!(leave_trap(1, 2, true), 0);
        assert_eq!(leave_trap(0, 1, false), 0);
        assert_eq!(leave_trap(0, 1, true), 0);
        assert_eq!(leave_trap(0, 0, false), 0);
        assert_eq!(leave_trap(0, 0, true), 0);
        assert_eq!(leave_trap(9, 2, false), 0);
        assert_eq!(leave_trap(9, 2, true), 1);
        assert_eq!(guard_focus_script("frm-leave-keep"), "document.getElementById(\"frm-leave-keep\")?.focus();");
        assert_eq!(guard_focus_script("frm-brief"), "document.getElementById(\"frm-brief\")?.focus();");
        assert_eq!(
            guard_keep_focus_script("frm-name"),
            "(document.getElementById(\"frm-name\")||document.getElementById(\"frm-load-error\")||document.getElementById(\"frm-loading\"))?.focus();"
        );
    }

    #[test]
    fn leave_guard_scripts_cover_pop_click_and_traverse() {
        let install = guard_install_script();
        assert!(install.contains("addEventListener('popstate'"));
        assert!(install.contains("addEventListener('click'"));
        assert!(install.contains("addEventListener('navigate'"));
        assert!(install.contains("__erpxFormsLeaveDestination"));
        assert!(install.contains("__erpxFormsSource"));
        assert!(install.contains("closest('a')"));
        assert_eq!(guard_keep_script(), "delete window.__erpxFormsLeaveDestination;");
        assert_eq!(
            guard_go_script("https://acme.example.test/next"),
            "window.__erpxFormsDirty=false;delete window.__erpxFormsLeaveDestination;location.assign(\"https://acme.example.test/next\");"
        );
        let remove = guard_remove_script();
        assert!(remove.contains("removeEventListener('popstate'"));
        assert!(remove.contains("removeEventListener('click'"));
        assert!(remove.contains("__erpxFormsLeaveDestination"));
        assert!(install.contains("(a.getAttribute('href')||'').startsWith('#')"));
        assert_eq!(
            leave_text(),
            "Your newer details have not been submitted. A request with an uncertain result keeps its original body and key while this form stays open."
        );
    }

    use std::any::Any;
    use std::collections::{HashMap, VecDeque};
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{
        AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId, VirtualDom,
    };
    use dioxus::html::geometry::{ClientPoint, ElementPoint, PagePoint, ScreenPoint};
    use dioxus::html::input_data::{MouseButton, MouseButtonSet};
    use dioxus::html::{
        AnimationData, BeforeInputData, CancelData, ClipboardData, CompositionData, DragData,
        FileData, FocusData, FormData, FormValue, HasFileData, HasFormData, HasMouseData,
        HtmlEventConverter, ImageData, InteractionElementOffset, InteractionLocation,
        Code, HasKeyboardData, Key, KeyboardData, Location, MediaData, Modifiers,
        ModifiersInteraction, MountedData, MouseData, NamedKey,
        PlatformEventData, PointerData, PointerInteraction, ResizeData, ScrollData,
        SelectionData, ToggleData, TouchData, TransitionData, VisibleData, WheelData,
        set_event_converter,
    };
    use dioxus::prelude::*;
    use erpx_client::wire::valid_command_key;

    use erpx_client::{Transport, TransportResponse};

    use super::{PublicForm, PublicFormRouteFromQuery};
    use crate::port::FormPort;

    #[derive(Clone, Debug)]
    struct Sent {
        slug: String,
        form: String,
        version: i64,
        body: Submission,
        key: String,
    }

    struct Fake {
        loads: Mutex<VecDeque<Result<Presentation, FormError>>>,
        sends: Mutex<VecDeque<Result<Receipt, FormError>>>,
        sent: Mutex<Vec<Sent>>,
        load_count: Mutex<u64>,
    }

    impl Fake {
        fn new(
            loads: Vec<Result<Presentation, FormError>>,
            sends: Vec<Result<Receipt, FormError>>,
        ) -> Arc<Self> {
            Arc::new(Self {
                loads: Mutex::new(loads.into()),
                sends: Mutex::new(sends.into()),
                sent: Mutex::new(Vec::new()),
                load_count: Mutex::new(0),
            })
        }

        fn sent(&self) -> Vec<Sent> {
            self.sent.lock().unwrap().clone()
        }
    }

    impl FormPort for Fake {
        fn load(&self, _config: &Config) -> Result<Presentation, FormError> {
            *self.load_count.lock().unwrap() += 1;
            self.loads
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err(FormError::Unavailable("no load queued.".into())))
        }

        fn submit(
            &self,
            config: &Config,
            form_version: i64,
            submission: &Submission,
            key: &str,
        ) -> Result<Receipt, FormError> {
            self.sent.lock().unwrap().push(Sent {
                slug: config.holding_slug.clone(),
                form: config.form_id.clone(),
                version: form_version,
                body: submission.clone(),
                key: key.to_owned(),
            });
            self.sends
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err(FormError::Unavailable("no send queued.".into())))
        }
    }

    #[derive(Clone)]
    struct Port(Arc<dyn FormPort>);

    impl PartialEq for Port {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct FormProps {
        port: Port,
        config: Config,
    }

    fn root(props: FormProps) -> Element {
        PublicForm(props.port.0, props.config)
    }

    #[derive(Clone)]
    struct SwitchProps {
        port: Port,
        config: Config,
        slot: Rc<Mutex<Option<Signal<Config>>>>,
    }

    impl PartialEq for SwitchProps {
        fn eq(&self, other: &Self) -> bool {
            self.port == other.port && self.config == other.config
        }
    }

    #[allow(non_snake_case)]
    fn switch_root(props: SwitchProps) -> Element {
        let config = use_signal(|| props.config.clone());
        *props.slot.lock().unwrap() = Some(config);
        PublicForm(props.port.0.clone(), config.read().clone())
    }

    #[derive(Clone)]
    struct PortProps {
        port: Port,
        config: Config,
        slot: Rc<Mutex<Option<Signal<Port>>>>,
    }

    impl PartialEq for PortProps {
        fn eq(&self, other: &Self) -> bool {
            self.port == other.port && self.config == other.config
        }
    }

    #[allow(non_snake_case)]
    fn port_root(props: PortProps) -> Element {
        let live = use_signal(|| props.port.clone());
        *props.slot.lock().unwrap() = Some(live);
        let current = live.read().clone();
        PublicForm(current.0, props.config.clone())
    }

    #[derive(Clone)]
    struct LeaveProps {
        presentation: Presentation,
        config: Config,
        dest: Option<String>,
        hits: Arc<Mutex<Vec<String>>>,
    }

    impl PartialEq for LeaveProps {
        fn eq(&self, other: &Self) -> bool {
            self.presentation == other.presentation
                && self.config == other.config
                && self.dest == other.dest
        }
    }

    #[allow(non_snake_case)]
    fn leave_root(props: LeaveProps) -> Element {
        let name = use_signal(String::new);
        let detail = use_signal(String::new);
        let brief = use_signal(String::new);
        let consent = use_signal(|| false);
        let edits = use_signal(|| 0u64);
        let local = use_signal(|| None::<(Option<Field>, FormError)>);
        let leave_focus = use_signal(|| 0usize);
        let last_focus = use_signal(|| "frm-name");
        let keep_hits = props.hits.clone();
        let leave_hits = props.hits.clone();
        super::form_element(
            &props.presentation,
            &props.config,
            &View::Ready,
            None,
            false,
            String::new(),
            String::new(),
            String::new(),
            false,
            Callback::new(move |_: ()| {}),
            Callback::new(move |_: ()| {}),
            Callback::new(move |_: ()| {}),
            Callback::new(move |_: ()| {}),
            Callback::new(move |_: ()| {}),
            name,
            detail,
            brief,
            consent,
            edits,
            local,
            props.dest.clone(),
            Callback::new(move |_: ()| keep_hits.lock().unwrap().push("keep".to_owned())),
            Callback::new(move |_: ()| leave_hits.lock().unwrap().push("leave".to_owned())),
            leave_focus,
            last_focus,
        )
    }

    #[derive(Clone)]
    struct DialogProps {
        dest: Option<String>,
        hits: Arc<Mutex<Vec<String>>>,
    }

    impl PartialEq for DialogProps {
        fn eq(&self, other: &Self) -> bool {
            self.dest == other.dest
        }
    }

    fn dialog_root(props: DialogProps) -> Element {
        let leave_focus = use_signal(|| 0usize);
        let keep_hits = props.hits.clone();
        let leave_hits = props.hits.clone();
        super::leave_dialog(
            props.dest.clone(),
            Callback::new(move |_: ()| keep_hits.lock().unwrap().push("keep".to_owned())),
            Callback::new(move |_: ()| leave_hits.lock().unwrap().push("leave".to_owned())),
            leave_focus,
        )
    }

    #[derive(Clone)]
    struct QCall {
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: String,
    }

    struct QInner {
        calls: Mutex<Vec<QCall>>,
        replies: Mutex<VecDeque<(u16, String)>>,
    }

    #[derive(Clone)]
    struct QRec {
        inner: Arc<QInner>,
    }

    impl PartialEq for QRec {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.inner, &other.inner)
        }
    }

    impl QRec {
        fn new(replies: Vec<(u16, String)>) -> Self {
            Self {
                inner: Arc::new(QInner {
                    calls: Mutex::new(Vec::new()),
                    replies: Mutex::new(replies.into_iter().collect()),
                }),
            }
        }

        fn calls(&self) -> Vec<QCall> {
            self.inner.calls.lock().unwrap().clone()
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.inner.calls.lock().unwrap().push(QCall {
                method: method.to_owned(),
                url: url.to_owned(),
                headers: headers.to_owned(),
                body: body.to_owned(),
            });
            self.inner
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .map(|(status, reply)| TransportResponse { status, body: reply })
                .ok_or_else(|| "no scripted reply".to_owned())
        }
    }

    impl Transport for QRec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, body)
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, body)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct QProps {
        rec: QRec,
        host: String,
        slug: String,
        form: String,
        query: Option<String>,
        origin: Option<String>,
    }

    #[allow(non_snake_case)]
    fn qroot(props: QProps) -> Element {
        PublicFormRouteFromQuery(
            props.rec,
            Some(props.host),
            "https://acme.example.test".to_owned(),
            props.slug,
            props.form,
            props.origin,
            props.query,
        )
    }

    struct El {
        tag: String,
        text: String,
        attrs: Vec<(String, String)>,
        kids: Vec<usize>,
        parent: Option<usize>,
    }

    impl El {
        fn blank(tag: &str) -> Self {
            Self {
                tag: tag.to_owned(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }
        }
    }

    struct Tree {
        els: Vec<El>,
        by_id: HashMap<usize, usize>,
        stack: Vec<usize>,
    }

    impl Tree {
        fn new() -> Self {
            Self {
                els: vec![El::blank("#root")],
                by_id: HashMap::from([(0, 0)]),
                stack: Vec::new(),
            }
        }

        fn top(&self) -> usize {
            *self.stack.last().expect("mutation stack")
        }

        fn detach(&mut self, idx: usize) {
            if let Some(parent) = self.els[idx].parent.take() {
                self.els[parent].kids.retain(|kid| *kid != idx);
            }
        }

        fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
            for (offset, item) in items.iter().enumerate() {
                self.detach(*item);
                self.els[*item].parent = Some(parent);
                self.els[parent].kids.insert(at + offset, *item);
            }
        }

        fn clone_sub(&mut self, idx: usize) -> usize {
            let src = &self.els[idx];
            let copy = El {
                tag: src.tag.clone(),
                text: src.text.clone(),
                attrs: src.attrs.clone(),
                kids: Vec::new(),
                parent: None,
            };
            let at = self.els.len();
            self.els.push(copy);
            let kids = self.els[idx].kids.clone();
            for kid in kids {
                let kid_copy = self.clone_sub(kid);
                self.els[kid_copy].parent = Some(at);
                self.els[at].kids.push(kid_copy);
            }
            at
        }

        fn apply(&mut self, mutations: Mutations) {
            for edit in mutations.edits {
                match edit {
                    Mutation::PushId { id } => {
                        let node = self.by_id[&id.raw()];
                        self.stack.push(node);
                    }
                    Mutation::SetId { id } => {
                        let node = self.top();
                        self.by_id.insert(id.raw(), node);
                    }
                    Mutation::Child { index } => {
                        let parent = self.top();
                        let kid = self.els[parent].kids[index];
                        *self.stack.last_mut().expect("mutation stack") = kid;
                    }
                    Mutation::Pop => {
                        self.stack.pop();
                    }
                    Mutation::CreateElement { tag, .. } => {
                        let at = self.els.len();
                        self.els.push(El::blank(&tag));
                        self.stack.push(at);
                    }
                    Mutation::CreateText { value } => {
                        let at = self.els.len();
                        let mut el = El::blank("");
                        el.text = value;
                        self.els.push(el);
                        self.stack.push(at);
                    }
                    Mutation::Clone => {
                        let node = self.top();
                        let copy = self.clone_sub(node);
                        *self.stack.last_mut().expect("mutation stack") = copy;
                    }
                    Mutation::AppendChildren { m } => {
                        let parent_at = self.stack.len() - m - 1;
                        let parent = self.stack[parent_at];
                        let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                        let at = self.els[parent].kids.len();
                        self.insert(parent, at, &items);
                    }
                    Mutation::ReplaceWith { m } => {
                        let target_at = self.stack.len() - m - 1;
                        let target = self.stack[target_at];
                        let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                        self.stack.pop();
                        if let Some(parent) = self.els[target].parent {
                            let at = self
                                .els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == target)
                                .expect("replace target");
                            self.detach(target);
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::InsertAfter { m } => {
                        let anchor_at = self.stack.len() - m - 1;
                        let anchor = self.stack[anchor_at];
                        let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                        if let Some(parent) = self.els[anchor].parent {
                            let at = self
                                .els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == anchor)
                                .expect("insert anchor")
                                + 1;
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::InsertBefore { m } => {
                        let anchor_at = self.stack.len() - m - 1;
                        let anchor = self.stack[anchor_at];
                        let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                        if let Some(parent) = self.els[anchor].parent {
                            let at = self
                                .els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == anchor)
                                .expect("insert anchor");
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::SetAttribute { name, value, .. } => {
                        let node = self.top();
                        let text = match value {
                            AttributeValue::Text(found) => Some(found),
                            AttributeValue::Int(found) => Some(found.to_string()),
                            AttributeValue::Float(found) => Some(found.to_string()),
                            AttributeValue::Bool(found) => Some(found.to_string()),
                            AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                        };
                        self.els[node].attrs.retain(|(key, _)| *key != name);
                        if let Some(text) = text {
                            self.els[node].attrs.push((name, text));
                        }
                    }
                    Mutation::SetText { value } => {
                        let node = self.top();
                        self.els[node].text = value;
                        let kids = std::mem::take(&mut self.els[node].kids);
                        for kid in kids {
                            self.els[kid].parent = None;
                        }
                    }
                    Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                    Mutation::Remove => {
                        if let Some(node) = self.stack.pop() {
                            self.detach(node);
                        }
                    }
                }
            }
        }

        fn text_of(&self, idx: usize) -> String {
            let mut out = self.els[idx].text.clone();
            for kid in self.els[idx].kids.clone() {
                out.push_str(&self.text_of(kid));
            }
            out
        }

        fn attr(&self, idx: usize, name: &str) -> Option<&str> {
            self.els[idx]
                .attrs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        }

        fn id_of(&self, idx: usize) -> Option<ElementId> {
            self.by_id
                .iter()
                .find(|(_, node)| **node == idx)
                .map(|(raw, _)| ElementId::from_raw(*raw))
        }

        fn live(&self) -> Vec<usize> {
            fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
                out.push(idx);
                for kid in tree.els[idx].kids.clone() {
                    walk(tree, kid, out);
                }
            }
            let mut out = Vec::new();
            walk(self, 0, &mut out);
            out
        }

        fn field(&self, id: &str) -> usize {
            self.live()
                .into_iter()
                .find(|idx| self.attr(*idx, "id") == Some(id))
                .expect("field not found")
        }

        fn button(&self, needle: &str) -> usize {
            self.live()
                .into_iter()
                .find(|idx| {
                    self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle)
                })
                .expect("button not found")
        }

        fn form(&self) -> usize {
            self.live()
                .into_iter()
                .find(|idx| self.els[*idx].tag == "form")
                .expect("form not found")
        }
    }

    struct ClickData;

    impl InteractionLocation for ClickData {
        fn client_coordinates(&self) -> ClientPoint {
            ClientPoint::new(0.0, 0.0)
        }

        fn screen_coordinates(&self) -> ScreenPoint {
            ScreenPoint::new(0.0, 0.0)
        }

        fn page_coordinates(&self) -> PagePoint {
            PagePoint::new(0.0, 0.0)
        }
    }

    impl InteractionElementOffset for ClickData {
        fn element_coordinates(&self) -> ElementPoint {
            ElementPoint::new(0.0, 0.0)
        }
    }

    impl ModifiersInteraction for ClickData {
        fn modifiers(&self) -> Modifiers {
            Modifiers::empty()
        }
    }

    impl PointerInteraction for ClickData {
        fn trigger_button(&self) -> Option<MouseButton> {
            Some(MouseButton::Primary)
        }

        fn held_buttons(&self) -> MouseButtonSet {
            MouseButtonSet::new()
        }
    }

    impl HasMouseData for ClickData {
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    struct KeyData {
        key: Key,
        code: Code,
        shift: bool,
    }

    impl ModifiersInteraction for KeyData {
        fn modifiers(&self) -> Modifiers {
            if self.shift {
                Modifiers::SHIFT
            } else {
                Modifiers::empty()
            }
        }
    }

    impl HasKeyboardData for KeyData {
        fn key(&self) -> Key {
            self.key.clone()
        }

        fn code(&self) -> Code {
            self.code
        }

        fn location(&self) -> Location {
            Location::Standard
        }

        fn is_auto_repeating(&self) -> bool {
            false
        }

        fn is_composing(&self) -> bool {
            false
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    struct Text {
        value: String,
    }

    impl HasFileData for Text {
        fn files(&self) -> Vec<FileData> {
            Vec::new()
        }
    }

    impl HasFormData for Text {
        fn value(&self) -> String {
            self.value.clone()
        }

        fn valid(&self) -> bool {
            true
        }

        fn values(&self) -> Vec<(String, FormValue)> {
            vec![("value".to_owned(), FormValue::Text(self.value.clone()))]
        }

        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    struct Conv;

    impl HtmlEventConverter for Conv {
        fn convert_animation_data(&self, _event: &PlatformEventData) -> AnimationData {
            panic!("unsupported test event conversion")
        }

        fn convert_before_input_data(&self, _event: &PlatformEventData) -> BeforeInputData {
            panic!("unsupported test event conversion")
        }

        fn convert_cancel_data(&self, _event: &PlatformEventData) -> CancelData {
            panic!("unsupported test event conversion")
        }

        fn convert_clipboard_data(&self, _event: &PlatformEventData) -> ClipboardData {
            panic!("unsupported test event conversion")
        }

        fn convert_composition_data(&self, _event: &PlatformEventData) -> CompositionData {
            panic!("unsupported test event conversion")
        }

        fn convert_drag_data(&self, _event: &PlatformEventData) -> DragData {
            panic!("unsupported test event conversion")
        }

        fn convert_focus_data(&self, _event: &PlatformEventData) -> FocusData {
            panic!("unsupported test event conversion")
        }

        fn convert_form_data(&self, event: &PlatformEventData) -> FormData {
            let data = event.downcast::<Text>().expect("test text events carry text");
            FormData::new(Text {
                value: data.value.clone(),
            })
        }

        fn convert_image_data(&self, _event: &PlatformEventData) -> ImageData {
            panic!("unsupported test event conversion")
        }

        fn convert_keyboard_data(&self, event: &PlatformEventData) -> KeyboardData {
            let data = event
                .downcast::<KeyData>()
                .expect("test key events carry key data");
            KeyboardData::new(KeyData {
                key: data.key.clone(),
                code: data.code,
                shift: data.shift,
            })
        }

        fn convert_media_data(&self, _event: &PlatformEventData) -> MediaData {
            panic!("unsupported test event conversion")
        }

        fn convert_mounted_data(&self, _event: &PlatformEventData) -> MountedData {
            panic!("unsupported test event conversion")
        }

        fn convert_mouse_data(&self, event: &PlatformEventData) -> MouseData {
            event
                .downcast::<MouseData>()
                .expect("test clicks carry mouse data");
            MouseData::new(ClickData)
        }

        fn convert_pointer_data(&self, _event: &PlatformEventData) -> PointerData {
            panic!("unsupported test event conversion")
        }

        fn convert_resize_data(&self, _event: &PlatformEventData) -> ResizeData {
            panic!("unsupported test event conversion")
        }

        fn convert_scroll_data(&self, _event: &PlatformEventData) -> ScrollData {
            panic!("unsupported test event conversion")
        }

        fn convert_selection_data(&self, _event: &PlatformEventData) -> SelectionData {
            panic!("unsupported test event conversion")
        }

        fn convert_toggle_data(&self, _event: &PlatformEventData) -> ToggleData {
            panic!("unsupported test event conversion")
        }

        fn convert_touch_data(&self, _event: &PlatformEventData) -> TouchData {
            panic!("unsupported test event conversion")
        }

        fn convert_transition_data(&self, _event: &PlatformEventData) -> TransitionData {
            panic!("unsupported test event conversion")
        }

        fn convert_visible_data(&self, _event: &PlatformEventData) -> VisibleData {
            panic!("unsupported test event conversion")
        }

        fn convert_wheel_data(&self, _event: &PlatformEventData) -> WheelData {
            panic!("unsupported test event conversion")
        }
    }

    fn install_converter() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| set_event_converter(Box::new(Conv)));
    }

    struct Live {
        dom: VirtualDom,
        tree: Tree,
        texts: Vec<String>,
        slot: Option<Rc<Mutex<Option<Signal<Config>>>>>,
        port_slot: Option<Rc<Mutex<Option<Signal<Port>>>>>,
    }

    impl Live {
        fn start(fake: Arc<Fake>) -> Self {
            Self::start_cfg(fake, form_config())
        }

        fn start_cfg(fake: Arc<Fake>, config: Config) -> Self {
            install_converter();
            let port: Arc<dyn FormPort> = fake;
            let mut live = Self {
                dom: VirtualDom::new_with_props(
                    root,
                    FormProps {
                        port: Port(port),
                        config,
                    },
                ),
                tree: Tree::new(),
                texts: Vec::new(),
                slot: None,
                port_slot: None,
            };
            let mutations = live.dom.rebuild_to_vec();
            live.collect(&mutations);
            live.tree.apply(mutations);
            live.settle();
            live
        }

        fn start_switch(fake: Arc<Fake>, config: Config) -> Self {
            install_converter();
            let port: Arc<dyn FormPort> = fake;
            let slot: Rc<Mutex<Option<Signal<Config>>>> = Rc::new(Mutex::new(None));
            let mut live = Self {
                dom: VirtualDom::new_with_props(
                    switch_root,
                    SwitchProps {
                        port: Port(port),
                        config,
                        slot: slot.clone(),
                    },
                ),
                tree: Tree::new(),
                texts: Vec::new(),
                slot: Some(slot),
                port_slot: None,
            };
            let mutations = live.dom.rebuild_to_vec();
            live.collect(&mutations);
            live.tree.apply(mutations);
            live.settle();
            live
        }

        fn start_leave(hits: Arc<Mutex<Vec<String>>>, dest: Option<String>) -> Self {
            install_converter();
            let mut live = Self {
                dom: VirtualDom::new_with_props(
                    leave_root,
                    LeaveProps {
                        presentation: ready(),
                        config: form_config(),
                        dest,
                        hits,
                    },
                ),
                tree: Tree::new(),
                texts: Vec::new(),
                slot: None,
                port_slot: None,
            };
            let mutations = live.dom.rebuild_to_vec();
            live.collect(&mutations);
            live.tree.apply(mutations);
            live.settle();
            live
        }

        fn start_dialog(hits: Arc<Mutex<Vec<String>>>, dest: Option<String>) -> Self {
            install_converter();
            let mut live = Self {
                dom: VirtualDom::new_with_props(
                    dialog_root,
                    DialogProps { dest, hits },
                ),
                tree: Tree::new(),
                texts: Vec::new(),
                slot: None,
                port_slot: None,
            };
            let mutations = live.dom.rebuild_to_vec();
            live.collect(&mutations);
            live.tree.apply(mutations);
            live.settle();
            live
        }

        fn start_query(rec: QRec, host: &str, slug: &str, form: &str, query: Option<&str>) -> Self {
            Self::start_query_origin(
                rec,
                host,
                slug,
                form,
                query,
                Some("https://acme.example.test"),
            )
        }

        fn start_query_origin(
            rec: QRec,
            host: &str,
            slug: &str,
            form: &str,
            query: Option<&str>,
            origin: Option<&str>,
        ) -> Self {
            install_converter();
            let mut live = Self {
                dom: VirtualDom::new_with_props(
                    qroot,
                    QProps {
                        rec,
                        host: host.to_owned(),
                        slug: slug.to_owned(),
                        form: form.to_owned(),
                        query: query.map(ToOwned::to_owned),
                        origin: origin.map(ToOwned::to_owned),
                    },
                ),
                tree: Tree::new(),
                texts: Vec::new(),
                slot: None,
                port_slot: None,
            };
            let mutations = live.dom.rebuild_to_vec();
            live.collect(&mutations);
            live.tree.apply(mutations);
            live.settle();
            live
        }

        fn start_port_swap(fake: Arc<Fake>, config: Config) -> Self {
            install_converter();
            let port: Arc<dyn FormPort> = fake;
            let slot: Rc<Mutex<Option<Signal<Port>>>> = Rc::new(Mutex::new(None));
            let mut live = Self {
                dom: VirtualDom::new_with_props(
                    port_root,
                    PortProps {
                        port: Port(port),
                        config,
                        slot: slot.clone(),
                    },
                ),
                tree: Tree::new(),
                texts: Vec::new(),
                slot: None,
                port_slot: Some(slot),
            };
            let mutations = live.dom.rebuild_to_vec();
            live.collect(&mutations);
            live.tree.apply(mutations);
            live.settle();
            live
        }

        fn swap_port_to(&mut self, port: Port) {
            let mut signal = self
                .port_slot
                .as_ref()
                .expect("port slot")
                .lock()
                .unwrap()
                .expect("port signal");
            signal.set(port);
            self.settle();
        }

        fn switch_to(&mut self, config: Config) {
            let mut signal = self
                .slot
                .as_ref()
                .expect("switch slot")
                .lock()
                .unwrap()
                .expect("switch signal");
            signal.set(config);
            self.settle();
        }

        fn showing(&self, needle: &str) -> bool {
            self.tree
                .live()
                .into_iter()
                .any(|idx| self.tree.text_of(idx).contains(needle))
        }

        fn collect(&mut self, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        self.texts.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => self.texts.push(value.clone()),
                    _ => {}
                }
            }
        }

        fn settle(&mut self) {
            let mut empty = 0;
            for _ in 0..128 {
                self.dom.process_events();
                let mutations = self.dom.render_immediate_to_vec();
                let done = mutations.edits.is_empty();
                self.collect(&mutations);
                self.tree.apply(mutations);
                if done {
                    empty += 1;
                    if empty >= 3 {
                        break;
                    }
                } else {
                    empty = 0;
                }
            }
        }

        fn send(&mut self, name: &str, data: Box<dyn Any>, idx: usize) {
            let id = self.tree.id_of(idx).expect("element id");
            let event = Event::new(
                Rc::new(PlatformEventData::new(data)) as Rc<dyn Any>,
                true,
            );
            self.dom
                .runtime()
                .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
            self.settle();
        }

        fn type_in(&mut self, field: &str, value: &str) {
            let idx = self.tree.field(field);
            self.send(
                "input",
                Box::new(Text {
                    value: value.to_owned(),
                }),
                idx,
            );
        }

        fn click_field(&mut self, field: &str) {
            let idx = self.tree.field(field);
            self.send("click", Box::new(MouseData::new(ClickData)), idx);
        }

        fn click_button(&mut self, needle: &str) {
            let idx = self.tree.button(needle);
            self.send("click", Box::new(MouseData::new(ClickData)), idx);
        }

        fn key_on_button(&mut self, needle: &str, key: Key, code: Code) {
            self.key_on_button_shift(needle, key, code, false);
        }

        fn key_on_button_shift(&mut self, needle: &str, key: Key, code: Code, shift: bool) {
            let idx = self.tree.button(needle);
            self.send(
                "keydown",
                Box::new(KeyData { key, code, shift }),
                idx,
            );
        }

        fn dialog_attr(&self, name: &str) -> Option<String> {
            self.tree
                .live()
                .into_iter()
                .find(|idx| self.tree.attr(*idx, "role") == Some("dialog"))
                .and_then(|idx| self.tree.attr(idx, name).map(ToOwned::to_owned))
        }

        fn button_attr(&self, needle: &str, name: &str) -> Option<String> {
            let idx = self.tree.button(needle);
            self.tree.attr(idx, name).map(ToOwned::to_owned)
        }

        fn img_attr(&self, name: &str) -> Option<String> {
            self.tree
                .live()
                .into_iter()
                .find(|idx| self.tree.els[*idx].tag == "img")
                .and_then(|idx| self.tree.attr(idx, name).map(ToOwned::to_owned))
        }

        fn submit(&mut self) {
            let idx = self.tree.form();
            self.send(
                "submit",
                Box::new(Text {
                    value: String::new(),
                }),
                idx,
            );
        }

        fn has(&self, needle: &str) -> bool {
            self.texts.iter().any(|text| text.contains(needle))
        }

        fn attr(&self, field: &str, name: &str) -> Option<String> {
            let idx = self.tree.field(field);
            self.tree.attr(idx, name).map(ToOwned::to_owned)
        }
    }

    fn live(fake: Arc<Fake>) -> Live {
        Live::start(fake)
    }

    fn fill(live: &mut Live) {
        live.type_in("frm-name", "  Ada Lovelace  ");
        live.type_in("frm-detail", "ada@example.invalid");
        live.type_in("frm-brief", "Please help with delivery");
    }

    fn ready() -> Presentation {
        presentation(Some("Approved hi"), Some("Approved sum"), true)
    }

    #[test]
    fn live_send_records_and_thanks() {
        let fake = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let mut live = live(fake.clone());
        assert!(live.has("Send request"), "{:?}", live.texts);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].version, 2);
        assert_eq!(sent[0].body.contact_name, "Ada Lovelace");
        assert_eq!(sent[0].body.contact_detail, "ada@example.invalid");
        assert_eq!(sent[0].body.brief, "Please help with delivery");
        assert!(sent[0].body.consent);
        assert_eq!(sent[0].body.source, "Direct web form");
        assert_eq!(sent[0].body.campaign_id, None);
        assert!(valid_command_key(&sent[0].key), "{}", sent[0].key);
        assert!(live.has("Thank you"), "{:?}", live.texts);
        assert!(live.has("Your message is awaiting review."), "{:?}", live.texts);
        assert!(live.has("lead-1"), "{:?}", live.texts);
    }

    #[test]
    fn live_send_another_resets_and_sends_a_fresh_request() {
        let second = Receipt {
            id: "lead-2".into(),
            status: "pending".into(),
        };
        let fake = Fake::new(
            vec![Ok(ready()), Ok(ready())],
            vec![Ok(receipt()), Ok(second)],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.has("Thank you"), "{:?}", live.texts);
        assert!(
            live.has("Send another request"),
            "{:?}",
            live.texts
        );
        live.click_button("Send another request");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        assert_eq!(live.attr("frm-name", "value").as_deref(), Some(""));
        assert_eq!(live.attr("frm-detail", "value").as_deref(), Some(""));
        assert_eq!(live.attr("frm-brief", "value").as_deref(), Some(""));
        fill(&mut live);
        live.type_in("frm-brief", "Weekend room inquiry");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(
            live.has("Agree to be contacted about this request."),
            "{:?}",
            live.texts
        );
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].slug, "acme");
        assert_eq!(sent[1].form, "form-1");
        assert_eq!(sent[1].version, 2);
        assert_eq!(sent[1].body.brief, "Weekend room inquiry");
        assert!(sent[1].body.consent);
        assert!(valid_command_key(&sent[1].key), "{}", sent[1].key);
        assert_ne!(sent[1].key, sent[0].key);
        assert!(live.has("Thank you"), "{:?}", live.texts);
        assert!(live.has("lead-2"), "{:?}", live.texts);
    }

    #[test]
    fn live_port_swap_clears_prior_success_and_refetches_without_resubmitting() {
        let first = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let second = Fake::new(
            vec![Ok(ready())],
            vec![Ok(Receipt {
                id: "lead-2".into(),
                status: "pending".into(),
            })],
        );
        let mut live = Live::start_port_swap(first.clone(), form_config());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert!(live.has("Thank you"), "{:?}", live.texts);
        assert!(live.has("lead-1"), "{:?}", live.texts);
        assert_eq!(first.sent().len(), 1);
        assert_eq!(*first.load_count.lock().unwrap(), 1);
        let first_key = first.sent()[0].key.clone();
        let second_port: Arc<dyn FormPort> = second.clone();
        live.swap_port_to(Port(second_port));
        assert!(!live.showing("Thank you"), "{:?}", live.texts);
        assert!(!live.showing("lead-1"), "{:?}", live.texts);
        assert!(live.has("Send request"), "{:?}", live.texts);
        assert_eq!(live.attr("frm-name", "value").as_deref(), Some("  Ada Lovelace  "));
        assert_eq!(*second.load_count.lock().unwrap(), 1);
        assert_eq!(*first.load_count.lock().unwrap(), 1);
        assert!(second.sent().is_empty(), "{:?}", second.sent());
        live.submit();
        let sent = second.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].slug, "acme");
        assert_eq!(sent[0].form, "form-1");
        assert_eq!(sent[0].version, 2);
        assert!(sent[0].body.consent);
        assert!(valid_command_key(&sent[0].key), "{}", sent[0].key);
        assert_ne!(sent[0].key, first_key);
        assert!(live.has("Thank you"), "{:?}", live.texts);
        assert!(live.has("lead-2"), "{:?}", live.texts);
    }

    #[test]
    fn live_port_swap_restores_uncertain_attempt_for_exact_replay() {
        let first = Fake::new(
            vec![Ok(ready())],
            vec![Err(FormError::Unavailable(
                "Form service is unavailable.".into(),
            ))],
        );
        let second = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let mut live = Live::start_port_swap(first.clone(), form_config());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = first.sent();
        assert_eq!(sent.len(), 1);
        assert!(live.has("Retry submitted request"), "{:?}", live.texts);
        let first_key = sent[0].key.clone();
        let second_port: Arc<dyn FormPort> = second.clone();
        live.swap_port_to(Port(second_port));
        assert!(second.sent().is_empty(), "{:?}", second.sent());
        assert_eq!(*second.load_count.lock().unwrap(), 1);
        assert!(
            live.has("The connection changed before this request's result was confirmed."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Retry submitted request"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("Please help with delivery")
        );
        live.submit();
        let sent = second.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].slug, "acme");
        assert_eq!(sent[0].form, "form-1");
        assert_eq!(sent[0].key, first_key);
        assert_eq!(sent[0].body, first.sent()[0].body);
        assert_eq!(sent[0].version, first.sent()[0].version);
        assert!(live.has("Thank you"), "{:?}", live.texts);
        assert!(live.has("lead-1"), "{:?}", live.texts);
    }

    #[test]
    fn live_uncertain_altered_version_recovers_only_by_exact_retry() {
        let first = Fake::new(
            vec![Ok(ready())],
            vec![Err(FormError::Unavailable(
                "Form service is unavailable.".into(),
            ))],
        );
        let mut changed = ready();
        changed.version = 3;
        let second = Fake::new(vec![Ok(changed)], vec![Ok(receipt())]);
        let mut live = Live::start_port_swap(first.clone(), form_config());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = first.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].version, 2);
        let first_key = sent[0].key.clone();
        let second_port: Arc<dyn FormPort> = second.clone();
        live.swap_port_to(Port(second_port));
        assert!(second.sent().is_empty(), "{:?}", second.sent());
        assert!(
            live.has("This form has changed since that request was sent, so a new request cannot be sent yet."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Retry submitted request"), "{:?}", live.texts);
        live.submit();
        assert!(second.sent().is_empty(), "{:?}", second.sent());
        assert!(
            live.has("This form has changed since it was sent, and its result is still unconfirmed."),
            "{:?}",
            live.texts
        );
        live.click_button("Retry submitted request");
        let sent = second.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].version, 2);
        assert_eq!(sent[0].key, first_key);
        assert_eq!(sent[0].body, first.sent()[0].body);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_send_needs_consent() {
        let fake = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let mut live = live(fake.clone());
        fill(&mut live);
        live.submit();
        assert!(fake.sent().is_empty());
        assert!(
            live.has("Agree to be contacted about this request."),
            "{:?}",
            live.texts
        );
        assert_eq!(
            live.attr("frm-consent", "aria-invalid").as_deref(),
            Some("true")
        );
        assert_eq!(live.attr("frm-name", "aria-invalid").as_deref(), Some("false"));
    }

    #[test]
    fn live_fields_carry_names_and_validation_error_is_focusable() {
        let fake = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let mut live = live(fake.clone());
        assert_eq!(live.attr("frm-name", "name").as_deref(), Some("name"));
        assert_eq!(live.attr("frm-detail", "name").as_deref(), Some("detail"));
        assert_eq!(live.attr("frm-brief", "name").as_deref(), Some("brief"));
        assert_eq!(
            live.attr("frm-consent", "name").as_deref(),
            Some("consent")
        );
        fill(&mut live);
        live.submit();
        assert!(fake.sent().is_empty());
        assert_eq!(
            live.attr("frm-form-error", "tabindex").as_deref(),
            Some("-1")
        );
        assert_eq!(
            live.attr("frm-consent", "aria-invalid").as_deref(),
            Some("true")
        );
    }

    #[test]
    fn live_failed_and_uncertain_submit_errors_are_focusable_regions() {
        {
            let fake = Fake::new(
                vec![Ok(ready())],
                vec![Err(FormError::Denied("Use the form website.".into()))],
            );
            let mut live = live(fake.clone());
            fill(&mut live);
            live.click_field("frm-consent");
            live.submit();
            assert!(live.has("Use the form website."), "{:?}", live.texts);
            assert_eq!(
                live.attr("frm-submit-error", "tabindex").as_deref(),
                Some("-1")
            );
        }
        {
            let fake = Fake::new(
                vec![Ok(ready())],
                vec![Err(FormError::Unavailable(
                    "Form service is unavailable.".into(),
                ))],
            );
            let mut live = live(fake.clone());
            fill(&mut live);
            live.click_field("frm-consent");
            live.submit();
            assert!(
                live.has("The result is uncertain. Retry sends the exact submitted request."),
                "{:?}",
                live.texts
            );
            assert_eq!(
                live.attr("frm-submit-error", "tabindex").as_deref(),
                Some("-1")
            );
        }
    }

    #[test]
    fn live_thanks_heading_is_the_focus_target_after_a_recorded_send() {
        let fake = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert!(live.has("Thank you"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-thanks", "tabindex").as_deref(),
            Some("-1")
        );
    }

    #[test]
    fn live_submit_button_uses_aria_disabled_instead_of_disabled() {
        let fake = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let live = live(fake.clone());
        assert_eq!(
            live.button_attr("Send request", "aria-disabled").as_deref(),
            Some("false")
        );
        assert_eq!(live.button_attr("Send request", "disabled"), None);
    }

    #[test]
    fn live_retry_replays_exact() {
        let fake = Fake::new(
            vec![Ok(ready())],
            vec![
                Err(FormError::Unavailable(
                    "Form service is unavailable.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert!(
            live.has("The result is uncertain. Retry sends the exact submitted request."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Retry submitted request"), "{:?}", live.texts);
        live.type_in("frm-brief", "A different brief");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(
            live.has("Retry the submitted request first. Your newer details are still here."),
            "{:?}",
            live.texts
        );
        live.click_button("Retry submitted request");
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert_eq!(sent[1].body.brief, "Please help with delivery");
        assert!(
            live.has("Your submitted request is awaiting review. Your newer details are still here."),
            "{:?}",
            live.texts
        );
        assert!(!live.has("Thank you"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("A different brief")
        );
    }

    #[test]
    fn live_denied_keeps_details_new_key() {
        let fake = Fake::new(
            vec![Ok(ready())],
            vec![
                Err(FormError::Denied("Use the form website.".into())),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert!(live.has("Use the form website."), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        live.type_in("frm-brief", "Please help with pickup");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_ne!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body.brief, "Please help with pickup");
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_conflict_reload_new_version() {
        let mut next = ready();
        next.version = 3;
        let fake = Fake::new(
            vec![Ok(ready()), Ok(next)],
            vec![
                Err(FormError::Conflict(
                    "The approved form changed. Reload before submitting.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert!(
            live.has("The approved form changed. Reload before submitting."),
            "{:?}",
            live.texts
        );
        live.click_button("Reload form");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].version, 2);
        assert_eq!(sent[1].version, 3);
        assert_ne!(sent[1].key, sent[0].key);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_not_ready_submit_reload_recovers_with_new_version() {
        let mut next = ready();
        next.version = 3;
        let fake = Fake::new(
            vec![Ok(ready()), Ok(next)],
            vec![
                Err(FormError::NotReady(
                    "The approved form presentation is currently unavailable.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert!(
            live.has("The approved form presentation is currently unavailable."),
            "{:?}",
            live.texts
        );
        assert!(
            live.has("This form is not ready to receive requests right now. Your details are still here."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Reload form"), "{:?}", live.texts);
        assert!(!live.has("Retry submitted request"), "{:?}", live.texts);
        assert!(!live.has("Send without campaign"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("Please help with delivery")
        );
        live.click_button("Reload form");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].version, 2);
        assert_eq!(sent[1].version, 3);
        assert_ne!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_not_ready_load_retry_then_form() {
        let fake = Fake::new(
            vec![
                Err(FormError::NotReady(
                    "The approved form presentation is currently unavailable.".into(),
                )),
                Ok(ready()),
            ],
            vec![Ok(receipt())],
        );
        let mut live = live(fake.clone());
        assert!(
            live.has("The approved form presentation is currently unavailable."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Try again"), "{:?}", live.texts);
        assert!(!live.has("Send request"), "{:?}", live.texts);
        live.click_button("Try again");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_gone_load_shows_terminal_without_retry() {
        let fake = Fake::new(
            vec![
                Err(FormError::Gone("Form not found.".into())),
                Ok(ready()),
            ],
            vec![Ok(receipt())],
        );
        let live = live(fake.clone());
        assert!(live.has("Form not found."), "{:?}", live.texts);
        assert!(!live.has("Try again"), "{:?}", live.texts);
        assert!(!live.has("Send request"), "{:?}", live.texts);
        assert_eq!(*fake.load_count.lock().unwrap(), 1);
    }

    #[test]
    fn live_denied_load_shows_terminal_without_retry_form_or_submit() {
        let fake = Fake::new(
            vec![
                Err(FormError::Denied("Use the form website.".into())),
                Ok(ready()),
            ],
            vec![Ok(receipt())],
        );
        let live = live(fake.clone());
        assert!(live.has("Use the form website."), "{:?}", live.texts);
        assert!(!live.has("Try again"), "{:?}", live.texts);
        assert!(!live.has("Send request"), "{:?}", live.texts);
        assert!(!live.has("Contact"), "{:?}", live.texts);
        assert!(!live.has("Approved hi"), "{:?}", live.texts);
        assert!(!live.has("Thank you"), "{:?}", live.texts);
        assert_eq!(*fake.load_count.lock().unwrap(), 1);
        assert!(fake.sent().is_empty(), "{:?}", fake.sent());
    }

    #[test]
    fn live_reload_denied_load_after_rejected_write_is_terminal() {
        let fake = Fake::new(
            vec![
                Ok(ready()),
                Err(FormError::Denied("Use the form website.".into())),
            ],
            vec![Err(FormError::Gone("Form not found.".into()))],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert!(live.showing("Reload form"), "{:?}", live.texts);
        live.click_button("Reload form");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        assert!(live.showing("Use the form website."), "{:?}", live.texts);
        assert!(!live.showing("Send request"), "{:?}", live.texts);
        assert!(!live.showing("Try again"), "{:?}", live.texts);
        assert_eq!(fake.sent().len(), 1);
    }

    #[test]
    fn live_presentation_invalid_submit_reload_recovers_with_new_version() {
        let mut next = ready();
        next.version = 3;
        let fake = Fake::new(
            vec![Ok(ready()), Ok(next)],
            vec![
                Err(FormError::PresentationInvalid(
                    "Review the saved form presentation.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert!(
            live.has("Review the saved form presentation."),
            "{:?}",
            live.texts
        );
        assert!(
            live.has("This form is unavailable right now. Your details are still here."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Reload form"), "{:?}", live.texts);
        assert!(!live.has("Retry submitted request"), "{:?}", live.texts);
        assert!(!live.has("Send without campaign"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("Please help with delivery")
        );
        live.click_button("Reload form");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].version, 2);
        assert_eq!(sent[1].version, 3);
        assert_ne!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_presentation_invalid_load_retry_then_form() {
        let fake = Fake::new(
            vec![
                Err(FormError::PresentationInvalid(
                    "Review the saved form presentation.".into(),
                )),
                Ok(ready()),
            ],
            vec![Ok(receipt())],
        );
        let mut live = live(fake.clone());
        assert!(
            live.has("Review the saved form presentation."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Try again"), "{:?}", live.texts);
        assert!(!live.has("Send request"), "{:?}", live.texts);
        live.click_button("Try again");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_load_retry_then_form() {
        let fake = Fake::new(
            vec![
                Err(FormError::Unavailable(
                    "Form service is unavailable.".into(),
                )),
                Ok(ready()),
            ],
            vec![Ok(receipt())],
        );
        let mut live = live(fake.clone());
        assert!(live.has("Form service is unavailable."), "{:?}", live.texts);
        assert!(!live.has("Send request"), "{:?}", live.texts);
        live.click_button("Try again");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_read_changed_load_retry_then_form() {
        let fake = Fake::new(
            vec![
                Err(FormError::Conflict(
                    "The approved form presentation changed. Reload the form.".into(),
                )),
                Ok(ready()),
            ],
            vec![Ok(receipt())],
        );
        let mut live = live(fake.clone());
        assert!(
            live.has("The approved form presentation changed. Reload the form."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Try again"), "{:?}", live.texts);
        assert!(!live.has("Send request"), "{:?}", live.texts);
        live.click_button("Try again");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_field_validation_follows_precedence_and_recovers() {
        let fake = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let mut live = live(fake.clone());
        live.type_in("frm-name", "A");
        live.type_in("frm-detail", "ab");
        live.type_in("frm-brief", "ab");
        live.submit();
        assert!(fake.sent().is_empty());
        assert!(
            live.has("Agree to be contacted about this request."),
            "{:?}",
            live.texts
        );
        assert_eq!(
            live.attr("frm-consent", "aria-invalid").as_deref(),
            Some("true")
        );
        assert_eq!(live.attr("frm-name", "aria-invalid").as_deref(), Some("false"));
        live.click_field("frm-consent");
        live.submit();
        assert!(fake.sent().is_empty());
        assert!(
            live.has("Name must be between 2 and 160 characters."),
            "{:?}",
            live.texts
        );
        assert_eq!(live.attr("frm-name", "aria-invalid").as_deref(), Some("true"));
        assert_eq!(
            live.attr("frm-detail", "aria-invalid").as_deref(),
            Some("false")
        );
        assert_eq!(
            live.attr("frm-consent", "aria-invalid").as_deref(),
            Some("false")
        );
        live.type_in("frm-name", "Ada Lovelace");
        live.submit();
        assert!(fake.sent().is_empty());
        assert!(
            live.has("Contact detail must be between 3 and 2000 characters."),
            "{:?}",
            live.texts
        );
        assert_eq!(
            live.attr("frm-detail", "aria-invalid").as_deref(),
            Some("true")
        );
        assert_eq!(live.attr("frm-name", "aria-invalid").as_deref(), Some("false"));
        live.type_in("frm-detail", "ada@example.invalid");
        live.submit();
        assert!(fake.sent().is_empty());
        assert!(
            live.has("Brief must be between 3 and 3000 characters."),
            "{:?}",
            live.texts
        );
        assert_eq!(live.attr("frm-brief", "aria-invalid").as_deref(), Some("true"));
        assert_eq!(
            live.attr("frm-detail", "aria-invalid").as_deref(),
            Some("false")
        );
        live.type_in("frm-brief", "Please help with delivery");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].body.contact_name, "Ada Lovelace");
        assert_eq!(sent[0].body.contact_detail, "ada@example.invalid");
        assert_eq!(sent[0].body.brief, "Please help with delivery");
        assert!(sent[0].body.consent);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_rate_limited_keeps_details_new_key() {
        let fake = Fake::new(
            vec![Ok(ready())],
            vec![
                Err(FormError::RateLimited(
                    "Too many submissions. Try again later.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(
            live.has("Too many submissions. Try again later."),
            "{:?}",
            live.texts
        );
        assert!(
            live.has("Too many submissions. Wait a moment, then try again. Your details are still here."),
            "{:?}",
            live.texts
        );
        assert!(!live.has("Retry submitted request"), "{:?}", live.texts);
        assert!(!live.has("Reload form"), "{:?}", live.texts);
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_ne!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_unknown_campaign_sends_without_campaign() {
        let fake = Fake::new(
            vec![Ok(ready())],
            vec![
                Err(FormError::Campaign(
                    "Campaign ID is unavailable.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let config = form_config().with_campaign_id("camp-gone");
        let mut live = Live::start_cfg(fake.clone(), config);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].body.campaign_id.as_deref(), Some("camp-gone"));
        assert!(
            live.has("Campaign ID is unavailable."),
            "{:?}",
            live.texts
        );
        assert!(
            live.has("This link's campaign is no longer available."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Send without campaign"), "{:?}", live.texts);
        assert!(!live.has("Reload form"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        live.click_button("Send without campaign");
        let sent = fake.sent();
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert_eq!(sent[1].body.campaign_id, None);
        assert_ne!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body.contact_name, "Ada Lovelace");
        assert_eq!(sent[1].body.brief, "Please help with delivery");
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_no_branch_keeps_details_without_reload_loop() {
        let fake = Fake::new(
            vec![Ok(ready())],
            vec![
                Err(FormError::NoBranch(
                    "The form has no active receiving branch.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert!(
            live.has("The form has no active receiving branch."),
            "{:?}",
            live.texts
        );
        assert!(
            live.has("This form is not accepting requests right now."),
            "{:?}",
            live.texts
        );
        assert!(!live.has("Reload form"), "{:?}", live.texts);
        assert!(!live.has("Retry submitted request"), "{:?}", live.texts);
        assert!(!live.has("Send without campaign"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("Please help with delivery")
        );
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_ne!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_gone_submit_reload_recovers_with_new_version() {
        let mut next = ready();
        next.version = 3;
        let fake = Fake::new(
            vec![Ok(ready()), Ok(next)],
            vec![
                Err(FormError::Gone("Form not found.".into())),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert!(live.has("Form not found."), "{:?}", live.texts);
        assert!(
            live.has("This form is no longer available. Your details are still here."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Reload form"), "{:?}", live.texts);
        assert!(!live.has("Retry submitted request"), "{:?}", live.texts);
        assert!(!live.has("Send without campaign"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("Please help with delivery")
        );
        live.click_button("Reload form");
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].version, 2);
        assert_eq!(sent[1].version, 3);
        assert_ne!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_uncertain_resubmit_replays_exact() {
        let fake = Fake::new(
            vec![Ok(ready())],
            vec![
                Err(FormError::Unavailable(
                    "Form service is unavailable.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = live(fake.clone());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert_eq!(sent[1].version, sent[0].version);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_submit_carries_tracking() {
        let fake = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let config = form_config()
            .with_source("spring sale")
            .with_campaign_id("camp-1");
        let mut live = Live::start_cfg(fake.clone(), config);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].body.source, "spring sale");
        assert_eq!(sent[0].body.campaign_id.as_deref(), Some("camp-1"));
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    fn other_config() -> Config {
        Config::new("https://acme.example.test", "acme", "form-2")
            .with_origin("https://acme.example.test")
    }

    fn other_ready() -> Presentation {
        let mut found = presentation(Some("Pickup hi"), None, true);
        found.id = "form-2".into();
        found.name = "Pickup".into();
        found.version = 5;
        found
    }

    #[test]
    fn live_switch_restores_each_forms_draft() {
        let fake = Fake::new(
            vec![Ok(ready()), Ok(other_ready()), Ok(ready()), Ok(other_ready())],
            vec![Ok(receipt())],
        );
        let mut live = Live::start_switch(fake.clone(), form_config());
        fill(&mut live);
        live.click_field("frm-consent");
        live.switch_to(other_config());
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        assert!(live.showing("Pickup"), "{:?}", live.texts);
        assert_eq!(live.attr("frm-name", "value").as_deref(), Some(""));
        assert_ne!(live.attr("frm-consent", "checked").as_deref(), Some("true"));
        live.type_in("frm-brief", "Pickup vans on Friday");
        live.switch_to(form_config());
        assert_eq!(*fake.load_count.lock().unwrap(), 3);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        assert_eq!(
            live.attr("frm-detail", "value").as_deref(),
            Some("ada@example.invalid")
        );
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("Please help with delivery")
        );
        assert_eq!(live.attr("frm-consent", "checked").as_deref(), Some("true"));
        live.submit();
        let sent = fake.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].slug, "acme");
        assert_eq!(sent[0].form, "form-1");
        assert_eq!(sent[0].version, 2);
        assert_eq!(sent[0].body.contact_name, "Ada Lovelace");
        assert!(sent[0].body.consent);
        assert!(live.has("Thank you"), "{:?}", live.texts);
        live.switch_to(other_config());
        assert_eq!(*fake.load_count.lock().unwrap(), 4);
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("Pickup vans on Friday")
        );
        assert_eq!(live.attr("frm-name", "value").as_deref(), Some(""));
    }

    #[test]
    fn live_switch_restores_uncertain_attempt_for_exact_replay() {
        let fake = Fake::new(
            vec![Ok(ready()), Ok(other_ready()), Ok(ready())],
            vec![
                Err(FormError::Unavailable(
                    "Form service is unavailable.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = Live::start_switch(fake.clone(), form_config());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.showing("Retry submitted request"), "{:?}", live.texts);
        live.switch_to(other_config());
        assert_eq!(*fake.load_count.lock().unwrap(), 2);
        assert!(live.showing("Pickup"), "{:?}", live.texts);
        assert!(!live.showing("Retry submitted request"), "{:?}", live.texts);
        assert_eq!(live.attr("frm-name", "value").as_deref(), Some(""));
        live.switch_to(form_config());
        assert_eq!(*fake.load_count.lock().unwrap(), 3);
        assert!(
            live.showing("You returned to this form before its result was confirmed."),
            "{:?}",
            live.texts
        );
        assert!(live.showing("Retry submitted request"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("Ada Lovelace")
        );
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("Please help with delivery")
        );
        live.click_button("Retry submitted request");
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].slug, "acme");
        assert_eq!(sent[1].form, "form-1");
        assert_eq!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert_eq!(sent[1].version, sent[0].version);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_switch_keeps_newer_edits_beside_an_uncertain_attempt() {
        let fake = Fake::new(
            vec![Ok(ready()), Ok(other_ready()), Ok(ready())],
            vec![
                Err(FormError::Unavailable(
                    "Form service is unavailable.".into(),
                )),
                Ok(receipt()),
            ],
        );
        let mut live = Live::start_switch(fake.clone(), form_config());
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.showing("Retry submitted request"), "{:?}", live.texts);
        live.type_in("frm-brief", "A newer delivery question");
        live.switch_to(other_config());
        assert!(live.showing("Pickup"), "{:?}", live.texts);
        live.switch_to(form_config());
        assert!(
            live.showing("You returned to this form before its result was confirmed."),
            "{:?}",
            live.texts
        );
        assert!(live.showing("Retry submitted request"), "{:?}", live.texts);
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("A newer delivery question")
        );
        assert_eq!(
            live.attr("frm-name", "value").as_deref(),
            Some("  Ada Lovelace  ")
        );
        live.click_button("Retry submitted request");
        let sent = fake.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].key, sent[0].key);
        assert_eq!(sent[1].body, sent[0].body);
        assert_eq!(sent[0].body.brief, "Please help with delivery");
        assert!(
            live.showing(
                "Your submitted request is awaiting review. Your newer details are still here."
            ),
            "{:?}",
            live.texts
        );
        assert_eq!(
            live.attr("frm-brief", "value").as_deref(),
            Some("A newer delivery question")
        );
    }

    #[test]
    fn live_leave_dialog_offers_keep_and_leave() {
        let hits = Arc::new(Mutex::new(Vec::new()));
        let mut live = Live::start_leave(
            hits.clone(),
            Some("https://acme.example.test/next".to_owned()),
        );
        assert!(live.showing("Leave this request?"), "{:?}", live.texts);
        assert!(live.showing(leave_text()), "{:?}", live.texts);
        live.click_button("Keep editing");
        assert_eq!(*hits.lock().unwrap(), vec!["keep".to_owned()]);

        let hits = Arc::new(Mutex::new(Vec::new()));
        let mut live = Live::start_leave(
            hits.clone(),
            Some("https://acme.example.test/next".to_owned()),
        );
        live.click_button("Leave this form");
        assert_eq!(*hits.lock().unwrap(), vec!["leave".to_owned()]);

        let hits = Arc::new(Mutex::new(Vec::new()));
        let live = Live::start_leave(hits, None);
        assert!(!live.showing("Leave this request?"), "{:?}", live.texts);
        assert!(!live.showing("Keep editing"), "{:?}", live.texts);
    }

    #[test]
    fn live_leave_dialog_from_load_state_offers_keep_and_leave() {
        let hits = Arc::new(Mutex::new(Vec::new()));
        let mut live = Live::start_dialog(
            hits.clone(),
            Some("https://acme.example.test/next".to_owned()),
        );
        assert!(live.showing("Leave this request?"), "{:?}", live.texts);
        assert!(live.showing(leave_text()), "{:?}", live.texts);
        live.click_button("Leave this form");
        assert_eq!(*hits.lock().unwrap(), vec!["leave".to_owned()]);

        let hits = Arc::new(Mutex::new(Vec::new()));
        let mut live = Live::start_dialog(
            hits.clone(),
            Some("https://acme.example.test/next".to_owned()),
        );
        live.click_button("Keep editing");
        assert_eq!(*hits.lock().unwrap(), vec!["keep".to_owned()]);

        let hits = Arc::new(Mutex::new(Vec::new()));
        let live = Live::start_dialog(hits, None);
        assert!(!live.showing("Leave this request?"), "{:?}", live.texts);
    }

    #[test]
    fn live_load_error_container_is_a_focus_target_after_keep() {
        let fake = Fake::new(
            vec![Err(FormError::Denied("Use the form website.".into()))],
            vec![],
        );
        let loaded = live(fake);
        assert!(loaded.has("Use the form website."), "{:?}", loaded.texts);
        assert_eq!(
            loaded.attr("frm-load-error", "tabindex").as_deref(),
            Some("-1")
        );
        assert_eq!(
            loaded.attr("frm-load-error", "role").as_deref(),
            Some("alert")
        );
    }

    #[test]
    fn live_leave_escape_keeps_editing_with_autofocus() {
        let hits = Arc::new(Mutex::new(Vec::new()));
        let mut live = Live::start_leave(
            hits.clone(),
            Some("https://acme.example.test/next".to_owned()),
        );
        assert_eq!(
            live.button_attr("Keep editing", "autofocus").as_deref(),
            Some("true")
        );
        live.key_on_button("Keep editing", Key::Named(NamedKey::Enter), Code::Enter);
        assert!(
            hits.lock().unwrap().is_empty(),
            "{:?}",
            hits.lock().unwrap()
        );
        live.key_on_button(
            "Keep editing",
            Key::Named(NamedKey::Escape),
            Code::Escape,
        );
        assert_eq!(*hits.lock().unwrap(), vec!["keep".to_owned()]);
    }

    #[test]
    fn live_leave_tab_traps_focus_inside_the_dialog() {
        let hits = Arc::new(Mutex::new(Vec::new()));
        let mut live = Live::start_leave(
            hits.clone(),
            Some("https://acme.example.test/next".to_owned()),
        );
        assert_eq!(live.dialog_attr("aria-modal").as_deref(), Some("true"));
        assert_eq!(
            live.button_attr("Keep editing", "id").as_deref(),
            Some("frm-leave-keep")
        );
        assert_eq!(
            live.button_attr("Leave this form", "id").as_deref(),
            Some("frm-leave-leave")
        );
        live.key_on_button("Leave this form", Key::Named(NamedKey::Tab), Code::Tab);
        live.key_on_button_shift("Keep editing", Key::Named(NamedKey::Tab), Code::Tab, true);
        assert!(
            hits.lock().unwrap().is_empty(),
            "{:?}",
            hits.lock().unwrap()
        );
        assert!(live.showing("Leave this request?"), "{:?}", live.texts);
    }

    fn qbody() -> String {
        "{\"data\":{\"id\":\"form-1\",\"name\":\"Contact\",\"version\":2,\"preview\":{\"headline\":\"Preview hi\"},\"presentation\":{\"ready\":true,\"blockers\":[],\"content\":{\"id\":\"content-1\",\"version\":3,\"headline\":\"Approved hi\"},\"media\":null},\"consentRequired\":true}}".to_owned()
    }

    fn qreceipt() -> String {
        "{\"data\":{\"id\":\"lead-1\",\"status\":\"pending\"}}".to_owned()
    }

    #[test]
    fn live_query_link_sends_tracking() {
        let rec = QRec::new(vec![(200, qbody()), (201, qreceipt())]);
        let mut live = Live::start_query(
            rec.clone(),
            "forms",
            "acme",
            "form-1",
            Some("?utm_source=spring+sale&campaignId=camp-1"),
        );
        assert!(live.showing("Approved hi"), "{:?}", live.texts);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].method, "GET");
        assert_eq!(
            calls[0].url,
            "https://acme.example.test/api/public/marketing/acme/form-1"
        );
        assert_eq!(calls[1].method, "POST");
        assert_eq!(calls[1].url, calls[0].url);
        let body: serde_json::Value = serde_json::from_str(&calls[1].body).unwrap();
        assert_eq!(body["source"], "spring sale");
        assert_eq!(body["campaignId"], "camp-1");
        assert_eq!(body["formVersion"], 2);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_query_link_deny_makes_no_call() {
        for (host, slug) in [("portal", "acme"), ("forms", "Acme"), ("forms", "acme")] {
            let rec = QRec::new(vec![(200, qbody())]);
            let form = if slug == "acme" && host == "forms" {
                "bad id"
            } else {
                "form-1"
            };
            let live = Live::start_query(
                rec.clone(),
                host,
                slug,
                form,
                Some("utm_source=spring&campaignId=camp-1"),
            );
            assert!(
                live.showing("This page is not available."),
                "{host} {slug} {form}: {:?}",
                live.texts
            );
            assert!(!live.showing("Send request"), "{:?}", live.texts);
            assert!(rec.calls().is_empty(), "{host} {slug} {form}");
        }
    }

    #[test]
    fn live_query_link_conflicting_duplicates_make_no_call() {
        for query in [
            "utm_source=spring&utm_source=autumn",
            "campaignId=camp-1&campaignId=camp-2",
            "campaignId=camp-1&campaign%49d=camp-2",
            "campaignId=camp-1&campaign%49d=camp-2&campaign_id=snake",
            "utm%5Fsource=spring&utm_source=autumn",
        ] {
            let rec = QRec::new(vec![(200, qbody())]);
            let live = Live::start_query(rec.clone(), "forms", "acme", "form-1", Some(query));
            assert!(
                live.showing("This page is not available."),
                "{query}: {:?}",
                live.texts
            );
            assert!(!live.showing("Send request"), "{query}: {:?}", live.texts);
            assert!(rec.calls().is_empty(), "{query}");
        }
    }

    #[test]
    fn live_query_link_unsupported_origin_makes_no_call() {
        let rec = QRec::new(vec![(200, qbody())]);
        let live = Live::start_query_origin(
            rec.clone(),
            "forms",
            "acme",
            "form-1",
            Some("utm_source=spring&campaignId=camp-1"),
            Some("http://acme.example.test"),
        );
        assert!(
            live.showing("This page is not available."),
            "{:?}",
            live.texts
        );
        assert!(!live.showing("Send request"), "{:?}", live.texts);
        assert!(rec.calls().is_empty(), "unsupported origin must not load");
    }

    #[test]
    fn live_query_link_bad_tracking_still_sends() {
        let rec = QRec::new(vec![(200, qbody()), (201, qreceipt())]);
        let mut live = Live::start_query(
            rec.clone(),
            "forms",
            "acme",
            "form-1",
            Some("utm_source=a%00b&campaignId="),
        );
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        let body: serde_json::Value = serde_json::from_str(&calls[1].body).unwrap();
        assert_eq!(body["source"], "Direct web form");
        assert!(body.as_object().unwrap().get("campaignId").is_none(), "{body}");
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    fn with_media(mut base: Presentation) -> Presentation {
        base.media = Some(Media {
            id: "pub-1".to_owned(),
            alt_text: "Team at work".to_owned(),
        });
        base
    }

    #[test]
    fn live_approved_media_renders_and_the_form_submits() {
        let fake = Fake::new(
            vec![Ok(with_media(ready()))],
            vec![Ok(receipt())],
        );
        let mut live = live(fake.clone());
        assert_eq!(
            live.img_attr("src").as_deref(),
            Some("https://acme.example.test/api/public/holdings/acme/media-publications/pub-1/content")
        );
        assert_eq!(live.img_attr("alt").as_deref(), Some("Team at work"));
        assert_eq!(live.img_attr("width").as_deref(), Some("640"));
        assert_eq!(live.img_attr("height").as_deref(), Some("400"));
        assert!(live.showing("Approved hi"), "{:?}", live.texts);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_media_without_approved_text_still_renders() {
        let bare = presentation(None, None, false);
        let fake = Fake::new(
            vec![Ok(with_media(bare))],
            vec![Ok(receipt())],
        );
        let mut live = live(fake.clone());
        assert_eq!(
            live.img_attr("src").as_deref(),
            Some("https://acme.example.test/api/public/holdings/acme/media-publications/pub-1/content")
        );
        assert_eq!(live.img_attr("alt").as_deref(), Some("Team at work"));
        assert!(live.showing("Contact our team."), "{:?}", live.texts);
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        assert_eq!(fake.sent().len(), 1);
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }

    #[test]
    fn live_without_media_renders_no_image() {
        let fake = Fake::new(vec![Ok(ready())], vec![Ok(receipt())]);
        let live = live(fake);
        assert_eq!(live.img_attr("src"), None);
        assert!(live.showing("Approved hi"), "{:?}", live.texts);
    }

    fn header_of(call: &QCall, name: &str) -> Option<String> {
        call.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    }

    #[test]
    fn live_bad_receipt_replays_the_exact_wire_request() {
        let rec = QRec::new(vec![
            (200, qbody()),
            (
                201,
                "{\"data\":{\"id\":\"lead-1\",\"status\":\"processing\"}}".to_owned(),
            ),
            (201, qreceipt()),
        ]);
        let mut live = Live::start_query(
            rec.clone(),
            "forms",
            "acme",
            "form-1",
            None,
        );
        fill(&mut live);
        live.click_field("frm-consent");
        live.submit();
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert!(live.has("invalid form acknowledgement"), "{:?}", live.texts);
        assert!(
            live.has("The result is uncertain. Retry sends the exact submitted request."),
            "{:?}",
            live.texts
        );
        assert!(live.has("Retry submitted request"), "{:?}", live.texts);
        let key = header_of(&calls[1], "idempotency-key").expect("idempotency key");
        assert!(valid_command_key(&key), "{key}");
        live.click_button("Retry submitted request");
        let calls = rec.calls();
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[2].method, "POST");
        assert_eq!(calls[2].url, calls[1].url);
        assert_eq!(calls[2].body, calls[1].body);
        assert_eq!(header_of(&calls[2], "idempotency-key").as_deref(), Some(key.as_str()));
        assert!(live.has("Thank you"), "{:?}", live.texts);
    }
}
