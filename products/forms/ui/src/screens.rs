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
        View::Sending => AttemptPlan::Blocked,
        _ => AttemptPlan::Mint,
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
    match held {
        Some(error) if attempt.is_some() => View::Uncertain(error.clone()),
        _ => view_for(attempt, result, edits),
    }
}

pub fn fail_reload(error: &FormError) -> bool {
    matches!(error, FormError::Conflict(_))
}

pub fn fail_hint(error: &FormError) -> Option<&'static str> {
    match error {
        FormError::RateLimited(_) => Some(
            "Too many submissions. Wait a moment, then try again. Your details are still here.",
        ),
        _ => None,
    }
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
    let mut config =
        Config::new(base_url.to_owned(), holding_slug.to_owned(), form_id.to_owned())
            .with_tracking(utm_source, campaign_id);
    if let Some(origin) = origin {
        config = config.with_origin(origin.to_owned());
    }
    Some(config)
}

pub fn route_config_from_query(
    base_url: &str,
    host_key: Option<&str>,
    holding_slug: &str,
    form_id: &str,
    origin: Option<&str>,
    query: Option<&str>,
) -> Option<Config> {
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
    "if(!window.__erpxFormsLeaveGuard){window.__erpxFormsDirty=false;window.__erpxFormsSource=location.href;window.__erpxFormsLeaveGuard=function(e){if(window.__erpxFormsDirty){e.preventDefault();e.returnValue='';}};window.addEventListener('beforeunload',window.__erpxFormsLeaveGuard);window.__erpxFormsPopGuard=function(e){if(window.__erpxFormsDirty&&location.href!==window.__erpxFormsSource){e.stopImmediatePropagation();window.__erpxFormsLeaveDestination=location.href;history.pushState(history.state,'',window.__erpxFormsSource);}};window.addEventListener('popstate',window.__erpxFormsPopGuard,true);window.__erpxFormsClickGuard=function(e){if(!window.__erpxFormsDirty||e.defaultPrevented||e.button!==0||e.metaKey||e.ctrlKey||e.shiftKey||e.altKey||!(e.target instanceof Element))return;const a=e.target.closest('a');if(!a||a.target==='_blank'||a.hasAttribute('download')||a.href.startsWith('#')||a.href===location.href)return;e.preventDefault();e.stopPropagation();window.__erpxFormsLeaveDestination=a.href;};document.addEventListener('click',window.__erpxFormsClickGuard,true);window.__erpxFormsNavGuard=function(e){if(window.__erpxFormsDirty&&e.cancelable&&e.navigationType==='traverse'&&e.destination&&e.destination.url!==window.__erpxFormsSource){e.preventDefault();window.__erpxFormsLeaveDestination=e.destination.url;}};window.navigation?.addEventListener('navigate',window.__erpxFormsNavGuard);}"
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
    let load_port = port.clone();
    let loaded = use_resource(move || {
        let p = load_port.clone();
        async move {
            let c = live_config.read().clone();
            p.load(&c)
        }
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
    let mut leave_dest = use_signal(|| None::<String>);
    let leave_poll = use_resource(move || {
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
    let _ = leave_poll;
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            if held_error.read().is_some() {
                return Ok(None);
            }
            match attempt.read().clone() {
                Some(want) => p
                    .submit(&want.config, want.form_version, &want.submission, &want.key)
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let settled = matches!((*submit.read()).as_ref(), Some(Ok(Some(_))) | Some(Err(_)));
        if settled && *pending.read() {
            pending.set(false);
        }
        if settled
            && matches!(
                effective_view(
                    attempt.read().as_ref(),
                    (*submit.read()).as_ref(),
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
    use_effect(move || {
        let active = leave_guard(
            *edits.read(),
            &effective_view(
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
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
            (*submit.read()).as_ref(),
            *edits.read(),
            held_error.read().as_ref(),
        );
        if let Some(hold) = held_attempt(&now_view, attempt.read().as_ref()) {
            let mut list = held.read().clone();
            stash_held(&mut list, hold);
            held.set(list);
        } else if let Some(draft) = held_draft(
            &now_view,
            &Draft {
                config: live_config.read().clone(),
                contact_name: contact_name.read().clone(),
                contact_detail: contact_detail.read().clone(),
                brief: brief.read().clone(),
                consent: *consent.read(),
                edits: *edits.read(),
            },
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
        if attempt.read().is_none() {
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
        }
        let mut r = loaded;
        r.restart();
        let mut s = submit;
        s.restart();
    }
    let reload = Callback::new(move |_: ()| {
        let now_view = effective_view(
            attempt.read().as_ref(),
            (*submit.read()).as_ref(),
            *edits.read(),
            held_error.read().as_ref(),
        );
        if let Some(hold) = held_attempt(&now_view, attempt.read().as_ref()) {
            let mut list = held.read().clone();
            stash_held(&mut list, hold);
            held.set(list);
        }
        attempt.set(None);
        held_error.set(None);
        local_error.set(None);
        pending.set(false);
        leave_dest.set(None);
        let back = {
            let mut list = held.read().clone();
            let found = unstash_held(&mut list, &live_config.read());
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
        let mut r = loaded;
        r.restart();
    });
    let got = loaded.read();
    match (*got).as_ref() {
        None => rsx! {
            div { class: "frm-root",
                style { "{CSS}" }
                main { class: "frm-card", aria_label: "Public form",
                    p { class: "frm-muted", role: "status", "Loading form…" }
                }
            }
        },
        Some(Err(error)) => {
            let text = error.message().to_owned();
            let can_retry = error.load_retryable();
            rsx! {
                div { class: "frm-root",
                    style { "{CSS}" }
                    main { class: "frm-card", aria_label: "Public form",
                        div { class: "frm-load-error", role: "alert",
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
                (*got_submit).as_ref(),
                edits_now,
                held_error.read().as_ref(),
            );
            let retry_attempt = Callback::new(move |_: ()| {
                if *pending.read() {
                    return;
                }
                if attempt.read().is_some() {
                    pending.set(true);
                    held_error.set(None);
                    let mut s = submit;
                    s.restart();
                }
            });
            let form_config = config.clone();
            let version_now = presentation.version;
            let on_submit = Callback::new(move |_: ()| {
                if *pending.read() {
                    return;
                }
                let live_view = {
                    let got = submit.read();
                    effective_view(
                        attempt.read().as_ref(),
                        (*got).as_ref(),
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
                    campaign_id: form_config
                        .campaign_id
                        .as_deref()
                        .and_then(usable_campaign),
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
                        held_error.set(None);
                        let mut s = submit;
                        s.restart();
                        return;
                    }
                    AttemptPlan::Blocked => {
                        pending.set(false);
                        local_error.set(Some((
                            None,
                            FormError::Invalid(
                                "Retry the submitted request first. Your newer details are still here."
                                    .into(),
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
                        let mut s = submit;
                        s.restart();
                    }
                    None => {
                        pending.set(false);
                        local_error.set(Some((None, unavailable_key())));
                    }
                }
            });
            let on_keep = Callback::new(move |_: ()| {
                leave_dest.set(None);
                guard_js(guard_keep_script());
            });
            let on_leave = Callback::new(move |_: ()| {
                let destination = leave_dest.read().clone().unwrap_or_default();
                leave_dest.set(None);
                guard_js(&guard_go_script(&destination));
            });
            form_element(
                &presentation,
                &config,
                &view_now,
                local_error.read().as_ref(),
                contact_name.read().clone(),
                contact_detail.read().clone(),
                brief.read().clone(),
                *consent.read(),
                on_submit,
                retry_attempt,
                reload,
                contact_name,
                contact_detail,
                brief,
                consent,
                edits,
                local_error,
                leave_dest.read().clone(),
                on_keep,
                on_leave,
            )
        }
    }
}

#[allow(non_snake_case)]
pub fn PublicFormRoute<T: Transport + Send + Sync + 'static>(
    transport: T,
    host_key: Option<String>,
    base_url: String,
    holding_slug: String,
    form_id: String,
    origin: Option<String>,
    utm_source: Option<String>,
    campaign_id: Option<String>,
) -> Element {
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
            let port: Arc<dyn FormPort> = Arc::new(HttpFormPort::new(transport));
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

#[allow(clippy::too_many_arguments)]
fn form_element(
    presentation: &Presentation,
    config: &Config,
    view: &View,
    local: Option<&(Option<Field>, FormError)>,
    name_now: String,
    detail_now: String,
    brief_now: String,
    consent_now: bool,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_reload: Callback<()>,
    mut name_sig: Signal<String>,
    mut detail_sig: Signal<String>,
    mut brief_sig: Signal<String>,
    mut consent_sig: Signal<bool>,
    mut edits_sig: Signal<u64>,
    local_sig: Signal<Option<(Option<Field>, FormError)>>,
    leave_dest: Option<String>,
    on_keep: Callback<()>,
    on_leave: Callback<()>,
) -> Element {
    if let View::Recorded(receipt, true) = view {
        return rsx! {
            div { class: "frm-root",
                style { "{CSS}" }
                main { class: "frm-card", aria_label: "Public form", role: "status",
                    h2 { "Thank you" }
                    p { class: "frm-muted", "Your message is awaiting review." }
                    p { class: "frm-note", "Reference {receipt.id} ({receipt.status})." }
                }
            }
        };
    }
    let submitting = matches!(view, View::Sending);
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
                        class: "frm-input",
                        r#type: "text",
                        autocomplete: "name",
                        minlength: "2",
                        maxlength: "160",
                        aria_invalid: bad.name,
                        aria_describedby: "{name_by}",
                        value: "{name_now}",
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
                        class: "frm-input",
                        rows: "3",
                        minlength: "3",
                        maxlength: "2000",
                        aria_invalid: bad.detail,
                        aria_describedby: "{detail_by}",
                        value: "{detail_now}",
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
                        class: "frm-input",
                        rows: "3",
                        minlength: "3",
                        maxlength: "3000",
                        aria_invalid: bad.brief,
                        aria_describedby: "{brief_by}",
                        value: "{brief_now}",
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
                            r#type: "checkbox",
                            checked: consent_now,
                            aria_invalid: bad.consent,
                            aria_describedby: "{consent_by}",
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
                            disabled: submitting,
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
                            div { class: "frm-load-error", role: "alert",
                                p { class: "frm-error", "{error.message()}" }
                                p { class: "frm-note", "The result is uncertain. Retry sends the exact submitted request." }
                            }
                        },
                        View::Failed(error) => rsx! {
                            div { class: "frm-load-error", role: "alert",
                                p { class: "frm-error", "{error.message()}" }
                                if let Some(hint) = fail_hint(error) {
                                    p { class: "frm-note", "{hint}" }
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
                        p { id: "frm-form-error", class: "frm-error", role: "alert", "{error.message()}" }
                    }
                }
                if leave_dest.is_some() {
                    div { class: "frm-leave", role: "dialog", aria_label: "Leave this request?",
                        h2 { "Leave this request?" }
                        p { class: "frm-muted", "{leave_text()}" }
                        div {
                            button {
                                class: "frm-btn",
                                type: "button",
                                onclick: move |_| on_keep.call(()),
                                "Keep editing"
                            }
                            button {
                                class: "frm-btn frm-btn-danger",
                                type: "button",
                                onclick: move |_| on_leave.call(()),
                                "Leave this form"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AttemptPlan, Click, Draft, View, approved_lines, attempt_plan, effective_view, fail_hint,
        fail_reload,
        guard_go_script, guard_install_script, guard_keep_script, guard_remove_script,
        guard_script, held_attempt, held_draft, intro_text, leave_click, leave_guard, leave_pop,
        leave_text, leave_trav, route_config_from_query, same_form, show_approved, stash_draft,
        stash_held, unstash_draft, unstash_held, view_for,
    };
    use crate::port::{Config, FormError, Presentation, Receipt, Submission};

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
    fn fail_guidance_only_reloads_on_conflict_and_hints_on_rate_limit() {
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
        assert_eq!(
            leave_text(),
            "Your newer details have not been submitted. A request with an uncertain result keeps its original body and key while this form stays open."
        );
    }
}
