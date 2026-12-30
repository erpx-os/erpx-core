use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::intent_keys::{entropy_error, mint_key};
use crate::port::{CustomerError, CustomerPort, Doc, stale_org_error};
use crate::support_request::{ACK_STATES, SUPPORT_ACTION};
use crate::tickets::format_day;
use crate::view_state::{View, error_line, fail_block, retryable, view};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadResponse {
    pub id: String,
    pub version: i64,
    pub message: String,
    pub published_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportThread {
    pub request_id: String,
    pub requested_at: i64,
    pub note: String,
    pub response: Option<ThreadResponse>,
    pub acknowledged_at: Option<i64>,
    pub closed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadAckInput {
    pub binding_id: String,
    pub expected_binding_version: i64,
    pub request_id: String,
    pub response_id: String,
    pub response_version: i64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadAckOutcome {
    pub id: String,
    pub request_id: String,
    pub binding_id: String,
    pub response_id: String,
    pub response_version: i64,
    pub created_at: i64,
}

fn bad_threads() -> CustomerError {
    CustomerError::Unavailable("invalid support threads".into())
}

fn bad_ack() -> CustomerError {
    CustomerError::Unavailable("invalid support acknowledgement".into())
}

fn id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
}

fn text_req(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(ToOwned::to_owned)
}

fn stamp_req(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64).filter(|at| *at >= 0)
}

fn stamp_opt(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().filter(|at| *at >= 0).map(Some),
        None => None,
    }
}

fn response_of(row: &Value) -> Option<Option<ThreadResponse>> {
    match row.get("response") {
        Some(Value::Null) => Some(None),
        Some(response) => {
            let id = text_req(response, "id")?;
            let version = response.get("version").and_then(Value::as_i64)?;
            let message = text_req(response, "message")?;
            let published_at = stamp_req(response, "publishedAt")?;
            if id.is_empty() || version < 0 {
                return None;
            }
            Some(Some(ThreadResponse {
                id,
                version,
                message,
                published_at,
            }))
        }
        None => None,
    }
}

pub(crate) fn threads_of(data: &Value) -> Result<Vec<SupportThread>, CustomerError> {
    let rows = data.as_array().ok_or_else(bad_threads)?;
    if rows.len() > 100 {
        return Err(bad_threads());
    }
    let mut threads = Vec::new();
    for row in rows {
        let request_id = text_req(row, "requestId").ok_or_else(bad_threads)?;
        let requested_at = stamp_req(row, "requestedAt").ok_or_else(bad_threads)?;
        let note = text_req(row, "note").ok_or_else(bad_threads)?;
        let response = response_of(row).ok_or_else(bad_threads)?;
        let acknowledged_at = stamp_opt(row, "acknowledgedAt").ok_or_else(bad_threads)?;
        let closed_at = stamp_opt(row, "closedAt").ok_or_else(bad_threads)?;
        if !id_ok(&request_id)
            || threads.iter().any(|seen: &SupportThread| seen.request_id == request_id)
        {
            return Err(bad_threads());
        }
        threads.push(SupportThread {
            request_id,
            requested_at,
            note,
            response,
            acknowledged_at,
            closed_at,
        });
    }
    Ok(threads)
}

pub(crate) fn thread_ack_of(
    data: &Value,
    input: &ThreadAckInput,
) -> Result<ThreadAckOutcome, CustomerError> {
    let id = text_req(data, "id").ok_or_else(bad_ack)?;
    let request_id = text_req(data, "requestId").ok_or_else(bad_ack)?;
    let binding_id = text_req(data, "bindingId").ok_or_else(bad_ack)?;
    let response_id = text_req(data, "responseId").ok_or_else(bad_ack)?;
    let response_version = data
        .get("responseVersion")
        .and_then(Value::as_i64)
        .ok_or_else(bad_ack)?;
    let status = text_req(data, "status").ok_or_else(bad_ack)?;
    let created_at = stamp_req(data, "createdAt").ok_or_else(bad_ack)?;
    if id.is_empty()
        || status != "acknowledged"
        || response_version < 1
        || request_id != input.request_id
        || binding_id != input.binding_id
        || response_id != input.response_id
        || response_version != input.response_version
    {
        return Err(bad_ack());
    }
    Ok(ThreadAckOutcome {
        id,
        request_id,
        binding_id,
        response_id,
        response_version,
        created_at,
    })
}

pub fn thread_ack_note_error(note: &str) -> Option<String> {
    let note = note.trim();
    if note.chars().count() > 500 || note.chars().any(char::is_control) {
        Some("Record a note of at most 500 characters.".to_owned())
    } else {
        None
    }
}

