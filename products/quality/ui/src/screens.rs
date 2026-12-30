use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::valid_command_key;
use erpx_client::{Context, ContextIdentity, Transport};

use crate::port::{
    CancelInput, CancelReceipt, Config, Detail, Field, Hold, HttpQualityPort, InspectionInput,
    InspectionReceipt, MeasurementInput, Metric, QualityError, QualityPort, ReleaseInput,
    ReleaseReceipt, derived_result, is_loopback_http, valid_slug,
};

const CSS: &str = ".q-root{font-family:var(--ui-font-sans,system-ui,sans-serif);color:var(--ui-ink-strong,#17202b);background:var(--ui-card,#fff)}\
.q-card{max-width:880px;margin:1rem auto;padding:var(--ui-space-4,1rem)}\
.q-title{font-size:var(--ui-type-page,1.75rem);margin:0 0 .5rem}\
.q-muted{color:var(--ui-muted,#4b5b6b)}\
.q-input{width:100%;box-sizing:border-box;padding:.5rem;margin:.25rem 0 .75rem;border:1px solid var(--ui-line-strong,#9db0c3);border-radius:var(--ui-radius-md,.375rem);background:var(--ui-card,#fff);color:var(--ui-ink-strong,#17202b);font:inherit}\
.q-label{display:block;font-weight:600;margin-top:.5rem}\
.q-btn{background:var(--ui-brand,#1450a0);color:var(--ui-on-brand,#fff);border:0;border-radius:var(--ui-radius-md,.375rem);padding:.5rem 1rem;cursor:pointer;font:inherit}\
.q-btn-ghost{background:var(--ui-card,#fff);color:var(--ui-brand,#1450a0);border:1px solid var(--ui-brand,#1450a0);margin-left:.5rem}\
.q-btn:disabled{opacity:.55;cursor:not-allowed}\
.q-root :focus-visible{outline:3px solid var(--ui-brand,#1450a0);outline-offset:2px}\
.q-error{color:var(--ui-red,#a11d21)}\
.q-load-error{border:1px solid var(--ui-line-strong,#e5b4b6);background:var(--ui-red-soft,#fdf1f1);border-radius:var(--ui-radius-md,.375rem);padding:.75rem;margin:1rem 0}\
.q-hold{border:1px solid var(--ui-line,#d3dde6);border-radius:var(--ui-radius-md,.375rem);padding:.75rem;margin:.75rem 0}\
.q-panel{border:1px solid var(--ui-line,#d3dde6);border-radius:var(--ui-radius-md,.375rem);padding:.75rem;margin:1rem 0}\
.q-note{color:var(--ui-muted,#4b5b6b);font-size:.875rem}\
.q-choice[aria-pressed=\"true\"]{background:var(--ui-brand,#1450a0);color:var(--ui-on-brand,#fff)}\
@media (prefers-reduced-motion:reduce){.q-root,.q-root *{transition:none!important;animation:none!important;scroll-behavior:auto!important}}";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub config: Config,
    pub hold_id: String,
    pub input: InspectionInput,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Ready,
    Sending,
    Uncertain(QualityError),
    Failed(QualityError),
    Recorded(InspectionReceipt, bool),
}

pub fn is_uncertain(error: &QualityError) -> bool {
    error.retryable() || matches!(error, QualityError::Unknown(_))
}

pub fn view_for(
    attempt: Option<&Attempt>,
    result: Option<&Result<Option<InspectionReceipt>, QualityError>>,
    edits: u64,
) -> View {
    let Some(attempt) = attempt else {
        return View::Ready;
    };
    match result {
        None | Some(Ok(None)) => View::Sending,
        Some(Ok(Some(receipt))) => View::Recorded(receipt.clone(), edits == attempt.edits),
        Some(Err(error)) if is_uncertain(error) => View::Uncertain(error.clone()),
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

pub fn same_inspection(left: &Attempt, right: &Attempt) -> bool {
    left.config == right.config && left.hold_id == right.hold_id && left.input == right.input
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAttempt {
    pub config: Config,
    pub hold_id: String,
    pub input: ReleaseInput,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseView {
    Ready,
    Sending,
    Uncertain(QualityError),
    Failed(QualityError),
    Recorded(ReleaseReceipt, bool),
}

pub fn release_view_for(
    attempt: Option<&ReleaseAttempt>,
    result: Option<&Result<Option<ReleaseReceipt>, QualityError>>,
    edits: u64,
) -> ReleaseView {
    let Some(attempt) = attempt else {
        return ReleaseView::Ready;
    };
    match result {
        None | Some(Ok(None)) => ReleaseView::Sending,
        Some(Ok(Some(receipt))) => ReleaseView::Recorded(receipt.clone(), edits == attempt.edits),
        Some(Err(error)) if is_uncertain(error) => ReleaseView::Uncertain(error.clone()),
        Some(Err(error)) => ReleaseView::Failed(error.clone()),
    }
}

pub fn release_plan(view: &ReleaseView, same: bool) -> AttemptPlan {
    match view {
        ReleaseView::Uncertain(_) if same => AttemptPlan::Replay,
        ReleaseView::Uncertain(_) => AttemptPlan::Blocked,
        ReleaseView::Recorded(_, _) if same => AttemptPlan::Replay,
        ReleaseView::Sending => AttemptPlan::Blocked,
        _ => AttemptPlan::Mint,
    }
}

pub fn retry_ready(pending: bool, uncertain: bool) -> bool {
    !pending && uncertain
}

pub fn settle_ready(
    pending: bool,
    inspect: &View,
    release: &ReleaseView,
    cancel: &CancelView,
) -> bool {
    pending
        && !matches!(inspect, View::Sending)
        && !matches!(release, ReleaseView::Sending)
        && !matches!(cancel, CancelView::Sending)
}

pub fn failed_can_reload(error: &QualityError) -> bool {
    matches!(
        error,
        QualityError::Denied(_) | QualityError::Conflict(_) | QualityError::NotFound(_)
    )
}

pub fn same_release(left: &ReleaseAttempt, right: &ReleaseAttempt) -> bool {
    left.config == right.config && left.hold_id == right.hold_id && left.input == right.input
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelAttempt {
    pub config: Config,
    pub hold_id: String,
    pub input: CancelInput,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CancelView {
    Ready,
    Sending,
    Uncertain(QualityError),
    Failed(QualityError),
    Recorded(CancelReceipt, bool),
}

pub fn cancel_view_for(
    attempt: Option<&CancelAttempt>,
    result: Option<&Result<Option<CancelReceipt>, QualityError>>,
    edits: u64,
) -> CancelView {
    let Some(attempt) = attempt else {
        return CancelView::Ready;
    };
    match result {
        None | Some(Ok(None)) => CancelView::Sending,
        Some(Ok(Some(receipt))) => CancelView::Recorded(receipt.clone(), edits == attempt.edits),
        Some(Err(error)) if is_uncertain(error) => CancelView::Uncertain(error.clone()),
        Some(Err(error)) => CancelView::Failed(error.clone()),
    }
}

pub fn cancel_plan(view: &CancelView, same: bool) -> AttemptPlan {
    match view {
        CancelView::Uncertain(_) if same => AttemptPlan::Replay,
        CancelView::Uncertain(_) => AttemptPlan::Blocked,
        CancelView::Recorded(_, _) if same => AttemptPlan::Replay,
        CancelView::Sending => AttemptPlan::Blocked,
        _ => AttemptPlan::Mint,
    }
}

pub fn same_cancel(left: &CancelAttempt, right: &CancelAttempt) -> bool {
    left.config == right.config && left.hold_id == right.hold_id && left.input == right.input
}

pub fn build_inspection(
    hold: &Hold,
    metrics: &[Metric],
    evidence: &str,
    choice: Option<&str>,
    values: &BTreeMap<String, String>,
) -> Result<InspectionInput, (Option<Field>, QualityError)> {
    let (result, measurements) = if metrics.is_empty() {
        match choice {
            Some(value @ ("pass" | "fail")) => (Some(value.to_owned()), Vec::new()),
            _ => {
                return Err((
                    Some(Field::Result),
                    QualityError::Invalid(
                        "Choose pass or fail for a hold without a structured specification."
                            .into(),
                    ),
                ));
            }
        }
    } else {
        let measurements = metrics
            .iter()
            .map(|metric| MeasurementInput {
                metric_id: metric.id.clone(),
                value: values.get(&metric.id).cloned().unwrap_or_default(),
            })
            .collect();
        (None, measurements)
    };
    let input = InspectionInput {
        expected_version: hold.version,
        evidence: evidence.to_owned(),
        result,
        measurements,
    };
    let field = input.invalid_field();
    input.normalized().map_err(|error| (field, error))
}

pub fn build_release(
    hold: &Hold,
    reason: &str,
) -> Result<ReleaseInput, (Option<Field>, QualityError)> {
    let input = ReleaseInput {
        expected_version: hold.version,
        reason: reason.to_owned(),
    };
    let field = input.invalid_field();
    input.normalized().map_err(|error| (field, error))
}

pub fn build_cancel(
    hold: &Hold,
    action: Option<&str>,
    reason: &str,
) -> Result<CancelInput, (Option<Field>, QualityError)> {
    let input = CancelInput {
        expected_version: hold.version,
        action: action.unwrap_or_default().to_owned(),
        reason: reason.to_owned(),
    };
    let field = input.invalid_field();
    input.normalized().map_err(|error| (field, error))
}

pub fn derived_preview(
    metrics: &[Metric],
    values: &BTreeMap<String, String>,
) -> Option<&'static str> {
    if metrics
        .iter()
        .any(|metric| values.get(&metric.id).is_none_or(|value| value.trim().is_empty()))
    {
        return None;
    }
    let measurements: Vec<MeasurementInput> = metrics
        .iter()
        .map(|metric| MeasurementInput {
            metric_id: metric.id.clone(),
            value: values.get(&metric.id).cloned().unwrap_or_default(),
        })
        .collect();
    derived_result(metrics, &measurements)
}

pub fn mint_key(kind: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("quality-{kind}-{nonce}");
    valid_command_key(&key).then_some(key)
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "held" => "Held",
        "awaiting_release" => "Awaiting release",
        "released" => "Released",
        "cancel_pending" => "Cancellation pending",
        "cancelled" => "Cancelled",
        "disposition_pending" => "Disposition pending",
        "disposed" => "Disposed",
        _ => "Unknown status",
    }
}

pub fn result_label(result: &str) -> &'static str {
    match result {
        "pass" => "Pass",
        "fail" => "Fail",
        _ => "Unknown result",
    }
}

pub fn quantity_text(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let magnitude = milli.unsigned_abs();
    let whole = magnitude / 1000;
    let fraction = magnitude % 1000;
    if fraction == 0 {
        return format!("{sign}{whole}");
    }
    let mut digits = format!("{fraction:03}");
    while digits.ends_with('0') {
        digits.pop();
    }
    format!("{sign}{whole}.{digits}")
}

pub fn route_config(base_url: &str, holding_slug: &str, origin: Option<&str>) -> Option<Config> {
    if !valid_slug(holding_slug) {
        return None;
    }
    let base = base_url.trim_end_matches('/');
    if !base.is_empty() && !base.starts_with("https://") && !is_loopback_http(base) {
        return None;
    }
    let mut config = Config::new(base_url.to_owned(), holding_slug.to_owned());
    if let Some(origin) = origin {
        if origin.contains([' ', '?', '#', '@'])
            || (!origin.starts_with("https://") && !is_loopback_http(origin))
        {
            return None;
        }
        config = config.with_origin(origin.to_owned());
    }
    Some(config)
}

pub fn context_scope(config: &Config, port: &Arc<dyn QualityPort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{ptr:x}",
        config.base_url,
        config.holding_slug,
        config.origin.as_deref().unwrap_or_default(),
        port.scope_stamp()
    )
}

pub fn flight_stamp(port: &Arc<dyn QualityPort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{ptr:x}\u{1f}{}", port.scope_stamp())
}

fn route_stamp(
    base_url: &str,
    holding_slug: &str,
    origin: Option<&str>,
    headers: &[(String, String)],
    context: &Option<Context>,
    context_user: Option<&str>,
) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    let mut out = format!("{}|", headers.len());
    push(&mut out, base_url);
    push(&mut out, holding_slug);
    push(&mut out, origin.unwrap_or_default());
    push(&mut out, &ContextIdentity::stamp_with_user(context, context_user));
    for (name, value) in headers {
        push(&mut out, name);
        push(&mut out, value);
    }
    out
}

fn stale() -> QualityError {
    QualityError::Unavailable(
        "This result belongs to a previous selection. Reload to continue.".into(),
    )
}

pub fn stamp_guard<T>(
    stamp: &str,
    now: &str,
    outcome: Result<T, QualityError>,
) -> Result<T, QualityError> {
    if stamp != now {
        Err(stale())
    } else {
        outcome
    }
}

fn guard_none<T>(
    current: bool,
    outcome: Result<Option<T>, QualityError>,
) -> Result<Option<T>, QualityError> {
    if current {
        outcome
    } else {
        Ok(None)
    }
}

fn guard<T>(current: bool, outcome: Result<T, QualityError>) -> Result<T, QualityError> {
    if current {
        outcome
    } else {
        Err(stale())
    }
}

fn unavailable_key() -> QualityError {
    QualityError::Unavailable(
        "Secure request key is unavailable. Reload the page, then try again.".into(),
    )
}

fn hold_name(hold: &Hold) -> String {
    if hold.product_name.trim().is_empty() {
        hold.product_id.clone()
    } else {
        hold.product_name.clone()
    }
}

pub fn passed_label(passed: bool) -> &'static str {
    if passed {
        "Within limits"
    } else {
        "Outside limits"
    }
}