pub fn ack_thread_body(input: &ThreadAckInput) -> Result<String, CustomerError> {
    let changed = || {
        CustomerError::Invalid(
            "The support response changed. Refresh the document, then try again.".into(),
        )
    };
    if !id_ok(&input.binding_id)
        || !id_ok(&input.request_id)
        || !id_ok(&input.response_id)
        || input.expected_binding_version < 1
        || input.response_version < 1
    {
        return Err(changed());
    }
    if let Some(message) = thread_ack_note_error(&input.note) {
        return Err(CustomerError::Invalid(message));
    }
    Ok(serde_json::json!({
        "action": "acknowledge_support",
        "requestId": input.request_id,
        "bindingId": input.binding_id,
        "expectedBindingVersion": input.expected_binding_version,
        "responseId": input.response_id,
        "responseVersion": input.response_version,
        "note": input.note.trim(),
    })
    .to_string())
}

pub fn thread_visible(doc: &Doc) -> bool {
    !doc.id.is_empty()
        && doc.binding_version >= 1
        && doc.actions.iter().any(|action| action == SUPPORT_ACTION)
}

pub fn thread_ack_ready(doc: &Doc, thread: &SupportThread) -> bool {
    thread_visible(doc)
        && ACK_STATES.contains(&doc.state.as_str())
        && thread.acknowledged_at.is_none()
        && thread.closed_at.is_none()
        && id_ok(&thread.request_id)
        && thread
            .response
            .as_ref()
            .is_some_and(|response| id_ok(&response.id) && response.version >= 1)
}