pub const LOCAL_ERROR_ID: &str = "q-local-error";

pub fn field_error(field: Option<Field>, target: Field) -> Option<&'static str> {
    (field == Some(target)).then_some(LOCAL_ERROR_ID)
}

pub fn bound_hint(metric: &Metric) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(minimum) = &metric.minimum {
        parts.push(format!("Minimum {minimum}"));
    }
    if let Some(maximum) = &metric.maximum {
        parts.push(format!("Maximum {maximum}"));
    }
    parts.join(" · ")
}

#[allow(non_snake_case)]
pub fn QualityScreen(port: Arc<dyn QualityPort>, config: Config) -> Element {
    let scope = context_scope(&config, &port);
    rsx! {
        for scope_key in [scope] {
            QualityBodyView { key: "{scope_key}", port: ScreenPort(port.clone()), config: config.clone() }
        }
    }
}

#[derive(Clone)]
struct ScreenPort(Arc<dyn QualityPort>);

impl PartialEq for ScreenPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn QualityBodyView(port: ScreenPort, config: Config) -> Element {
    QualityBody(port.0, config)
}

#[allow(non_snake_case)]
fn QualityBody(port: Arc<dyn QualityPort>, config: Config) -> Element {
    let mut selected = use_signal(|| None::<String>);
    let mut evidence = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut choice = use_signal(|| None::<String>);
    let mut values = use_signal(BTreeMap::<String, String>::new);
    let mut edits = use_signal(|| 0u64);
    let mut redits = use_signal(|| 0u64);
    let mut pending = use_signal(|| false);
    let mut local_error = use_signal(|| None::<(Option<Field>, QualityError)>);
    let mut inspect_attempt = use_signal(|| None::<Attempt>);
    let mut release_attempt = use_signal(|| None::<ReleaseAttempt>);
    let mut cancel_attempt = use_signal(|| None::<CancelAttempt>);
    let mut cancel_reason = use_signal(String::new);
    let mut cancel_choice = use_signal(|| None::<String>);
    let mut cedits = use_signal(|| 0u64);
    let mut bound = use_signal(|| port.clone());
    let bound_now = bound.read().clone();
    if !Arc::ptr_eq(&bound_now, &port) || bound_now.scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let mut bound_stamp = use_signal(String::new);
    let stamp_now = flight_stamp(&port);
    if bound_stamp.read().clone() != stamp_now {
        bound_stamp.set(stamp_now);
        selected.set(None);
        evidence.set(String::new());
        reason.set(String::new());
        choice.set(None);
        values.set(BTreeMap::new());
        edits.set(0);
        redits.set(0);
        pending.set(false);
        local_error.set(None);
        inspect_attempt.set(None);
        release_attempt.set(None);
        cancel_attempt.set(None);
        cancel_reason.set(String::new());
        cancel_choice.set(None);
        cedits.set(0);
    }
    let ws_config = config.clone();
    let ws_res = use_resource(move || {
        let p = bound.read().clone();
        let c = ws_config.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = p.workspace(&c);
            (
                stamp.clone(),
                stamp_guard(&stamp, &flight_stamp(&bound.read()), outcome),
            )
        }
    });
    let detail_config = config.clone();
    let detail_res = use_resource(move || {
        let p = bound.read().clone();
        let c = detail_config.clone();
        async move {
            let stamp = flight_stamp(&p);
            match selected.read().clone() {
                Some(id) => {
                    let outcome = p.detail(&c, &id).map(Some);
                    let current = stamp == flight_stamp(&bound.read())
                        && selected.read().as_deref() == Some(id.as_str());
                    guard(current, outcome)
                }
                None => Ok(None),
            }
        }
    });
    let inspect_res = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = flight_stamp(&p);
            match inspect_attempt.read().clone() {
                Some(want) => {
                    let key = want.key.clone();
                    let outcome = p
                        .inspect(&want.config, &want.hold_id, &want.input, &want.key)
                        .map(Some);
                    let current = stamp == flight_stamp(&bound.read())
                        && inspect_attempt
                            .read()
                            .as_ref()
                            .is_some_and(|now| now.key == key);
                    guard_none(current, outcome)
                }
                None => Ok(None),
            }
        }
    });
    let release_res = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = flight_stamp(&p);
            match release_attempt.read().clone() {
                Some(want) => {
                    let key = want.key.clone();
                    let outcome = p
                        .release(&want.config, &want.hold_id, &want.input, &want.key)
                        .map(Some);
                    let current = stamp == flight_stamp(&bound.read())
                        && release_attempt
                            .read()
                            .as_ref()
                            .is_some_and(|now| now.key == key);
                    guard_none(current, outcome)
                }
                None => Ok(None),
            }
        }
    });
    let cancel_res = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = flight_stamp(&p);
            match cancel_attempt.read().clone() {
                Some(want) => {
                    let key = want.key.clone();
                    let outcome = p
                        .cancel(&want.config, &want.hold_id, &want.input, &want.key)
                        .map(Some);
                    let current = stamp == flight_stamp(&bound.read())
                        && cancel_attempt
                            .read()
                            .as_ref()
                            .is_some_and(|now| now.key == key);
                    guard_none(current, outcome)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let inspect_now = view_for(
            inspect_attempt.read().as_ref(),
            (*inspect_res.read()).as_ref(),
            *edits.read(),
        );
        let release_now = release_view_for(
            release_attempt.read().as_ref(),
            (*release_res.read()).as_ref(),
            *redits.read(),
        );
        let cancel_now = cancel_view_for(
            cancel_attempt.read().as_ref(),
            (*cancel_res.read()).as_ref(),
            *cedits.read(),
        );
        if settle_ready(*pending.read(), &inspect_now, &release_now, &cancel_now) {
            pending.set(false);
        }
    });
    let on_open = Callback::new(move |id: String| {
        selected.set(Some(id));
        evidence.set(String::new());
        reason.set(String::new());
        choice.set(None);
        values.set(BTreeMap::new());
        edits.set(0);
        redits.set(0);
        cedits.set(0);
        pending.set(false);
        local_error.set(None);
        inspect_attempt.set(None);
        release_attempt.set(None);
        cancel_attempt.set(None);
        cancel_reason.set(String::new());
        cancel_choice.set(None);
        let mut d = detail_res;
        d.restart();
    });
    let on_back = Callback::new(move |_: ()| {
        selected.set(None);
        evidence.set(String::new());
        reason.set(String::new());
        choice.set(None);
        values.set(BTreeMap::new());
        edits.set(0);
        redits.set(0);
        cedits.set(0);
        pending.set(false);
        local_error.set(None);
        inspect_attempt.set(None);
        release_attempt.set(None);
        cancel_attempt.set(None);
        cancel_reason.set(String::new());
        cancel_choice.set(None);
        let mut d = detail_res;
        d.restart();
    });
    let on_reload = Callback::new(move |_: ()| {
        evidence.set(String::new());
        reason.set(String::new());
        choice.set(None);
        values.set(BTreeMap::new());
        edits.set(0);
        redits.set(0);
        cedits.set(0);
        pending.set(false);
        local_error.set(None);
        inspect_attempt.set(None);
        release_attempt.set(None);
        cancel_attempt.set(None);
        cancel_reason.set(String::new());
        cancel_choice.set(None);
        let mut d = detail_res;
        d.restart();
        let mut w = ws_res;
        w.restart();
    });
    let inspect_config = config.clone();
    let on_inspect = Callback::new(move |_: ()| {
        if *pending.read() {
            return;
        }
        let Some(hold_id) = selected.read().clone() else {
            return;
        };
        let detail_now = match (*detail_res.read()).clone() {
            Some(Ok(Some(detail))) => detail,
            _ => return,
        };
        let view_now = view_for(
            inspect_attempt.read().as_ref(),
            (*inspect_res.read()).as_ref(),
            *edits.read(),
        );
        if matches!(view_now, View::Sending) {
            return;
        }
        let built = build_inspection(
            &detail_now.hold,
            &detail_now.spec_metrics,
            &evidence.read(),
            choice.read().as_deref(),
            &values.read(),
        );
        let input = match built {
            Ok(input) => input,
            Err((field, error)) => {
                local_error.set(Some((field, error)));
                return;
            }
        };
        let candidate = Attempt {
            config: inspect_config.clone(),
            hold_id,
            input,
            key: String::new(),
            edits: *edits.read(),
        };
        let same = inspect_attempt
            .read()
            .clone()
            .is_some_and(|current| same_inspection(&current, &candidate));
        match attempt_plan(&view_now, same) {
            AttemptPlan::Replay => {
                local_error.set(None);
                pending.set(true);
                let mut s = inspect_res;
                s.restart();
            }
            AttemptPlan::Blocked => {
                local_error.set(Some((
                    None,
                    QualityError::Invalid(
                        "Retry the submitted inspection first. Your newer details are still here."
                            .into(),
                    ),
                )));
            }
            AttemptPlan::Mint => match mint_key("inspect") {
                Some(key) => {
                    local_error.set(None);
                    inspect_attempt.set(Some(Attempt { key, ..candidate }));
                    pending.set(true);
                    let mut s = inspect_res;
                    s.restart();
                }
                None => local_error.set(Some((None, unavailable_key()))),
            },
        }
    });
    let cancel_config = config.clone();
    let on_release = Callback::new(move |_: ()| {
        if *pending.read() {
            return;
        }
        let Some(hold_id) = selected.read().clone() else {
            return;
        };
        let detail_now = match (*detail_res.read()).clone() {
            Some(Ok(Some(detail))) => detail,
            _ => return,
        };
        let view_now = release_view_for(
            release_attempt.read().as_ref(),
            (*release_res.read()).as_ref(),
            *redits.read(),
        );
        if matches!(view_now, ReleaseView::Sending) {
            return;
        }
        let built = build_release(&detail_now.hold, &reason.read());
        let input = match built {
            Ok(input) => input,
            Err((field, error)) => {
                local_error.set(Some((field, error)));
                return;
            }
        };
        let candidate = ReleaseAttempt {
            config: config.clone(),
            hold_id,
            input,
            key: String::new(),
            edits: *redits.read(),
        };
        let same = release_attempt
            .read()
            .clone()
            .is_some_and(|current| same_release(&current, &candidate));
        match release_plan(&view_now, same) {
            AttemptPlan::Replay => {
                local_error.set(None);
                pending.set(true);
                let mut s = release_res;
                s.restart();
            }
            AttemptPlan::Blocked => {
                local_error.set(Some((
                    None,
                    QualityError::Invalid(
                        "Retry the submitted release first. Your newer reason is still here."
                            .into(),
                    ),
                )));
            }
            AttemptPlan::Mint => match mint_key("release") {
                Some(key) => {
                    local_error.set(None);
                    release_attempt.set(Some(ReleaseAttempt { key, ..candidate }));
                    pending.set(true);
                    let mut s = release_res;
                    s.restart();
                }
                None => local_error.set(Some((None, unavailable_key()))),
            },
        }
    });
    let on_cancel = Callback::new(move |action: Option<String>| {
        if *pending.read() {
            return;
        }
        let Some(hold_id) = selected.read().clone() else {
            return;
        };
        let detail_now = match (*detail_res.read()).clone() {
            Some(Ok(Some(detail))) => detail,
            _ => return,
        };
        let view_now = cancel_view_for(
            cancel_attempt.read().as_ref(),
            (*cancel_res.read()).as_ref(),
            *cedits.read(),
        );
        if matches!(view_now, CancelView::Sending) {
            return;
        }
        let action = action.or_else(|| cancel_choice.read().clone());
        let built = build_cancel(
            &detail_now.hold,
            action.as_deref(),
            &cancel_reason.read(),
        );
        let input = match built {
            Ok(input) => input,
            Err((field, error)) => {
                local_error.set(Some((field, error)));
                return;
            }
        };
        let candidate = CancelAttempt {
            config: cancel_config.clone(),
            hold_id,
            input,
            key: String::new(),
            edits: *cedits.read(),
        };
        let same = cancel_attempt
            .read()
            .clone()
            .is_some_and(|current| same_cancel(&current, &candidate));
        match cancel_plan(&view_now, same) {
            AttemptPlan::Replay => {
                local_error.set(None);
                pending.set(true);
                let mut s = cancel_res;
                s.restart();
            }
            AttemptPlan::Blocked => {
                local_error.set(Some((
                    None,
                    QualityError::Invalid(
                        "Retry the submitted cancellation first. Your newer reason is still here."
                            .into(),
                    ),
                )));
            }
            AttemptPlan::Mint => match mint_key("cancel") {
                Some(key) => {
                    local_error.set(None);
                    cancel_attempt.set(Some(CancelAttempt { key, ..candidate }));
                    pending.set(true);
                    let mut s = cancel_res;
                    s.restart();
                }
                None => local_error.set(Some((None, unavailable_key()))),
            },
        }
    });
    let on_retry_inspect = Callback::new(move |_: ()| {
        let view_now = view_for(
            inspect_attempt.read().as_ref(),
            (*inspect_res.read()).as_ref(),
            *edits.read(),
        );
        if inspect_attempt.read().is_some()
            && retry_ready(*pending.read(), matches!(view_now, View::Uncertain(_)))
        {
            local_error.set(None);
            pending.set(true);
            let mut s = inspect_res;
            s.restart();
        }
    });
    let on_retry_release = Callback::new(move |_: ()| {
        let view_now = release_view_for(
            release_attempt.read().as_ref(),
            (*release_res.read()).as_ref(),
            *redits.read(),
        );
        if release_attempt.read().is_some()
            && retry_ready(*pending.read(), matches!(view_now, ReleaseView::Uncertain(_)))
        {
            local_error.set(None);
            pending.set(true);
            let mut s = release_res;
            s.restart();
        }
    });
    let on_retry_cancel = Callback::new(move |_: ()| {
        let view_now = cancel_view_for(
            cancel_attempt.read().as_ref(),
            (*cancel_res.read()).as_ref(),
            *cedits.read(),
        );
        if cancel_attempt.read().is_some()
            && retry_ready(*pending.read(), matches!(view_now, CancelView::Uncertain(_)))
        {
            local_error.set(None);
            pending.set(true);
            let mut s = cancel_res;
            s.restart();
        }
    });
    let ws_snapshot = (*ws_res.read())
        .clone()
        .and_then(|(stamp, outcome)| (stamp == flight_stamp(&bound.read())).then_some(outcome));
    let detail_snapshot = (*detail_res.read()).clone();
    let inspect_view_now = view_for(
        inspect_attempt.read().as_ref(),
        (*inspect_res.read()).as_ref(),
        *edits.read(),
    );
    let release_view_now = release_view_for(
        release_attempt.read().as_ref(),
        (*release_res.read()).as_ref(),
        *redits.read(),
    );
    let cancel_view_now = cancel_view_for(
        cancel_attempt.read().as_ref(),
        (*cancel_res.read()).as_ref(),
        *cedits.read(),
    );
    let cancel_reason_now = cancel_reason.read().clone();
    let cancel_choice_now = cancel_choice.read().clone();
    let selected_now = selected.read().clone();
    let evidence_now = evidence.read().clone();
    let reason_now = reason.read().clone();
    let choice_now = choice.read().clone();
    let values_now = values.read().clone();
    let pending_now = *pending.read();
    let local_now = local_error.read().clone();
    let derived_now = match &detail_snapshot {
        Some(Ok(Some(detail))) => derived_preview(&detail.spec_metrics, &values_now),
        _ => None,
    };
    rsx! {
        div { class: "q-root", style: "{CSS}",
            main { class: "q-card", aria_label: "Quality holds",
                h1 { class: "q-title", "Quality holds" }
                match &ws_snapshot {
                    None => rsx! {
                        p { class: "q-muted", role: "status", "Loading quality holds…" }
                        if selected_now.is_some() {
                            button {
                                class: "q-btn-ghost",
                                type: "button",
                                onclick: move |_| on_back.call(()),
                                "All holds"
                            }
                        }
                    },
                    Some(Err(error)) => rsx! {
                        div { class: "q-load-error", role: "alert",
                            p { "{error.message()}" }
                            if error.load_retryable() {
                                button {
                                    class: "q-btn",
                                    type: "button",
                                    onclick: move |_| {
                                        let mut r = ws_res;
                                        r.restart();
                                    },
                                    "Retry"
                                }
                            }
                            if selected_now.is_some() {
                                button {
                                    class: "q-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        on_back.call(());
                                        let mut w = ws_res;
                                        w.restart();
                                    },
                                    "All holds"
                                }
                            }
                        }
                    },
                    Some(Ok(workspace)) => rsx! {
                        if selected_now.is_none() {
                            p { class: "q-muted",
                                "{workspace.holds.len()} holds · {workspace.stock.len()} stock balances · {workspace.lots.len()} lots · {workspace.specifications.len()} specifications"
                            }
                            if workspace.holds.is_empty() {
                                p { class: "q-muted", "No quality holds are open in this workspace." }
                            }
                            for hold in workspace.holds.clone() {
                                div { class: "q-hold", key: "{hold.id}",
                                    h2 { "{hold_name(&hold)}" }
                                    p { class: "q-muted",
                                        "{status_label(&hold.status)} · Due {hold.due_date} · {hold.warehouse_name}"
                                    }
                                    if let Some(result) = &hold.last_result {
                                        p { class: "q-muted", "Last result: {result_label(result)}" }
                                    }
                                    p { class: "q-note", "{hold.next_action}" }
                                    button {
                                        class: "q-btn",
                                        type: "button",
                                        disabled: pending_now,
                                        onclick: move |_| on_open.call(hold.id.clone()),
                                        "Open hold"
                                    }
                                }
                            }
                        }
                        if selected_now.is_some() {
                            match &detail_snapshot {
                                None => rsx! {
                                    p { class: "q-muted", role: "status", "Loading quality hold…" }
                                    button {
                                        class: "q-btn-ghost",
                                        type: "button",
                                        onclick: move |_| on_back.call(()),
                                        "All holds"
                                    }
                                },
                                Some(Err(error)) => rsx! {
                                    div { class: "q-load-error", role: "alert",
                                        p { "{error.message()}" }
                                        if error.load_retryable() {
                                            button {
                                                class: "q-btn",
                                                type: "button",
                                                onclick: move |_| {
                                                    let mut r = detail_res;
                                                    r.restart();
                                                },
                                                "Retry"
                                            }
                                        }
                                        button {
                                            class: "q-btn-ghost",
                                            type: "button",
                                            onclick: move |_| on_back.call(()),
                                            "All holds"
                                        }
                                    }
                                },
                                Some(Ok(None)) => rsx! {
                                    p { class: "q-muted", "Select a hold to continue." }
                                    button {
                                        class: "q-btn-ghost",
                                        type: "button",
                                        onclick: move |_| on_back.call(()),
                                        "All holds"
                                    }
                                },
                                Some(Ok(Some(detail))) => rsx! {
                                    {
                                        detail_element(
                                            detail.clone(),
                                            evidence_now.clone(),
                                            reason_now.clone(),
                                            values_now.clone(),
                                            choice_now.clone(),
                                            pending_now,
                                            local_now.clone(),
                                            &inspect_view_now,
                                            &release_view_now,
                                            &cancel_view_now,
                                            cancel_reason_now.clone(),
                                            cancel_choice_now.clone(),
                                            derived_now,
                                            evidence,
                                            reason,
                                            choice,
                                            values,
                                            edits,
                                            redits,
                                            cedits,
                                            cancel_reason,
                                            cancel_choice,
                                            on_back,
                                            on_inspect,
                                            on_release,
                                            on_cancel,
                                            on_retry_inspect,
                                            on_retry_release,
                                            on_retry_cancel,
                                            on_reload,
                                        )
                                    }
                                },
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn cancel_outcome(
    view: &CancelView,
    pending_now: bool,
    on_retry_cancel: Callback<()>,
    on_reload: Callback<()>,
) -> Element {
    match view {
        CancelView::Ready => rsx! {},
        CancelView::Sending => rsx! {
            p { class: "q-muted", role: "status", "Recording cancellation…" }
        },
        CancelView::Uncertain(error) => rsx! {
            div { class: "q-load-error", role: "alert",
                p { "{error.message()}" }
                button {
                    class: "q-btn",
                    type: "button",
                    disabled: pending_now,
                    onclick: move |_| on_retry_cancel.call(()),
                    "Retry cancellation"
                }
            }
        },
        CancelView::Failed(error) => rsx! {
            p { class: "q-error", role: "alert", "{error.message()}" }
            if failed_can_reload(error) {
                button {
                    class: "q-btn-ghost",
                    type: "button",
                    onclick: move |_| on_reload.call(()),
                    "Reload hold"
                }
            }
        },
        CancelView::Recorded(receipt, settled) => rsx! {
            div { role: "status",
                p { "Cancellation recorded: hold is now {status_label(&receipt.status)} (version {receipt.version})." }
                if *settled {
                    button {
                        class: "q-btn-ghost",
                        type: "button",
                        onclick: move |_| on_reload.call(()),
                        "Reload hold"
                    }
                }
            }
        },
    }
}

#[allow(clippy::too_many_arguments)]
#[allow(non_snake_case)]
fn detail_element(
    detail: Detail,
    evidence_now: String,
    reason_now: String,
    values_now: BTreeMap<String, String>,
    choice_now: Option<String>,
    pending_now: bool,
    local_now: Option<(Option<Field>, QualityError)>,
    inspect_view: &View,
    release_view: &ReleaseView,
    cancel_view: &CancelView,
    cancel_reason_now: String,
    cancel_choice_now: Option<String>,
    derived_now: Option<&'static str>,
    mut evidence: Signal<String>,
    mut reason: Signal<String>,
    mut choice: Signal<Option<String>>,
    mut values: Signal<BTreeMap<String, String>>,
    mut edits: Signal<u64>,
    mut redits: Signal<u64>,
    mut cedits: Signal<u64>,
    mut cancel_reason: Signal<String>,
    mut cancel_choice: Signal<Option<String>>,
    on_back: Callback<()>,
    on_inspect: Callback<()>,
    on_release: Callback<()>,
    on_cancel: Callback<Option<String>>,
    on_retry_inspect: Callback<()>,
    on_retry_release: Callback<()>,
    on_retry_cancel: Callback<()>,
    on_reload: Callback<()>,
) -> Element {
    let local_field = local_now.as_ref().and_then(|(field, _)| *field);
    let evidence_by = field_error(local_field, Field::Evidence).unwrap_or("");
    let measurements_by = field_error(local_field, Field::Measurements).unwrap_or("");
    let result_by = field_error(local_field, Field::Result).unwrap_or("");
    let reason_by = field_error(local_field, Field::Reason).unwrap_or("");
    let action_by = field_error(local_field, Field::Action).unwrap_or("");
    let cancel_reason_by = field_error(local_field, Field::CancelReason).unwrap_or("");
    rsx! {
        section { aria_label: "Quality hold detail",
            button {
                class: "q-btn-ghost",
                type: "button",
                onclick: move |_| on_back.call(()),
                "All holds"
            }
            h2 { class: "q-title", "{hold_name(&detail.hold)}" }
            p { class: "q-muted",
                "{status_label(&detail.hold.status)} · Due {detail.hold.due_date} · Version {detail.hold.version} · {detail.hold.warehouse_name}"
            }
            p { "Reason: {detail.hold.reason}" }
            if let Some(held) = detail.hold.held_quantity_milli {
                p { class: "q-muted",
                    "Held quantity: {quantity_text(held)} {detail.hold.product_unit}"
                }
            }
            if let Some(result) = &detail.hold.last_result {
                p { class: "q-muted", "Last result: {result_label(result)}" }
            }
            if let Some(lot) = &detail.hold.lot_code {
                p { class: "q-muted", "Lot: {lot}" }
            }
            if let Some(serial) = &detail.hold.serial_number {
                p { class: "q-muted", "Serial: {serial}" }
            }
            if let Some(expiry) = &detail.hold.expiry_date {
                p { class: "q-muted", "Expiry: {expiry}" }
            }
            p { class: "q-note", "{detail.hold.next_action}" }
            if let Some((_, error)) = &local_now {
                p { class: "q-error", id: "{LOCAL_ERROR_ID}", role: "alert", "{error.message()}" }
            }
            if detail.hold.decision.can_inspect {
                section { class: "q-panel", aria_label: "Record inspection",
                    h3 { "Record inspection" }
                    if !detail.spec_metrics.is_empty() {
                        for metric in detail.spec_metrics.clone() {
                            label { class: "q-label",
                                "{metric.label} ({metric.unit})"
                                if !bound_hint(&metric).is_empty() {
                                    span { class: "q-note", " — {bound_hint(&metric)}" }
                                }
                                input {
                                    class: "q-input",
                                    type: "number",
                                    step: "any",
                                    aria_invalid: if measurements_by.is_empty() { "false" } else { "true" },
                                    aria_describedby: "{measurements_by}",
                                    value: "{values_now.get(&metric.id).cloned().unwrap_or_default()}",
                                    oninput: move |event| {
                                        let mut next = values.read().clone();
                                        next.insert(metric.id.clone(), event.value());
                                        values.set(next);
                                        let bumped = edits.read().saturating_add(1);
                                        edits.set(bumped);
                                    },
                                }
                            }
                        }
                        match derived_now {
                            Some(result) => rsx! {
                                p { role: "status", "Result from limits: {result_label(result)}" }
                            },
                            None => rsx! {
                                p { class: "q-note", "Complete every measurement to preview the result." }
                            },
                        }
                    }
                    if detail.spec_metrics.is_empty() {
                        div { role: "group", aria_label: "Inspection result",
                            button {
                                class: "q-btn-ghost q-choice",
                                type: "button",
                                aria_describedby: "{result_by}",
                                aria_pressed: if choice_now.as_deref() == Some("pass") { "true" } else { "false" },
                                onclick: move |_| {
                                    choice.set(Some("pass".to_owned()));
                                    let bumped = edits.read().saturating_add(1);
                                    edits.set(bumped);
                                },
                                "Pass"
                            }
                            button {
                                class: "q-btn-ghost q-choice",
                                type: "button",
                                aria_describedby: "{result_by}",
                                aria_pressed: if choice_now.as_deref() == Some("fail") { "true" } else { "false" },
                                onclick: move |_| {
                                    choice.set(Some("fail".to_owned()));
                                    let bumped = edits.read().saturating_add(1);
                                    edits.set(bumped);
                                },
                                "Fail"
                            }
                        }
                    }
                    label { class: "q-label", "Evidence"
                        input {
                            class: "q-input",
                            type: "text",
                            aria_invalid: if evidence_by.is_empty() { "false" } else { "true" },
                            aria_describedby: "{evidence_by}",
                            value: "{evidence_now}",
                            oninput: move |event| {
                                evidence.set(event.value());
                                let bumped = edits.read().saturating_add(1);
                                edits.set(bumped);
                            },
                        }
                    }
                    match inspect_view {
                        View::Ready => rsx! {},
                        View::Sending => rsx! {
                            p { class: "q-muted", role: "status", "Recording inspection…" }
                        },
                        View::Uncertain(error) => rsx! {
                            div { class: "q-load-error", role: "alert",
                                p { "{error.message()}" }
                                button {
                                    class: "q-btn",
                                    type: "button",
                                    disabled: pending_now,
                                    onclick: move |_| on_retry_inspect.call(()),
                                    "Retry inspection"
                                }
                            }
                        },
                        View::Failed(error) => rsx! {
                            p { class: "q-error", role: "alert", "{error.message()}" }
                            if failed_can_reload(error) {
                                button {
                                    class: "q-btn-ghost",
                                    type: "button",
                                    onclick: move |_| on_reload.call(()),
                                    "Reload hold"
                                }
                            }
                        },
                        View::Recorded(receipt, settled) => rsx! {
                            div { role: "status",
                                p { "Inspection recorded: {result_label(&receipt.result)} — hold is now {status_label(&receipt.status)} (version {receipt.version})." }
                                if *settled {
                                    button {
                                        class: "q-btn-ghost",
                                        type: "button",
                                        onclick: move |_| on_reload.call(()),
                                        "Reload hold"
                                    }
                                }
                            }
                        },
                    }
                    button {
                        class: "q-btn",
                        type: "button",
                        disabled: pending_now,
                        onclick: move |_| on_inspect.call(()),
                        "Record inspection"
                    }
                }
            }
            if detail.hold.decision.can_release {
                section { class: "q-panel", aria_label: "Release hold",
                    h3 { "Release hold" }
                    label { class: "q-label", "Release reason"
                        input {
                            class: "q-input",
                            type: "text",
                            aria_invalid: if reason_by.is_empty() { "false" } else { "true" },
                            aria_describedby: "{reason_by}",
                            value: "{reason_now}",
                            oninput: move |event| {
                                reason.set(event.value());
                                let bumped = redits.read().saturating_add(1);
                                redits.set(bumped);
                            },
                        }
                    }
                    match release_view {
                        ReleaseView::Ready => rsx! {},
                        ReleaseView::Sending => rsx! {
                            p { class: "q-muted", role: "status", "Releasing hold…" }
                        },
                        ReleaseView::Uncertain(error) => rsx! {
                            div { class: "q-load-error", role: "alert",
                                p { "{error.message()}" }
                                button {
                                    class: "q-btn",
                                    type: "button",
                                    disabled: pending_now,
                                    onclick: move |_| on_retry_release.call(()),
                                    "Retry release"
                                }
                            }
                        },
                        ReleaseView::Failed(error) => rsx! {
                            p { class: "q-error", role: "alert", "{error.message()}" }
                            if failed_can_reload(error) {
                                button {
                                    class: "q-btn-ghost",
                                    type: "button",
                                    onclick: move |_| on_reload.call(()),
                                    "Reload hold"
                                }
                            }
                        },
                        ReleaseView::Recorded(receipt, settled) => rsx! {
                            div { role: "status",
                                p { "Hold released (version {receipt.version})." }
                                if *settled {
                                    button {
                                        class: "q-btn-ghost",
                                        type: "button",
                                        onclick: move |_| on_reload.call(()),
                                        "Reload hold"
                                    }
                                }
                            }
                        },
                    }
                    button {
                        class: "q-btn",
                        type: "button",
                        disabled: pending_now,
                        onclick: move |_| on_release.call(()),
                        "Release hold"
                    }
                }
            }
            if detail.hold.decision.can_cancel {
                section { class: "q-panel", aria_label: "Request cancellation",
                    h3 { "Request cancellation" }
                    p { class: "q-note", "Use only for an uninspected hold created in error. Stock remains quarantined until another Quality manager approves. An inspected hold must follow quality disposition." }
                    label { class: "q-label", "Why was this hold incorrect?"
                        input {
                            class: "q-input",
                            type: "text",
                            aria_invalid: if cancel_reason_by.is_empty() { "false" } else { "true" },
                            aria_describedby: "{cancel_reason_by}",
                            value: "{cancel_reason_now}",
                            oninput: move |event| {
                                cancel_reason.set(event.value());
                                let bumped = cedits.read().saturating_add(1);
                                cedits.set(bumped);
                            },
                        }
                    }
                    { cancel_outcome(cancel_view, pending_now, on_retry_cancel, on_reload) }
                    button {
                        class: "q-btn",
                        type: "button",
                        disabled: pending_now,
                        onclick: move |_| on_cancel.call(Some("request".to_owned())),
                        "Request cancellation"
                    }
                }
            }
            if detail.hold.decision.can_review_cancellation {
                section { class: "q-panel", aria_label: "Review cancellation",
                    h3 { "Review cancellation" }
                    p { class: "q-note", "Approval removes this hold only; other holds and reservations remain in force." }
                    div { role: "group", aria_label: "Cancellation decision",
                        button {
                            class: "q-btn-ghost q-choice",
                            type: "button",
                            aria_describedby: "{action_by}",
                            aria_pressed: if cancel_choice_now.as_deref() == Some("reject") { "true" } else { "false" },
                            onclick: move |_| {
                                cancel_choice.set(Some("reject".to_owned()));
                                let bumped = cedits.read().saturating_add(1);
                                cedits.set(bumped);
                            },
                            "Reject — retain quarantine"
                        }
                        button {
                            class: "q-btn-ghost q-choice",
                            type: "button",
                            aria_describedby: "{action_by}",
                            aria_pressed: if cancel_choice_now.as_deref() == Some("approve") { "true" } else { "false" },
                            onclick: move |_| {
                                cancel_choice.set(Some("approve".to_owned()));
                                let bumped = cedits.read().saturating_add(1);
                                cedits.set(bumped);
                            },
                            "Approve cancellation"
                        }
                    }
                    label { class: "q-label", "Independent evidence and reason"
                        input {
                            class: "q-input",
                            type: "text",
                            aria_invalid: if cancel_reason_by.is_empty() { "false" } else { "true" },
                            aria_describedby: "{cancel_reason_by}",
                            value: "{cancel_reason_now}",
                            oninput: move |event| {
                                cancel_reason.set(event.value());
                                let bumped = cedits.read().saturating_add(1);
                                cedits.set(bumped);
                            },
                        }
                    }
                    { cancel_outcome(cancel_view, pending_now, on_retry_cancel, on_reload) }
                    button {
                        class: "q-btn",
                        type: "button",
                        disabled: pending_now,
                        onclick: move |_| on_cancel.call(None),
                        "Record cancellation decision"
                    }
                }
            }
            section { aria_label: "Inspection history",
                h3 { "Inspections" }
                if detail.inspections.is_empty() {
                    p { class: "q-muted", "No inspections recorded yet." }
                }
                for inspection in detail.inspections.clone() {
                    div { class: "q-hold", key: "{inspection.id}",
                        p {
                            strong { "{result_label(&inspection.result)}" }
                            " — {inspection.evidence}"
                        }
                        p { class: "q-note",
                            "Inspected by {inspection.inspected_by} · Reviewed version {inspection.reviewed_version}"
                        }
                    }
                }
                if !detail.measurements.is_empty() {
                    h3 { "Measurements" }
                    for measurement in detail.measurements.clone() {
                        p { key: "{measurement.id}",
                            "{measurement.label}: {measurement.measured_value} {measurement.unit} — {passed_label(measurement.passed)}"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityRoute<T: Transport + Send + Sync + 'static>(
    transport: T,
    base_url: String,
    holding_slug: String,
    origin: Option<String>,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
) -> Element {
    let mut memo = use_signal(|| None::<(String, Arc<dyn QualityPort>)>);
    let stamp = route_stamp(
        &base_url,
        &holding_slug,
        origin.as_deref(),
        &headers,
        &context,
        context_user.as_deref(),
    );
    match route_config(&base_url, &holding_slug, origin.as_deref()) {
        Some(config) => {
            let held_port = memo.peek().clone();
            let port = match held_port {
                Some((held, port)) if held == stamp => port,
                _ => {
                    let mut http = HttpQualityPort::new(transport).with_headers(headers);
                    if let Some(context) = context {
                        http = http.with_context(context);
                    }
                    if let Some(user_id) = context_user {
                        http = http.with_context_user(user_id);
                    }
                    let made: Arc<dyn QualityPort> = Arc::new(http);
                    memo.set(Some((stamp.clone(), made.clone())));
                    made
                }
            };
            QualityScreen(port, config)
        }
        None => rsx! {
            div { class: "q-root", style: "{CSS}",
                main { class: "q-card", aria_label: "Quality holds", role: "alert",
                    h1 { class: "q-title", "Not found" }
                    p { class: "q-muted", "This page is not available." }
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use erpx_client::wire::valid_command_key;

    use super::{
        Attempt, AttemptPlan, CancelAttempt, CancelView, Field, LOCAL_ERROR_ID, ReleaseAttempt,
        ReleaseView, ScreenPort, View, attempt_plan, bound_hint, build_cancel, build_inspection,
        build_release, cancel_plan, cancel_view_for, context_scope, derived_preview,
        failed_can_reload, field_error, flight_stamp, guard, guard_none, is_uncertain, mint_key,
        passed_label, quantity_text, release_plan, release_view_for, result_label, retry_ready,
        route_config, route_stamp, same_cancel, same_inspection, same_release, settle_ready,
        stamp_guard, status_label, view_for,
    };
    use crate::port::{
        CancelInput, CancelReceipt, Config, Decision, Detail, Hold, InspectionInput,
        InspectionReceipt, MeasurementInput, Metric, QualityError, QualityPort, ReleaseInput,
        ReleaseReceipt, Workspace,
    };

    fn hold(version: i64, can_inspect: bool, can_release: bool) -> Hold {
        Hold {
            id: "hold-1".into(),
            warehouse_id: "wh-1".into(),
            product_id: "prod-1".into(),
            lot_id: Some("lot-1".into()),
            product_name: "Widget".into(),
            product_unit: "pcs".into(),
            tracking_mode: "lot".into(),
            warehouse_name: "Main warehouse".into(),
            lot_code: Some("LOT-9".into()),
            serial_number: None,
            expiry_date: Some("2027-01-31".into()),
            reason: "Supplier damage reported".into(),
            due_date: "2026-12-20".into(),
            status: "held".into(),
            version,
            created_by: "user-1".into(),
            last_inspector: None,
            last_result: None,
            spec_id: Some("spec-1".into()),
            spec_version: Some(2),
            quantity_scope: "lot".into(),
            held_quantity_milli: Some(12500),
            eligible_count: 2,
            decision: Decision {
                can_inspect,
                can_release,
                can_cancel: true,
                can_review_cancellation: false,
                can_disposition: false,
            },
            next_action: "Record an independent inspection".into(),
        }
    }

    fn metric() -> Metric {
        Metric {
            id: "metric-1".into(),
            spec_id: Some("spec-1".into()),
            code: "temp".into(),
            label: "Temperature".into(),
            unit: "C".into(),
            minimum: Some("2.5".into()),
            maximum: Some("8".into()),
            ordinal: 1,
        }
    }

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    fn sample_input() -> InspectionInput {
        InspectionInput {
            expected_version: 3,
            evidence: "Temperature recorded at intake".into(),
            result: None,
            measurements: vec![MeasurementInput {
                metric_id: "metric-1".into(),
                value: "5.0".into(),
            }],
        }
    }

    fn attempt(input: InspectionInput) -> Attempt {
        Attempt {
            config: Config::new("https://acme.example.test", "acme")
                .with_origin("https://acme.example.test"),
            hold_id: "hold-1".into(),
            input,
            key: "quality-inspect-key-1".into(),
            edits: 2,
        }
    }

    fn receipt() -> InspectionReceipt {
        InspectionReceipt {
            id: "hold-1".into(),
            status: "awaiting_release".into(),
            result: "pass".into(),
            version: 4,
        }
    }

    #[test]
    fn build_inspection_with_metrics_uses_hold_version_and_omits_result() {
        let built = build_inspection(
            &hold(3, true, false),
            &[metric()],
            "  Temperature recorded at intake  ",
            Some("fail"),
            &values(&[("metric-1", "5.0")]),
        )
        .unwrap();
        assert_eq!(built.expected_version, 3);
        assert_eq!(built.evidence, "Temperature recorded at intake");
        assert_eq!(built.result, None);
        assert_eq!(built.measurements.len(), 1);
        assert_eq!(built.measurements[0].metric_id, "metric-1");
        assert_eq!(built.measurements[0].value, "5.0");
    }

    #[test]
    fn build_inspection_without_metrics_requires_choice() {
        let missing = build_inspection(
            &hold(3, true, false),
            &[],
            "Visual inspection evidence",
            None,
            &BTreeMap::new(),
        )
        .unwrap_err();
        assert_eq!(missing.0, Some(Field::Result));

        let bogus = build_inspection(
            &hold(3, true, false),
            &[],
            "Visual inspection evidence",
            Some("maybe"),
            &BTreeMap::new(),
        )
        .unwrap_err();
        assert_eq!(bogus.0, Some(Field::Result));

        let chosen = build_inspection(
            &hold(3, true, false),
            &[],
            "Visual inspection evidence",
            Some("pass"),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(chosen.result.as_deref(), Some("pass"));
        assert!(chosen.measurements.is_empty());
    }

    #[test]
    fn build_inspection_reports_evidence_and_measurement_fields() {
        let short_evidence = build_inspection(
            &hold(3, true, false),
            &[metric()],
            "no",
            None,
            &values(&[("metric-1", "5")]),
        )
        .unwrap_err();
        assert_eq!(short_evidence.0, Some(Field::Evidence));

        let missing_value = build_inspection(
            &hold(3, true, false),
            &[metric()],
            "Temperature recorded at intake",
            None,
            &BTreeMap::new(),
        )
        .unwrap_err();
        assert_eq!(missing_value.0, Some(Field::Measurements));

        let bad_value = build_inspection(
            &hold(3, true, false),
            &[metric()],
            "Temperature recorded at intake",
            None,
            &values(&[("metric-1", "abc")]),
        )
        .unwrap_err();
        assert_eq!(bad_value.0, Some(Field::Measurements));
    }

    #[test]
    fn build_release_trims_and_validates() {
        let built = build_release(&hold(4, false, true), "  Passed inspection, release  ").unwrap();
        assert_eq!(built.expected_version, 4);
        assert_eq!(built.reason, "Passed inspection, release");

        let short = build_release(&hold(4, false, true), "no").unwrap_err();
        assert_eq!(short.0, Some(Field::Reason));
        assert!(matches!(short.1, QualityError::Invalid(_)));
    }

    #[test]
    fn build_cancel_trims_and_validates_each_action() {
        let built = build_cancel(
            &hold(4, false, false),
            Some("request"),
            "  Hold created in error  ",
        )
        .unwrap();
        assert_eq!(built.expected_version, 4);
        assert_eq!(built.action, "request");
        assert_eq!(built.reason, "Hold created in error");

        let review = build_cancel(&hold(5, false, false), Some("approve"), "Duplicate hold reported")
            .unwrap();
        assert_eq!(review.action, "approve");

        let missing = build_cancel(&hold(4, false, false), None, "Hold created in error")
            .unwrap_err();
        assert_eq!(missing.0, Some(Field::Action));
        assert!(matches!(missing.1, QualityError::Invalid(_)));

        let bogus = build_cancel(&hold(4, false, false), Some("sideways"), "Hold created in error")
            .unwrap_err();
        assert_eq!(bogus.0, Some(Field::Action));

        let short = build_cancel(&hold(4, false, false), Some("request"), "no").unwrap_err();
        assert_eq!(short.0, Some(Field::CancelReason));
    }

    #[test]
    fn cancel_view_and_plan_mirror_release() {
        let want = CancelAttempt {
            config: Config::new("https://acme.example.test", "acme")
                .with_origin("https://acme.example.test"),
            hold_id: "hold-1".into(),
            input: CancelInput {
                expected_version: 4,
                action: "request".into(),
                reason: "Hold created in error".into(),
            },
            key: "quality-cancel-key-1".into(),
            edits: 1,
        };
        let recorded = CancelReceipt {
            id: "hold-1".into(),
            hold_id: "hold-1".into(),
            cancellation_id: "quality-cancel-quality-cancel-key-1".into(),
            status: "cancel_pending".into(),
            version: 5,
        };
        assert_eq!(
            cancel_view_for(Some(&want), Some(&Ok(Some(recorded.clone()))), 1),
            CancelView::Recorded(recorded, true)
        );
        assert_eq!(cancel_view_for(None, None, 0), CancelView::Ready);
        let uncertain = CancelView::Uncertain(QualityError::Unavailable("down".into()));
        assert_eq!(cancel_plan(&uncertain, true), AttemptPlan::Replay);
        assert_eq!(cancel_plan(&uncertain, false), AttemptPlan::Blocked);
        let unknown = QualityError::Unknown("may have been recorded".into());
        assert!(is_uncertain(&unknown));
        let unknown_view = cancel_view_for(Some(&want), Some(&Err(unknown.clone())), 1);
        assert_eq!(unknown_view, CancelView::Uncertain(unknown));
        assert_eq!(cancel_plan(&unknown_view, true), AttemptPlan::Replay);
        assert_eq!(cancel_plan(&unknown_view, false), AttemptPlan::Blocked);
        assert_eq!(cancel_plan(&CancelView::Sending, true), AttemptPlan::Blocked);
        let same = CancelAttempt {
            key: "quality-cancel-key-9".into(),
            ..want.clone()
        };
        assert!(same_cancel(&want, &same));
        let mut changed = want.clone();
        changed.input.action = "approve".into();
        assert!(!same_cancel(&want, &changed));
    }

    #[test]
    fn view_for_covers_ready_sending_recorded_and_failed() {
        let want = attempt(sample_input());
        assert_eq!(view_for(None, None, 0), View::Ready);
        assert_eq!(view_for(Some(&want), None, 2), View::Sending);
        assert_eq!(view_for(Some(&want), Some(&Ok(None)), 2), View::Sending);
        assert_eq!(
            view_for(Some(&want), Some(&Ok(Some(receipt()))), 2),
            View::Recorded(receipt(), true)
        );
        assert_eq!(
            view_for(Some(&want), Some(&Ok(Some(receipt()))), 3),
            View::Recorded(receipt(), false)
        );
        let uncertain = QualityError::Unavailable("Quality service is unavailable.".into());
        assert_eq!(
            view_for(Some(&want), Some(&Err(uncertain.clone())), 2),
            View::Uncertain(uncertain)
        );
        let failed = QualityError::Conflict("The quality hold changed.".into());
        assert_eq!(
            view_for(Some(&want), Some(&Err(failed.clone())), 2),
            View::Failed(failed)
        );
    }

    #[test]
    fn attempt_plan_replay_mint_and_blocked() {
        let uncertain = View::Uncertain(QualityError::Unavailable("down".into()));
        assert_eq!(attempt_plan(&uncertain, true), AttemptPlan::Replay);
        assert_eq!(attempt_plan(&uncertain, false), AttemptPlan::Blocked);
        assert_eq!(attempt_plan(&View::Sending, true), AttemptPlan::Blocked);
        assert_eq!(attempt_plan(&View::Ready, false), AttemptPlan::Mint);
        assert_eq!(
            attempt_plan(&View::Failed(QualityError::Invalid("bad".into())), false),
            AttemptPlan::Mint
        );
        assert_eq!(
            attempt_plan(&View::Recorded(receipt(), true), false),
            AttemptPlan::Mint
        );
        assert_eq!(
            attempt_plan(&View::Recorded(receipt(), true), true),
            AttemptPlan::Replay
        );
        assert_eq!(
            attempt_plan(&View::Recorded(receipt(), false), true),
            AttemptPlan::Replay
        );
    }

    #[test]
    fn unknown_ack_is_uncertain_and_origin_change_breaks_sameness() {
        let unknown = QualityError::Unknown("may have been recorded".into());
        assert!(is_uncertain(&unknown));
        assert!(!is_uncertain(&QualityError::Conflict("changed".into())));
        assert!(!is_uncertain(&QualityError::Invalid("bad".into())));
        let want = attempt(sample_input());
        let unknown_view = view_for(Some(&want), Some(&Err(unknown.clone())), 2);
        assert_eq!(unknown_view, View::Uncertain(unknown.clone()));
        assert_eq!(attempt_plan(&unknown_view, true), AttemptPlan::Replay);
        assert_eq!(attempt_plan(&unknown_view, false), AttemptPlan::Blocked);
        let mut other_origin = attempt(sample_input());
        other_origin.config.origin = Some("https://other.example.test".into());
        assert!(!same_inspection(&want, &other_origin));
        let release_want = ReleaseAttempt {
            config: Config::new("https://acme.example.test", "acme")
                .with_origin("https://acme.example.test"),
            hold_id: "hold-1".into(),
            input: ReleaseInput {
                expected_version: 4,
                reason: "Passed inspection, release".into(),
            },
            key: "quality-release-key-1".into(),
            edits: 1,
        };
        let release_unknown =
            release_view_for(Some(&release_want), Some(&Err(unknown.clone())), 1);
        assert_eq!(release_unknown, ReleaseView::Uncertain(unknown));
        assert_eq!(
            release_plan(&release_unknown, false),
            AttemptPlan::Blocked
        );
        let mut release_other_origin = release_want.clone();
        release_other_origin.config.origin = Some("https://other.example.test".into());
        assert!(!same_release(&release_want, &release_other_origin));
    }

    #[test]
    fn same_inspection_compares_hold_slug_and_input() {
        let left = attempt(sample_input());
        assert!(same_inspection(&left, &attempt(sample_input())));
        let mut other_evidence = sample_input();
        other_evidence.evidence = "Different evidence text".into();
        assert!(!same_inspection(&left, &attempt(other_evidence)));
        let mut other_hold = attempt(sample_input());
        other_hold.hold_id = "hold-2".into();
        assert!(!same_inspection(&left, &other_hold));
        let mut other_slug = attempt(sample_input());
        other_slug.config.holding_slug = "northstar".into();
        assert!(!same_inspection(&left, &other_slug));
    }

    #[test]
    fn release_view_and_plan_mirror_inspection() {
        let want = ReleaseAttempt {
            config: Config::new("https://acme.example.test", "acme")
                .with_origin("https://acme.example.test"),
            hold_id: "hold-1".into(),
            input: ReleaseInput {
                expected_version: 4,
                reason: "Passed inspection, release".into(),
            },
            key: "quality-release-key-1".into(),
            edits: 1,
        };
        let recorded = ReleaseReceipt {
            id: "hold-1".into(),
            status: "released".into(),
            version: 5,
        };
        assert_eq!(
            release_view_for(Some(&want), Some(&Ok(Some(recorded.clone()))), 1),
            super::ReleaseView::Recorded(recorded, true)
        );
        assert_eq!(
            release_view_for(Some(&want), Some(&Ok(Some(ReleaseReceipt {
                id: "hold-1".into(),
                status: "released".into(),
                version: 5,
            }))), 2),
            super::ReleaseView::Recorded(
                ReleaseReceipt {
                    id: "hold-1".into(),
                    status: "released".into(),
                    version: 5,
                },
                false
            )
        );
        let uncertain = super::ReleaseView::Uncertain(QualityError::Unavailable("down".into()));
        assert_eq!(release_plan(&uncertain, true), AttemptPlan::Replay);
        assert_eq!(release_plan(&uncertain, false), AttemptPlan::Blocked);
        assert_eq!(release_plan(&super::ReleaseView::Sending, true), AttemptPlan::Blocked);
        assert_eq!(
            release_plan(
                &super::ReleaseView::Recorded(
                    ReleaseReceipt {
                        id: "hold-1".into(),
                        status: "released".into(),
                        version: 5,
                    },
                    true
                ),
                true
            ),
            AttemptPlan::Replay
        );
        assert_eq!(
            release_plan(
                &super::ReleaseView::Recorded(
                    ReleaseReceipt {
                        id: "hold-1".into(),
                        status: "released".into(),
                        version: 5,
                    },
                    true
                ),
                false
            ),
            AttemptPlan::Mint
        );
        let same = ReleaseAttempt {
            key: "quality-release-key-9".into(),
            ..want.clone()
        };
        assert!(same_release(&want, &same));
        let mut changed = want.clone();
        changed.input.reason = "Another release reason".into();
        assert!(!same_release(&want, &changed));
    }

    #[test]
    fn quantity_text_formats_milli() {
        assert_eq!(quantity_text(0), "0");
        assert_eq!(quantity_text(1000), "1");
        assert_eq!(quantity_text(12500), "12.5");
        assert_eq!(quantity_text(1125), "1.125");
        assert_eq!(quantity_text(1), "0.001");
        assert_eq!(quantity_text(-2500), "-2.5");
    }

    #[test]
    fn labels_and_hints_cover_status_result_and_bounds() {
        assert_eq!(status_label("held"), "Held");
        assert_eq!(status_label("awaiting_release"), "Awaiting release");
        assert_eq!(status_label("released"), "Released");
        assert_eq!(status_label("mystery"), "Unknown status");
        assert_eq!(result_label("pass"), "Pass");
        assert_eq!(result_label("fail"), "Fail");
        assert_eq!(result_label("mystery"), "Unknown result");
        assert_eq!(passed_label(true), "Within limits");
        assert_eq!(passed_label(false), "Outside limits");
        assert_eq!(bound_hint(&metric()), "Minimum 2.5 · Maximum 8");
        let unbounded = Metric {
            minimum: None,
            maximum: None,
            ..metric()
        };
        assert_eq!(bound_hint(&unbounded), "");
    }

    #[test]
    fn derived_preview_follows_limits() {
        assert_eq!(derived_preview(&[metric()], &values(&[("metric-1", "5")])), Some("pass"));
        assert_eq!(derived_preview(&[metric()], &values(&[("metric-1", "9")])), Some("fail"));
        assert_eq!(derived_preview(&[metric()], &BTreeMap::new()), None);
        assert_eq!(derived_preview(&[], &values(&[("metric-1", "5")])), None);
    }

    #[test]
    fn mint_key_is_valid_and_prefixed() {
        let key = mint_key("inspect").expect("nonce available");
        assert!(key.starts_with("quality-inspect-"), "{key}");
        assert!(valid_command_key(&key), "{key}");
        let release_key = mint_key("release").expect("nonce available");
        assert!(release_key.starts_with("quality-release-"), "{release_key}");
        assert!(valid_command_key(&release_key), "{release_key}");
    }

    #[test]
    fn route_config_rejects_bad_slug_and_origin() {
        let good = route_config(
            "https://acme.example.test",
            "acme",
            Some("https://acme.example.test"),
        )
        .expect("valid route");
        assert_eq!(good.holding_slug, "acme");
        assert_eq!(good.origin.as_deref(), Some("https://acme.example.test"));
        assert!(route_config("https://acme.example.test", "ACME", None).is_none());
        assert!(route_config("https://acme.example.test", "", None).is_none());
        assert!(route_config("http://acme.example.test", "acme", None).is_none());
        assert!(
            route_config(
                "https://acme.example.test",
                "acme",
                Some("http://acme.example.test")
            )
            .is_none()
        );
    }

    #[test]
    fn route_config_admits_http_loopback_bases_and_origins() {
        for base in [
            "http://127.0.0.1:3100",
            "http://127.0.0.1:3197",
            "http://localhost:3100",
            "http://[::1]:3100",
        ] {
            let config = route_config(base, "acme", Some(base)).expect("loopback route");
            assert_eq!(config.origin.as_deref(), Some(base));
        }
        assert!(route_config("", "acme", None).is_some());
        assert!(
            route_config(
                "https://acme.example.test",
                "acme",
                Some("http://localhost:3100")
            )
            .is_some()
        );
        assert!(route_config("http://127.0.0.1.evil.test:3100", "acme", None).is_none());
        assert!(route_config("http://user@127.0.0.1:3100", "acme", None).is_none());
    }

    #[test]
    fn retry_ready_only_when_uncertain_and_not_pending() {
        assert!(retry_ready(false, true));
        assert!(!retry_ready(true, true));
        assert!(!retry_ready(false, false));
        assert!(!retry_ready(true, false));
    }

    #[test]
    fn failed_can_reload_covers_stale_and_denied_only() {
        assert!(failed_can_reload(&QualityError::Denied("denied".into())));
        assert!(failed_can_reload(&QualityError::Conflict("changed".into())));
        assert!(failed_can_reload(&QualityError::NotFound("missing".into())));
        assert!(!failed_can_reload(&QualityError::Invalid("bad".into())));
        assert!(!failed_can_reload(&QualityError::RateLimited("slow".into())));
        assert!(!failed_can_reload(&QualityError::Unavailable("down".into())));
        assert!(!failed_can_reload(&QualityError::Unknown("maybe".into())));
    }

    #[test]
    fn settle_ready_waits_for_sending_mutation_despite_stale_other_result() {
        let down = || QualityError::Unavailable("down".into());
        assert!(!settle_ready(
            true,
            &View::Sending,
            &ReleaseView::Uncertain(down()),
            &CancelView::Ready
        ));
        assert!(!settle_ready(
            true,
            &View::Uncertain(down()),
            &ReleaseView::Sending,
            &CancelView::Ready
        ));
        assert!(!settle_ready(
            true,
            &View::Uncertain(down()),
            &ReleaseView::Ready,
            &CancelView::Sending
        ));
        assert!(settle_ready(
            true,
            &View::Uncertain(down()),
            &ReleaseView::Ready,
            &CancelView::Ready
        ));
        assert!(settle_ready(
            true,
            &View::Ready,
            &ReleaseView::Failed(down()),
            &CancelView::Ready
        ));
        assert!(!settle_ready(
            false,
            &View::Ready,
            &ReleaseView::Ready,
            &CancelView::Ready
        ));
    }

    struct StubPort;

    impl QualityPort for StubPort {
        fn workspace(&self, _config: &Config) -> Result<Workspace, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }

        fn detail(&self, _config: &Config, _hold_id: &str) -> Result<Detail, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }

        fn inspect(
            &self,
            _config: &Config,
            _hold_id: &str,
            _input: &InspectionInput,
            _key: &str,
        ) -> Result<InspectionReceipt, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }

        fn release(
            &self,
            _config: &Config,
            _hold_id: &str,
            _input: &ReleaseInput,
            _key: &str,
        ) -> Result<ReleaseReceipt, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }

        fn cancel(
            &self,
            _config: &Config,
            _hold_id: &str,
            _input: &CancelInput,
            _key: &str,
        ) -> Result<CancelReceipt, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }
    }

    #[test]
    fn field_error_describedby_links_only_matching_field() {
        for target in [
            Field::Evidence,
            Field::Result,
            Field::Measurements,
            Field::Reason,
        ] {
            assert_eq!(field_error(Some(target), target), Some(LOCAL_ERROR_ID));
        }
        assert_eq!(field_error(Some(Field::Evidence), Field::Reason), None);
        assert_eq!(field_error(Some(Field::Measurements), Field::Evidence), None);
        assert_eq!(field_error(Some(Field::Result), Field::Measurements), None);
        assert_eq!(field_error(Some(Field::Version), Field::Evidence), None);
        assert_eq!(field_error(None, Field::Evidence), None);
        assert_eq!(field_error(None, Field::Reason), None);
    }

    struct StampPort(&'static str);

    impl QualityPort for StampPort {
        fn scope_stamp(&self) -> String {
            self.0.to_owned()
        }

        fn workspace(&self, _config: &Config) -> Result<Workspace, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }

        fn detail(&self, _config: &Config, _hold_id: &str) -> Result<Detail, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }

        fn inspect(
            &self,
            _config: &Config,
            _hold_id: &str,
            _input: &InspectionInput,
            _key: &str,
        ) -> Result<InspectionReceipt, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }

        fn release(
            &self,
            _config: &Config,
            _hold_id: &str,
            _input: &ReleaseInput,
            _key: &str,
        ) -> Result<ReleaseReceipt, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }

        fn cancel(
            &self,
            _config: &Config,
            _hold_id: &str,
            _input: &CancelInput,
            _key: &str,
        ) -> Result<CancelReceipt, QualityError> {
            Err(QualityError::Unavailable("stub".into()))
        }
    }

    #[test]
    fn stamp_guard_rejects_stale_success_and_error() {
        let old: Arc<dyn QualityPort> = Arc::new(StampPort("co-1"));
        let switched: Arc<dyn QualityPort> = Arc::new(StampPort("co-2"));
        let config = Config::new("https://acme.example.test", "acme");
        assert_ne!(flight_stamp(&old), flight_stamp(&switched));
        assert_ne!(context_scope(&config, &old), context_scope(&config, &switched));
        assert_eq!(flight_stamp(&old), flight_stamp(&old.clone()));
        let started = flight_stamp(&old);
        let stale_ok = stamp_guard(&started, &flight_stamp(&switched), Ok(receipt()));
        assert!(matches!(stale_ok, Err(QualityError::Unavailable(_))));
        let stale_err = stamp_guard(
            &started,
            &flight_stamp(&switched),
            Err::<InspectionReceipt, _>(QualityError::Conflict("old".into())),
        );
        assert!(matches!(stale_err, Err(QualityError::Unavailable(_))));
        assert_eq!(
            stamp_guard(&started, &flight_stamp(&old), Ok(receipt())).expect("fresh"),
            receipt()
        );
        let fresh_err = stamp_guard(
            &started,
            &flight_stamp(&old),
            Err::<InspectionReceipt, _>(QualityError::Conflict("x".into())),
        );
        assert!(matches!(fresh_err, Err(QualityError::Conflict(_))));
    }

    #[test]
    fn guard_discards_stale_detail_and_mutation_outcomes() {
        assert!(matches!(
            guard(false, Ok(Some(receipt()))),
            Err(QualityError::Unavailable(_))
        ));
        assert!(matches!(
            guard(
                false,
                Err::<Option<InspectionReceipt>, _>(QualityError::Conflict("old".into()))
            ),
            Err(QualityError::Unavailable(_))
        ));
        assert_eq!(
            guard(true, Ok(Some(receipt()))).expect("fresh detail"),
            Some(receipt())
        );
        assert_eq!(
            guard_none(false, Ok(Some(receipt()))).expect("stale mutation discarded"),
            None
        );
        assert_eq!(
            guard_none(
                false,
                Err::<Option<InspectionReceipt>, _>(QualityError::Unavailable("down".into()))
            )
            .expect("stale mutation error discarded"),
            None
        );
        assert_eq!(
            guard_none(true, Ok(Some(receipt()))).expect("fresh mutation"),
            Some(receipt())
        );
    }

    #[test]
    fn context_scope_changes_with_config_and_port() {
        let port: Arc<dyn QualityPort> = Arc::new(StubPort);
        let config = Config::new("https://acme.example.test", "acme");
        let scope = context_scope(&config, &port);
        assert_eq!(scope, context_scope(&config, &port.clone()));
        let other_port: Arc<dyn QualityPort> = Arc::new(StubPort);
        assert_ne!(scope, context_scope(&config, &other_port));
        let other_slug = Config::new("https://acme.example.test", "northstar");
        assert_ne!(scope, context_scope(&other_slug, &port));
        let other_base = Config::new("https://northstar.example.test", "acme");
        assert_ne!(scope, context_scope(&other_base, &port));
        let other_origin = config.clone().with_origin("https://acme.example.test");
        assert_ne!(scope, context_scope(&other_origin, &port));
    }

    #[test]
    fn screen_port_clone_preserves_identity() {
        let port: Arc<dyn QualityPort> = Arc::new(StubPort);
        let screen = ScreenPort(port.clone());
        let cloned = screen.clone();
        assert!(screen == cloned);
        assert!(Arc::ptr_eq(&screen.0, &port));
        assert!(Arc::ptr_eq(&screen.0, &cloned.0));
        assert!(screen != ScreenPort(Arc::new(StubPort)));
    }

    #[test]
    fn route_stamp_tracks_company_user_and_headers() {
        fn ctx(company: &str) -> erpx_client::Context {
            erpx_client::Context::new(
                company.to_owned(),
                "asg-1".to_owned(),
                7,
                3,
                Some("bkk".to_owned()),
                None,
            )
            .expect("context")
        }
        let headers = vec![("x-erpx-requested-company".to_owned(), "co-1".to_owned())];
        let held = Some(ctx("co-1"));
        let stamp = route_stamp(
            "https://acme.example.test",
            "acme",
            Some("https://acme.example.test"),
            &headers,
            &held,
            Some("user-1"),
        );
        assert_eq!(
            stamp,
            route_stamp(
                "https://acme.example.test",
                "acme",
                Some("https://acme.example.test"),
                &headers,
                &Some(ctx("co-1")),
                Some("user-1"),
            )
        );
        assert_ne!(
            stamp,
            route_stamp(
                "https://acme.example.test",
                "acme",
                Some("https://acme.example.test"),
                &headers,
                &Some(ctx("co-2")),
                Some("user-1"),
            )
        );
        assert_ne!(
            stamp,
            route_stamp(
                "https://acme.example.test",
                "acme",
                Some("https://acme.example.test"),
                &headers,
                &held,
                Some("user-2"),
            )
        );
        let other_selector =
            vec![("x-erpx-requested-company".to_owned(), "co-2".to_owned())];
        assert_ne!(
            stamp,
            route_stamp(
                "https://acme.example.test",
                "acme",
                Some("https://acme.example.test"),
                &other_selector,
                &held,
                Some("user-1"),
            )
        );
        assert_ne!(
            stamp,
            route_stamp(
                "https://acme.example.test",
                "northstar",
                Some("https://acme.example.test"),
                &headers,
                &held,
                Some("user-1"),
            )
        );
        assert_ne!(
            stamp,
            route_stamp(
                "https://acme.example.test",
                "acme",
                None,
                &headers,
                &held,
                Some("user-1"),
            )
        );
        assert_ne!(
            route_stamp("", "acme", None, &[("ab".to_owned(), "c".to_owned())], &None, None),
            route_stamp("", "acme", None, &[("a".to_owned(), "bc".to_owned())], &None, None)
        );
    }
}