pub fn thread_ack_key() -> Option<String> {
    mint_key("sack")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadAckIntent {
    pub input: ThreadAckInput,
    pub key: String,
    pub stamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadAckView {
    Hidden,
    Ready,
    Sending,
    Recorded(ThreadAckOutcome),
    AlreadyRecorded,
    Failed(CustomerError),
}

pub fn thread_ack_view_for(
    doc: &Doc,
    thread: &SupportThread,
    open: bool,
    intent: Option<&ThreadAckIntent>,
    result: Option<&Result<Option<ThreadAckOutcome>, CustomerError>>,
) -> ThreadAckView {
    if let Some(intent) = intent {
        if intent.input.request_id == thread.request_id
            && intent.input.binding_id == doc.id
        {
            return match result {
                None => ThreadAckView::Sending,
                Some(Ok(Some(outcome))) => {
                    if outcome.request_id == thread.request_id
                        && outcome.binding_id == intent.input.binding_id
                        && outcome.response_id == intent.input.response_id
                        && outcome.response_version == intent.input.response_version
                    {
                        ThreadAckView::Recorded(outcome.clone())
                    } else {
                        ThreadAckView::Failed(bad_ack())
                    }
                }
                Some(Ok(None)) => ThreadAckView::Sending,
                Some(Err(error)) => ThreadAckView::Failed(error.clone()),
            };
        }
        return ThreadAckView::Hidden;
    }
    if thread.acknowledged_at.is_some() {
        return ThreadAckView::AlreadyRecorded;
    }
    if open && thread_ack_ready(doc, thread) {
        ThreadAckView::Ready
    } else {
        ThreadAckView::Hidden
    }
}

fn local_ack_view(
    doc: &Doc,
    thread: &SupportThread,
    open: bool,
    intent: Option<&ThreadAckIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<ThreadAckOutcome>, CustomerError>>,
) -> ThreadAckView {
    if intent.is_none() && open {
        if let Some(error) = local {
            return ThreadAckView::Failed(error.clone());
        }
    }
    thread_ack_view_for(doc, thread, open, intent, result)
}

fn stamp_guard<T>(
    stamp: &str,
    now: &str,
    outcome: Result<T, CustomerError>,
) -> Result<T, CustomerError> {
    if stamp != now {
        Err(stale_org_error())
    } else {
        outcome
    }
}

fn ack_guard<T>(
    stamp: &str,
    intent: &ThreadAckIntent,
    doc_id: &str,
    now: &str,
    outcome: Result<T, CustomerError>,
) -> Result<T, CustomerError> {
    if stamp != intent.stamp || intent.input.binding_id != doc_id || stamp != now {
        Err(stale_org_error())
    } else {
        outcome
    }
}

fn thread_block(
    thread: &SupportThread,
    state: &ThreadAckView,
    can_ack: bool,
    draft: &str,
    on_open: Callback<String>,
    on_draft: Callback<String>,
    on_ack: Callback<String>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    let request_id = thread.request_id.clone();
    let open_id = request_id.clone();
    let ack_id = request_id.clone();
    rsx! {
        div { class: "cus-ack",
            p { class: "cus-empty-title", "Support request · {format_day(thread.requested_at)}" }
            p { class: "cus-muted", "{thread.note}" }
            match &thread.response {
                Some(response) => rsx! {
                    p { class: "cus-muted", "Service response · {format_day(response.published_at)}" }
                    p { "{response.message}" }
                },
                None => rsx! {
                    p { class: "cus-muted", "Awaiting a reply from the service team." }
                },
            }
            if thread.closed_at.is_some() {
                p { class: "cus-muted", role: "status", "This request is closed." }
            }
            match state {
                ThreadAckView::Hidden => {
                    if can_ack {
                        rsx! {
                            div { class: "cus-ack-actions",
                                button {
                                    class: "cus-btn",
                                    type: "button",
                                    onclick: move |_| on_open.call(open_id.clone()),
                                    "Acknowledge response"
                                }
                            }
                        }
                    } else {
                        rsx! { span {} }
                    }
                },
                ThreadAckView::Ready => rsx! {
                    p { class: "cus-muted", "Acknowledging records that you read this exact response. Your permission is checked again when it is saved." }
                    label { class: "cus-support-label", r#for: "cus-ack-note", "Acknowledgement note (optional)" }
                    textarea {
                        id: "cus-ack-note",
                        class: "cus-input",
                        rows: "2",
                        value: "{draft}",
                        placeholder: "Add a short note (optional)",
                        oninput: move |event| on_draft.call(event.value()),
                    }
                    if let Some(message) = thread_ack_note_error(draft) {
                        p { class: "cus-error", role: "alert", "{message}" }
                    }
                    div { class: "cus-ack-actions",
                        button {
                            class: "cus-btn",
                            type: "button",
                            disabled: thread_ack_note_error(draft).is_some(),
                            onclick: move |_| on_ack.call(ack_id.clone()),
                            "Acknowledge response"
                        }
                    }
                },
                ThreadAckView::Sending => rsx! {
                    p { class: "cus-muted", role: "status", "Saving acknowledgement…" }
                    div { class: "cus-ack-actions",
                        button { class: "cus-btn", type: "button", disabled: true, "Sending…" }
                    }
                },
                ThreadAckView::Recorded(outcome) => rsx! {
                    div { role: "status",
                        p { class: "cus-muted", "Response acknowledged {outcome.id}." }
                    }
                },
                ThreadAckView::AlreadyRecorded => rsx! {
                    p { class: "cus-muted", role: "status", "Response acknowledged." }
                },
                ThreadAckView::Failed(error) => rsx! {
                    div { class: "cus-load-error",
                        p { class: "cus-error", role: "alert", "{error_line(error)}" }
                        div { class: "cus-ack-actions",
                            if retryable(error) {
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    type: "button",
                                    onclick: move |_| on_retry.call(()),
                                    "Try again"
                                }
                            }
                            if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    type: "button",
                                    onclick: move |_| on_refresh.call(()),
                                    "Refresh thread"
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

pub fn SupportThreads(port: Arc<dyn CustomerPort>, doc: Doc) -> Element {
    let scope = use_signal(|| (port.clone(), port.scope_stamp(), doc.clone()));
    let load = use_resource(move || async move {
        let (p, stamp, want) = scope.read().clone();
        let outcome = p.list_support_threads(&want).await;
        let outcome = stamp_guard(&stamp, &p.scope_stamp(), outcome);
        (p, stamp, want.id.clone(), outcome)
    });
    let mut intent = use_signal(|| None::<ThreadAckIntent>);
    let mut local = use_signal(|| None::<CustomerError>);
    let mut open = use_signal(|| None::<String>);
    let mut draft = use_signal(String::new);
    let stamp_now = port.scope_stamp();
    {
        let cur = scope.read().clone();
        if !Arc::ptr_eq(&cur.0, &port) || cur.1 != stamp_now || cur.2.id != doc.id {
            let mut next = scope;
            next.set((port.clone(), stamp_now.clone(), doc.clone()));
            let mut cur_intent = intent;
            cur_intent.set(None);
            let mut cur_local = local;
            cur_local.set(None);
            let mut cur_open = open;
            cur_open.set(None);
            let mut cur_draft = draft;
            cur_draft.set(String::new());
        }
    }
    let submit = use_resource(move || async move {
        let (p, stamp, want) = scope.read().clone();
        let outcome = match intent.read().clone() {
            Some(cur) => {
                let outcome = p
                    .acknowledge_support_thread(&cur.input, &cur.key)
                    .await
                    .map(Some);
                ack_guard(&stamp, &cur, &want.id, &p.scope_stamp(), outcome)
            }
            None => Ok(None),
        };
        (p, stamp, want.id.clone(), outcome)
    });
    let got = load.read();
    let fresh = match (*got).as_ref() {
        Some((seen_port, seen_stamp, seen_id, outcome))
            if Arc::ptr_eq(seen_port, &port) && *seen_stamp == stamp_now && seen_id == &doc.id =>
        {
            Some(outcome)
        }
        _ => None,
    };
    let got_ack = submit.read();
    let fresh_ack = match (*got_ack).as_ref() {
        Some((seen_port, seen_stamp, seen_id, outcome))
            if Arc::ptr_eq(seen_port, &port) && *seen_stamp == stamp_now && seen_id == &doc.id =>
        {
            Some(outcome)
        }
        _ => None,
    };
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        intent.set(None);
        local.set(None);
        open.set(None);
        draft.set(String::new());
        let mut s = submit;
        s.restart();
        let mut r = load;
        r.restart();
    });
    let retry_ack = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let on_open = Callback::new(move |request_id: String| {
        open.set(Some(request_id));
        draft.set(String::new());
        local.set(None);
    });
    let on_draft = Callback::new(move |text: String| {
        draft.set(text);
        local.set(None);
    });
    match view(fresh) {
        View::Wait => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Loading support requests…" }
            }
        },
        View::Fail(error) => rsx! {
            div { class: "cus-ack",
                {fail_block(error, retry_load)}
            }
        },
        View::Ready(threads) => {
            let threads = threads.clone();
            let seen = scope.read().clone();
            let fresh_scope =
                Arc::ptr_eq(&seen.0, &port) && seen.1 == stamp_now && seen.2.id == doc.id;
            let intent_now = if fresh_scope { intent.read().clone() } else { None };
            let local_now = if fresh_scope { local.read().clone() } else { None };
            let open_now = if fresh_scope { open.read().clone() } else { None };
            let draft_now = if fresh_scope {
                draft.read().clone()
            } else {
                String::new()
            };
            let ack_doc = doc.clone();
            let ack_threads = threads.clone();
            let ack_port = port.clone();
            let ack_scope = scope;
            let on_ack = Callback::new(move |request_id: String| {
                let seen = ack_scope.read().clone();
                if !Arc::ptr_eq(&seen.0, &ack_port)
                    || seen.1 != ack_port.scope_stamp()
                    || seen.2.id != ack_doc.id
                {
                    return;
                }
                let thread = ack_threads
                    .iter()
                    .find(|seen| seen.request_id == request_id);
                let Some(thread) = thread else {
                    local.set(Some(CustomerError::Invalid(
                        "The support response changed. Refresh the document, then try again."
                            .into(),
                    )));
                    return;
                };
                let text = draft.read().clone();
                if let Some(message) = thread_ack_note_error(&text) {
                    local.set(Some(CustomerError::Invalid(message)));
                    return;
                }
                let Some(response) = &thread.response else {
                    local.set(Some(CustomerError::Invalid(
                        "The support response changed. Refresh the document, then try again."
                            .into(),
                    )));
                    return;
                };
                match thread_ack_key() {
                    Some(key) => {
                        local.set(None);
                        intent.set(Some(ThreadAckIntent {
                            input: ThreadAckInput {
                                binding_id: ack_doc.id.clone(),
                                expected_binding_version: ack_doc.binding_version,
                                request_id: thread.request_id.clone(),
                                response_id: response.id.clone(),
                                response_version: response.version,
                                note: text.trim().to_owned(),
                            },
                            key,
                            stamp: seen.1.clone(),
                        }));
                        let mut s = submit;
                        s.restart();
                    }
                    None => local.set(Some(entropy_error())),
                }
            });
            rsx! {
                p { class: "cus-empty-title", "Support requests" }
                if threads.is_empty() {
                    div { class: "cus-ack",
                        p { class: "cus-muted", "No support requests for this document yet." }
                    }
                }
                for thread in threads.iter() {
                    {
                        let is_open = open_now.as_deref() == Some(thread.request_id.as_str());
                        let state = local_ack_view(
                            &doc,
                            thread,
                            is_open,
                            intent_now.as_ref(),
                            local_now.as_ref(),
                            fresh_ack,
                        );
                        thread_block(
                            thread,
                            &state,
                            thread_ack_ready(&doc, thread),
                            &draft_now,
                            on_open,
                            on_draft,
                            on_ack,
                            retry_ack,
                            refresh,
                        )
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::future::Future;
    use std::task::{Context as TaskContext, Poll, Waker};

    use erpx_client::{Context, Transport, TransportResponse};

    use super::*;
    use crate::port::HttpCustomerPort;

    const KEY: &str = "sack-test-key-0001";

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone, Default)]
    struct Rec {
        replies: Arc<std::sync::Mutex<VecDeque<(u16, String)>>>,
        calls: Arc<std::sync::Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    }

    impl Rec {
        fn push(&self, status: u16, body: &str) {
            self.replies.lock().unwrap().push_back((status, body.to_owned()));
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push(("GET".into(), url.into(), headers.to_vec(), String::new()));
            let (status, body) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "no reply queued".to_owned())?;
            Ok(TransportResponse { status, body })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push(("POST".into(), url.into(), headers.to_vec(), body.into()));
            let (status, reply) = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "no reply queued".to_owned())?;
            Ok(TransportResponse {
                status,
                body: reply,
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch unsupported".into())
        }
    }

    fn sample_doc() -> Doc {
        Doc {
            id: "b1".into(),
            number: "INV-9".into(),
            kind: "invoice".into(),
            state: "fulfilled".into(),
            due_date: "2026-01-15".into(),
            currency: "THB".into(),
            shared_files: 1,
            binding_version: 2,
            order_id: "o1".into(),
            fulfillments: Vec::new(),
            pending_refunds: Vec::new(),
            actions: vec!["request_support".into()],
        }
    }

    fn sample_thread() -> SupportThread {
        SupportThread {
            request_id: "req-1".into(),
            requested_at: 1709251200000,
            note: "Invoice copy needed".into(),
            response: Some(ThreadResponse {
                id: "resp-1".into(),
                version: 1,
                message: "Sent to your inbox.".into(),
                published_at: 1709337600000,
            }),
            acknowledged_at: None,
            closed_at: None,
        }
    }

    fn threads_json() -> Value {
        serde_json::json!([{
            "requestId": "req-1",
            "requestedAt": 1709251200000_i64,
            "note": "Invoice copy needed",
            "response": {"id": "resp-1", "version": 1, "message": "Sent to your inbox.", "publishedAt": 1709337600000_i64},
            "acknowledgedAt": null,
            "closedAt": null
        }, {
            "requestId": "req-2",
            "requestedAt": 1709251200000_i64,
            "note": "Old question",
            "response": null,
            "acknowledgedAt": null,
            "closedAt": 1709424000000_i64
        }])
    }

    fn ack_input() -> ThreadAckInput {
        ThreadAckInput {
            binding_id: "b1".into(),
            expected_binding_version: 2,
            request_id: "req-1".into(),
            response_id: "resp-1".into(),
            response_version: 1,
            note: "Received, thanks".into(),
        }
    }

    fn port(rec: Rec) -> HttpCustomerPort<Rec> {
        HttpCustomerPort::new(
            "https://api.example.test",
            "acme",
            vec![("host".into(), "acme.example.test".into())],
            rec,
        )
    }

    fn err_body(message: &str) -> String {
        serde_json::json!({"error": {"code": "X", "message": message}}).to_string()
    }

    fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn threads_parse_fixture_and_reject_bad_rows() {
        let threads = threads_of(&threads_json()).expect("threads fixture");
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].response.as_ref().expect("response").id, "resp-1");
        assert_eq!(threads[1].response, None);
        assert!(threads[1].closed_at.is_some());
        let bad = bad_threads();
        let mut dup = threads_json();
        dup[1]["requestId"] = Value::String("req-1".into());
        assert_eq!(threads_of(&dup), Err(bad.clone()));
        let mut neg = threads_json();
        neg[0]["requestedAt"] = serde_json::json!(-1);
        assert_eq!(threads_of(&neg), Err(bad.clone()));
        let mut neg_ver = threads_json();
        neg_ver[0]["response"]["version"] = serde_json::json!(-1);
        assert_eq!(threads_of(&neg_ver), Err(bad.clone()));
        let mut missing = threads_json();
        missing[0].as_object_mut().expect("row").remove("note");
        assert_eq!(threads_of(&missing), Err(bad.clone()));
        let mut wrong_type = threads_json();
        wrong_type[0]["acknowledgedAt"] = Value::String("soon".into());
        assert_eq!(threads_of(&wrong_type), Err(bad.clone()));
        assert_eq!(threads_of(&serde_json::json!({"data": []})), Err(bad));
    }

    #[test]
    fn ack_body_exact_and_rejects_invalid() {
        let body = ack_thread_body(&ack_input()).expect("ack body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(sent["action"], "acknowledge_support");
        assert_eq!(sent["requestId"], "req-1");
        assert_eq!(sent["bindingId"], "b1");
        assert_eq!(sent["expectedBindingVersion"], 2);
        assert_eq!(sent["responseId"], "resp-1");
        assert_eq!(sent["responseVersion"], 1);
        assert_eq!(sent["note"], "Received, thanks");
        let mut empty_note = ack_input();
        empty_note.note = "  ".into();
        let body = ack_thread_body(&empty_note).expect("empty note body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(sent["note"], "");
        let mut bad = ack_input();
        bad.binding_id = String::new();
        assert!(matches!(ack_thread_body(&bad), Err(CustomerError::Invalid(_))));
        let mut bad = ack_input();
        bad.expected_binding_version = 0;
        assert!(matches!(ack_thread_body(&bad), Err(CustomerError::Invalid(_))));
        let mut bad = ack_input();
        bad.response_version = 0;
        assert!(matches!(ack_thread_body(&bad), Err(CustomerError::Invalid(_))));
        let mut bad = ack_input();
        bad.note = "x".repeat(501);
        assert!(matches!(ack_thread_body(&bad), Err(CustomerError::Invalid(_))));
        let mut bad = ack_input();
        bad.request_id = "req\u{0001}".into();
        assert!(matches!(ack_thread_body(&bad), Err(CustomerError::Invalid(_))));
    }

    #[test]
    fn ack_receipt_binds_exact_fields() {
        let ok = serde_json::json!({
            "id": "portal-support-ack-1",
            "requestId": "req-1",
            "bindingId": "b1",
            "responseId": "resp-1",
            "responseVersion": 1,
            "status": "acknowledged",
            "createdAt": 1709500000000_i64
        });
        let outcome = thread_ack_of(&ok, &ack_input()).expect("ack receipt");
        assert_eq!(outcome.id, "portal-support-ack-1");
        assert_eq!(outcome.created_at, 1709500000000);
        let bad = bad_ack();
        let mut wrong = ok.clone();
        wrong["bindingId"] = Value::String("b9".into());
        assert_eq!(thread_ack_of(&wrong, &ack_input()), Err(bad.clone()));
        let mut wrong = ok.clone();
        wrong["responseVersion"] = serde_json::json!(2);
        assert_eq!(thread_ack_of(&wrong, &ack_input()), Err(bad.clone()));
        let mut wrong = ok.clone();
        wrong["status"] = Value::String("published".into());
        assert_eq!(thread_ack_of(&wrong, &ack_input()), Err(bad));
    }

    #[test]
    fn view_helpers_apply_role_gates() {
        let doc = sample_doc();
        let thread = sample_thread();
        assert!(thread_visible(&doc));
        assert!(thread_ack_ready(&doc, &thread));
        assert_eq!(
            thread_ack_view_for(&doc, &thread, true, None, None),
            ThreadAckView::Ready
        );
        assert_eq!(
            thread_ack_view_for(&doc, &thread, false, None, None),
            ThreadAckView::Hidden
        );
        let mut acked = thread.clone();
        acked.acknowledged_at = Some(1709500000000);
        assert!(!thread_ack_ready(&doc, &acked));
        assert_eq!(
            thread_ack_view_for(&doc, &acked, true, None, None),
            ThreadAckView::AlreadyRecorded
        );
        let mut closed = thread.clone();
        closed.closed_at = Some(1709500000000);
        assert!(!thread_ack_ready(&doc, &closed));
        let mut waiting = thread.clone();
        waiting.response = None;
        assert!(!thread_ack_ready(&doc, &waiting));
        let mut shared = doc.clone();
        shared.state = "shared".into();
        assert!(!thread_ack_ready(&shared, &thread));
        let mut fresh = doc.clone();
        fresh.actions = Vec::new();
        assert!(!thread_visible(&fresh));
        assert!(!thread_ack_ready(&fresh, &thread));
        let intent = ThreadAckIntent {
            input: ack_input(),
            key: KEY.into(),
            stamp: "org-a".into(),
        };
        assert_eq!(
            thread_ack_view_for(&doc, &thread, true, Some(&intent), Some(&Ok(None))),
            ThreadAckView::Sending
        );
        let mut other = thread.clone();
        other.request_id = "req-9".into();
        assert_eq!(
            thread_ack_view_for(&doc, &other, true, Some(&intent), None),
            ThreadAckView::Hidden
        );
        let wrong = ThreadAckOutcome {
            id: "ack-1".into(),
            request_id: "req-1".into(),
            binding_id: "b1".into(),
            response_id: "resp-1".into(),
            response_version: 2,
            created_at: 1709500000000,
        };
        assert_eq!(
            thread_ack_view_for(&doc, &thread, true, Some(&intent), Some(&Ok(Some(wrong)))),
            ThreadAckView::Failed(bad_ack())
        );
        let right = ThreadAckOutcome {
            id: "ack-1".into(),
            request_id: "req-1".into(),
            binding_id: "b1".into(),
            response_id: "resp-1".into(),
            response_version: 1,
            created_at: 1709500000000,
        };
        assert_eq!(
            thread_ack_view_for(&doc, &thread, true, Some(&intent), Some(&Ok(Some(right.clone())))),
            ThreadAckView::Recorded(right)
        );
    }

    #[test]
    fn http_list_sends_scoped_get_and_parses() {
        let rec = Rec::default();
        rec.push(
            200,
            &serde_json::json!({"data": threads_json()}).to_string(),
        );
        let context = Context::new("co1", "asg1", 7, 3, None, None).expect("context");
        let threads = run(port(rec.clone()).with_context(context).list_support_threads(&sample_doc()))
            .expect("threads read");
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].request_id, "req-1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://api.example.test/api/v1/portals/acme/customer-access/support/threads/b1"
        );
        assert_eq!(
            header_value(&calls[0].2, "x-erpx-context-company"),
            Some("co1")
        );
    }

    #[test]
    fn http_list_denied_malformed_and_down() {
        let denied = Rec::default();
        denied.push(
            403,
            &err_body("Use the verified account that made the original request."),
        );
        assert_eq!(
            run(port(denied).list_support_threads(&sample_doc())),
            Err(CustomerError::Unauthorized)
        );
        let missing = Rec::default();
        missing.push(
            404,
            &err_body("The actual customer support request is unavailable."),
        );
        assert_eq!(
            run(port(missing).list_support_threads(&sample_doc())),
            Err(CustomerError::NotFound)
        );
        let malformed = Rec::default();
        malformed.push(200, "{\"data\":[{\"requestId\":\"req-1\"}]}");
        assert_eq!(
            run(port(malformed).list_support_threads(&sample_doc())),
            Err(CustomerError::Unavailable("invalid support threads".into()))
        );
        assert_eq!(
            run(port(Rec::default()).list_support_threads(&sample_doc())),
            Err(CustomerError::Unavailable("no reply queued".into()))
        );
        let rec = Rec::default();
        let mut empty = sample_doc();
        empty.id = String::new();
        assert!(run(port(rec.clone()).list_support_threads(&empty)).is_err());
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_ack_posts_exact_body_with_key_and_parses() {
        let rec = Rec::default();
        rec.push(
            200,
            "{\"data\":{\"id\":\"portal-support-ack-1\",\"requestId\":\"req-1\",\"bindingId\":\"b1\",\"responseId\":\"resp-1\",\"responseVersion\":1,\"status\":\"acknowledged\",\"createdAt\":1709500000000},\"context\":{}}",
        );
        let outcome = run(port(rec.clone()).acknowledge_support_thread(&ack_input(), KEY))
            .expect("acknowledgement");
        assert_eq!(outcome.id, "portal-support-ack-1");
        assert_eq!(outcome.response_version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "https://api.example.test/api/v1/portals/acme/customer-access/support/req-1/acknowledge"
        );
        assert_eq!(header_value(&calls[0].2, "idempotency-key"), Some(KEY));
        assert_eq!(
            header_value(&calls[0].2, "content-type"),
            Some("application/json")
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "acknowledge_support");
        assert_eq!(sent["requestId"], "req-1");
        assert_eq!(sent["bindingId"], "b1");
        assert_eq!(sent["expectedBindingVersion"], 2);
        assert_eq!(sent["responseId"], "resp-1");
        assert_eq!(sent["responseVersion"], 1);
        assert_eq!(sent["note"], "Received, thanks");
    }

    #[test]
    fn http_ack_conflict_bad_key_bad_input_and_mismatch() {
        let conflict = Rec::default();
        conflict.push(
            409,
            &err_body("Reload the current request and response before retrying."),
        );
        assert_eq!(
            run(port(conflict).acknowledge_support_thread(&ack_input(), KEY)),
            Err(CustomerError::Conflict(
                "Reload the current request and response before retrying.".into()
            ))
        );
        let rec = Rec::default();
        assert!(matches!(
            run(port(rec.clone()).acknowledge_support_thread(&ack_input(), "x")),
            Err(CustomerError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let mut bad = ack_input();
        bad.response_version = 0;
        assert!(matches!(
            run(port(rec.clone()).acknowledge_support_thread(&bad, KEY)),
            Err(CustomerError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        let wrong = Rec::default();
        wrong.push(
            200,
            "{\"data\":{\"id\":\"ack-1\",\"requestId\":\"req-1\",\"bindingId\":\"b9\",\"responseId\":\"resp-1\",\"responseVersion\":1,\"status\":\"acknowledged\",\"createdAt\":1709500000000},\"context\":{}}",
        );
        assert_eq!(
            run(port(wrong).acknowledge_support_thread(&ack_input(), KEY)),
            Err(bad_ack())
        );
    }

    #[test]
    fn ack_guard_rejects_stale_org_and_doc() {
        let stamp = "org-a".to_owned();
        let intent = ThreadAckIntent {
            input: ack_input(),
            key: KEY.into(),
            stamp: stamp.clone(),
        };
        let ok = Ok(Some(ThreadAckOutcome {
            id: "ack-1".into(),
            request_id: "req-1".into(),
            binding_id: "b1".into(),
            response_id: "resp-1".into(),
            response_version: 1,
            created_at: 1709500000000,
        }));
        assert_eq!(ack_guard(&stamp, &intent, "b1", "org-a", ok.clone()), ok);
        assert_eq!(
            ack_guard(&stamp, &intent, "b1", "org-b", ok.clone()),
            Err(stale_org_error())
        );
        assert_eq!(
            ack_guard(&stamp, &intent, "b2", "org-a", ok.clone()),
            Err(stale_org_error())
        );
        let mut stale_intent = intent.clone();
        stale_intent.stamp = "org-b".to_owned();
        assert_eq!(
            ack_guard(&stamp, &stale_intent, "b1", "org-a", ok.clone()),
            Err(stale_org_error())
        );
        assert_eq!(
            ack_guard(
                &stamp,
                &intent,
                "b1",
                "org-b",
                Err::<Option<ThreadAckOutcome>, _>(CustomerError::Conflict("x".into())),
            ),
            Err(stale_org_error())
        );
        assert_eq!(stamp_guard("org-a", "org-b", Ok(1)), Err(stale_org_error()));
        assert_eq!(stamp_guard("org-a", "org-a", Ok(1)), Ok(1));
        assert_eq!(
            stamp_guard("org-a", "org-a", Err::<i32, _>(CustomerError::Conflict("x".into()))),
            Err(CustomerError::Conflict("x".into()))
        );
    }

    #[test]
    fn stale_guards_reject_changed_actor_same_company_branch_department() {
        let actor_a = Context::new(
            "co1",
            "asg-actor-a",
            7,
            3,
            Some("bkk".to_owned()),
            Some("support".to_owned()),
        )
        .expect("context a");
        let actor_b = Context::new(
            "co1",
            "asg-actor-b",
            7,
            3,
            Some("bkk".to_owned()),
            Some("support".to_owned()),
        )
        .expect("context b");
        assert_eq!(actor_a.company(), actor_b.company());
        assert_eq!(actor_a.branch(), actor_b.branch());
        assert_eq!(actor_a.department(), actor_b.department());
        assert_ne!(actor_a.assignment(), actor_b.assignment());
        let first: Arc<dyn CustomerPort> =
            Arc::new(port(Rec::default()).with_context(actor_a.clone()));
        let second: Arc<dyn CustomerPort> =
            Arc::new(port(Rec::default()).with_context(actor_b));
        let twin: Arc<dyn CustomerPort> =
            Arc::new(port(Rec::default()).with_context(actor_a));
        let before = first.scope_stamp();
        let after = second.scope_stamp();
        assert_ne!(before, after);
        assert_eq!(twin.scope_stamp(), before);
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(!Arc::ptr_eq(&first, &twin));
        assert_eq!(
            stamp_guard(&before, &after, Ok(1)),
            Err(stale_org_error())
        );
        assert_eq!(stamp_guard(&before, &before, Ok(1)), Ok(1));
        let intent = ThreadAckIntent {
            input: ack_input(),
            key: KEY.into(),
            stamp: before.clone(),
        };
        let ok = Ok(Some(ThreadAckOutcome {
            id: "ack-1".into(),
            request_id: "req-1".into(),
            binding_id: "b1".into(),
            response_id: "resp-1".into(),
            response_version: 1,
            created_at: 1709500000000,
        }));
        assert_eq!(
            ack_guard(&before, &intent, "b1", &after, ok.clone()),
            Err(stale_org_error())
        );
        assert_eq!(ack_guard(&before, &intent, "b1", &before, ok.clone()), ok);
    }
}
