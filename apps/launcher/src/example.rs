use std::sync::Arc;

use dioxus::prelude::*;
use erpx_apps_product_ui::{AppsPort, HttpAppsPort, Notice, NoticeAudience, PostedNotice};

const CSS: &str = include_str!("../../../platform/ui/src/foundation.css");

#[cfg(any(target_arch = "wasm32", test))]
pub fn from_search(search: &str) -> bool {
    search
        .trim_start_matches('?')
        .split('&')
        .any(|pair| {
            pair.strip_prefix("example=")
                .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
        })
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn from_args(args: &[String]) -> bool {
    args.iter().any(|arg| {
        arg == "--example"
            || arg
                .strip_prefix("--example=")
                .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
    })
}

pub fn requested() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let search = web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default();
        from_search(&search)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        from_args(&args)
            || crate::select::setting("ERPX_EXAMPLE")
                .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
    }
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

fn ready(title: &str, body: &str, audience_id: &str) -> bool {
    let title = title.trim();
    let body = body.trim();
    let audience_id = audience_id.trim();
    !title.is_empty()
        && utf16(title) <= 160
        && !body.is_empty()
        && utf16(body) <= 5000
        && !audience_id.is_empty()
        && utf16(audience_id) <= 160
}

fn list_line(count: usize) -> String {
    format!("list: ok ({count} rows)")
}

fn create_line(receipt: &PostedNotice) -> String {
    format!(
        "create: ok (id={}, recipients={})",
        receipt.id, receipt.recipient_count
    )
}

fn verdict_line(want_id: &str, want_title: &str, want_body: &str, got: Option<&Notice>) -> String {
    match got {
        None => format!("read back: not found (id={want_id})"),
        Some(got) if got.id == want_id && got.title == want_title && got.body == want_body => {
            "read back: match (id, title and body agree with the created notice)".to_owned()
        }
        Some(got) => format!(
            "read back: mismatch (want id={want_id} title={want_title:?} body={want_body:?}; got id={} title={:?} body={:?})",
            got.id, got.title, got.body
        ),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    List,
    Create {
        title: String,
        body: String,
        audience_id: String,
        key: String,
    },
    ReadBack {
        id: String,
        title: String,
        body: String,
    },
}

impl Step {
    fn label(&self) -> &'static str {
        match self {
            Step::List => "list",
            Step::Create { .. } => "create",
            Step::ReadBack { .. } => "read back",
        }
    }
}

fn running_line(step: &Step) -> String {
    format!("running {}…", step.label())
}

fn retry_label(step: &Step) -> String {
    format!("Retry {}", step.label())
}

fn retry_hint(step: &Step) -> &'static str {
    match step {
        Step::List => "Retry loads the rows again.",
        Step::Create { .. } => {
            "Retry reuses the same idempotency key, so the notice is not posted twice."
        }
        Step::ReadBack { .. } => "Retry reads the same notice again.",
    }
}

fn retry_step(failed: &Option<Step>) -> Option<Step> {
    failed.clone()
}

fn create_step(
    title: &str,
    body: &str,
    audience_id: &str,
    key: Option<String>,
) -> Result<Step, String> {
    match key {
        Some(key) if !key.is_empty() => Ok(Step::Create {
            title: title.trim().to_owned(),
            body: body.trim().to_owned(),
            audience_id: audience_id.trim().to_owned(),
            key,
        }),
        _ => Err("create: invalid request: a valid posting key is required".to_owned()),
    }
}

#[derive(Clone, Debug)]
enum Outcome {
    Listed(Vec<Notice>),
    Created(PostedNotice),
    ReadBack(Option<Notice>),
}

fn stored_selector() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::select::stored_company_selector()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

fn port_context(
    held: Option<erpx_client::Context>,
    fallback: Option<erpx_client::Context>,
    denied: bool,
) -> Option<erpx_client::Context> {
    crate::select::resolve_context(held, fallback, denied)
        .ok()
        .flatten()
}

fn live_port() -> Option<Arc<dyn AppsPort>> {
    let stand = crate::select::stand("APPS");
    let mut inbox = erpx_client::HttpInbox::new(
        stand.base.clone(),
        stand.slug.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(stored_selector());
    let denied = crate::select::bootstrap_denied(&mut inbox);
    let held = inbox.context().cloned();
    let context = port_context(held, crate::select::context("APPS"), denied)?;
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    let mut http = HttpAppsPort::new(
        stand.base,
        stand.slug,
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = user_id {
        http = http.with_context_user(user_id);
    }
    Some(Arc::new(http))
}

#[component]
pub fn ExampleRoot() -> Element {
    let _selector = erpx_ui::provide_company_selector();
    rsx! {
        div { class: "fx-root",
            style { "{CSS}" }
            ExamplePage {}
        }
    }
}

#[component]
fn ExamplePage() -> Element {
    let port = use_signal(live_port);
    let has_port = port.read().is_some();
    let audience0 = port
        .read()
        .clone()
        .and_then(|opened| opened.company_audience())
        .unwrap_or_default();
    let mut intent = use_signal(|| if has_port { Some(Step::List) } else { None });
    let mut title = use_signal(String::new);
    let mut body = use_signal(String::new);
    let mut audience_id = use_signal(|| audience0.clone());
    let mut rows = use_signal(Vec::<Notice>::new);
    let mut steps = use_signal(Vec::<String>::new);
    let mut failed = use_signal(|| None::<Step>);
    let run = use_resource(move || async move {
        match (port.read().clone(), intent.read().clone()) {
            (Some(p), Some(Step::List)) => p
                .list_notices()
                .await
                .map(|page| Some(Outcome::Listed(page.items))),
            (
                Some(p),
                Some(Step::Create {
                    title,
                    body,
                    audience_id,
                    key,
                }),
            ) => p
                .publish_notice(&title, &body, NoticeAudience::Company, &audience_id, &key)
                .await
                .map(|receipt| Some(Outcome::Created(receipt))),
            (Some(p), Some(Step::ReadBack { id, .. })) => p
                .get_notice(&id)
                .await
                .map(|notice| Some(Outcome::ReadBack(notice))),
            _ => Ok(None),
        }
    });
    use_effect(move || {
        let got = run.read().clone();
        let Some(step) = intent.read().clone() else {
            return;
        };
        match got {
            Some(Ok(Some(Outcome::Listed(items)))) if matches!(step, Step::List) => {
                steps.write().push(list_line(items.len()));
                rows.set(items);
                failed.set(None);
                intent.set(None);
            }
            Some(Ok(Some(Outcome::Created(receipt)))) if matches!(step, Step::Create { .. }) => {
                let Step::Create { title, body, .. } = step else {
                    return;
                };
                steps.write().push(create_line(&receipt));
                failed.set(None);
                intent.set(Some(Step::ReadBack {
                    id: receipt.id,
                    title,
                    body,
                }));
                let mut again = run;
                again.restart();
            }
            Some(Ok(Some(Outcome::ReadBack(got)))) if matches!(step, Step::ReadBack { .. }) => {
                let Step::ReadBack { id, title, body } = step else {
                    return;
                };
                steps
                    .write()
                    .push(verdict_line(&id, &title, &body, got.as_ref()));
                failed.set(None);
                intent.set(None);
            }
            Some(Err(error)) => {
                steps.write().push(format!("{}: {error}", step.label()));
                failed.set(Some(step));
                intent.set(None);
            }
            _ => {}
        }
    });
    let title_now = title.read().clone();
    let body_now = body.read().clone();
    let audience_now = audience_id.read().clone();
    let busy_step = intent.read().clone();
    let busy = busy_step.is_some() && run.read().is_none();
    let running_now = busy_step.as_ref().map(running_line).unwrap_or_default();
    let failed_now = failed.read().clone();
    let retry_now = failed_now.as_ref().map(retry_label).unwrap_or_default();
    let retry_hint_now = failed_now.as_ref().map(retry_hint).unwrap_or_default();
    let can_create = ready(&title_now, &body_now, &audience_now) && !busy;
    let rows_now = rows.read().clone();
    let steps_now = steps.read().clone();
    let load = move |_| {
        failed.set(None);
        intent.set(Some(Step::List));
        let mut again = run;
        again.restart();
    };
    let retry = move |_| {
        let held = failed.read().clone();
        let Some(step) = retry_step(&held) else {
            return;
        };
        failed.set(None);
        intent.set(Some(step));
        let mut again = run;
        again.restart();
    };
    let create = move |_| {
        let step = create_step(
            &title.read(),
            &body.read(),
            &audience_id.read(),
            erpx_client::new_intent_nonce(),
        );
        let step = match step {
            Ok(step) => step,
            Err(line) => {
                steps.write().push(line);
                return;
            }
        };
        failed.set(None);
        intent.set(Some(step));
        let mut again = run;
        again.restart();
    };
    if port.read().is_none() {
        return rsx! {
            section { class: "fx-card", aria_label: "Example sign in required",
                h1 { "Sign in required" }
                p { class: "fx-muted", "Sign in and choose a company workspace to open the example." }
            }
        };
    }
    rsx! {
        section { class: "fx-card", aria_label: "Example read and write through Rust",
            h1 { "Example: reads and writes through Rust" }
            p {
                "Lists notices from the Rust server, creates one notice, then reads it back by id. "
                "Rows shown here are server rows; nothing is stored in this page."
            }
            div { class: "fx-row",
                label { "Title "
                    input {
                        id: "fx-example-title",
                        class: "fx-input",
                        type: "text",
                        value: "{title_now}",
                        placeholder: "Fixture notice title",
                        aria_label: "Fixture notice title",
                        oninput: move |evt| title.set(evt.value()),
                    }
                }
                label { "Company audience ID "
                    input {
                        id: "fx-example-audience",
                        class: "fx-input",
                        type: "text",
                        value: "{audience_now}",
                        placeholder: "Company ID",
                        aria_label: "Company audience ID",
                        oninput: move |evt| audience_id.set(evt.value()),
                    }
                }
            }
            label { "Body "
                textarea {
                    id: "fx-example-body",
                    class: "fx-input",
                    value: "{body_now}",
                    placeholder: "Fixture notice body",
                    aria_label: "Fixture notice body",
                    oninput: move |evt| body.set(evt.value()),
                }
            }
            div { class: "fx-row",
                button {
                    id: "fx-example-list-btn",
                    class: "fx-btn fx-btn-ghost",
                    type: "button",
                    disabled: busy,
                    onclick: load,
                    "Load rows"
                }
                button {
                    id: "fx-example-create-btn",
                    class: "fx-btn fx-btn-primary",
                    type: "button",
                    disabled: !can_create,
                    onclick: create,
                    "Create and read back"
                }
                if busy {
                    span {
                        class: "fx-muted",
                        role: "status",
                        aria_live: "polite",
                        aria_busy: "true",
                        "{running_now}"
                    }
                }
            }
            if failed_now.is_some() {
                div { class: "fx-row",
                    button {
                        id: "fx-example-retry-btn",
                        class: "fx-btn fx-btn-primary",
                        type: "button",
                        disabled: busy,
                        autofocus: true,
                        aria_label: "{retry_now}",
                        onclick: retry,
                        "{retry_now}"
                    }
                    span { class: "fx-muted", role: "alert", "{retry_hint_now}" }
                }
            }
            div { id: "fx-example-status", role: "status", aria_label: "Example steps",
                for (i, line) in steps_now.iter().enumerate() {
                    p { key: "{i}", "{line}" }
                }
            }
            ul { id: "fx-example-rows", aria_label: "Notice rows from the server",
                for row in rows_now.iter() {
                    li { key: "{row.id}",
                        "{row.id} · {row.title} · accepted {row.accepted} · delivered {row.delivered} · {row.created_at}"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Step, create_line, create_step, from_args, from_search, list_line, port_context, ready,
        retry_hint, retry_label, retry_step, running_line, verdict_line,
    };
    use erpx_apps_product_ui::{AppsPort, HttpAppsPort, Notice, PostedNotice};
    use erpx_client::{Transport, TransportResponse};
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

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
    struct Fake {
        calls: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        replies: Arc<Mutex<VecDeque<TransportResponse>>>,
    }

    impl Fake {
        fn new(replies: Vec<TransportResponse>) -> Self {
            Self {
                replies: Arc::new(Mutex::new(replies.into_iter().collect())),
                ..Self::default()
            }
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls lock").push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.replies
                .lock()
                .expect("replies lock")
                .pop_front()
                .ok_or_else(|| "no fake reply".to_owned())
        }
    }

    impl Transport for Fake {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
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

    fn ok(body: &str) -> TransportResponse {
        TransportResponse {
            status: 200,
            body: body.to_owned(),
        }
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn search_and_args_gate_the_example_page() {
        assert!(from_search("?example=1"));
        assert!(from_search("?product=finance&example=true"));
        assert!(from_search("?example=TRUE"));
        assert!(from_search("?example=True"));
        assert!(!from_search("?example=0"));
        assert!(!from_search("?example=false"));
        assert!(!from_search("?product=finance"));
        assert!(!from_search(""));
        assert!(from_args(&["--example".to_owned()]));
        assert!(from_args(&["--example=true".to_owned()]));
        assert!(from_args(&["--example=TRUE".to_owned()]));
        assert!(!from_args(&["--example=false".to_owned()]));
        assert!(!from_args(&["--product=finance".to_owned()]));
    }

    #[test]
    fn ready_matches_the_notice_bounds() {
        assert!(ready("Fixture title", "Fixture body", "company-1"));
        assert!(ready(
            "  Fixture title  ",
            "  Fixture body  ",
            "  company-1  "
        ));
        assert!(!ready("", "Fixture body", "company-1"));
        assert!(!ready("   ", "Fixture body", "company-1"));
        assert!(!ready("Fixture title", "", "company-1"));
        assert!(!ready("Fixture title", "Fixture body", ""));
        let title160 = "a".repeat(160);
        let title161 = "a".repeat(161);
        assert!(ready(&title160, "body", "company-1"));
        assert!(!ready(&title161, "body", "company-1"));
        let body5000 = "a".repeat(5000);
        let body5001 = "a".repeat(5001);
        assert!(ready("title", &body5000, "company-1"));
        assert!(!ready("title", &body5001, "company-1"));
        let audience160 = "a".repeat(160);
        let audience161 = "a".repeat(161);
        assert!(ready("title", "body", &audience160));
        assert!(!ready("title", "body", &audience161));
    }

    #[test]
    fn step_lines_render_server_values_verbatim() {
        assert_eq!(list_line(0), "list: ok (0 rows)");
        assert_eq!(list_line(3), "list: ok (3 rows)");
        assert_eq!(
            create_line(&PostedNotice {
                id: "notice-9".to_owned(),
                recipient_count: 3,
            }),
            "create: ok (id=notice-9, recipients=3)"
        );
        assert_eq!(Step::List.label(), "list");
        assert_eq!(
            Step::ReadBack {
                id: "n".to_owned(),
                title: "t".to_owned(),
                body: "b".to_owned(),
            }
            .label(),
            "read back"
        );
    }

    #[test]
    fn verdict_distinguishes_match_mismatch_and_missing() {
        let got = Notice {
            id: "notice-9".to_owned(),
            title: "Fixture title".to_owned(),
            body: "Fixture body".to_owned(),
            accepted: 3,
            delivered: 3,
            created_at: 1710000001,
        };
        assert_eq!(
            verdict_line("notice-9", "Fixture title", "Fixture body", Some(&got)),
            "read back: match (id, title and body agree with the created notice)"
        );
        assert_eq!(
            verdict_line("notice-9", "Other title", "Fixture body", Some(&got)),
            "read back: mismatch (want id=notice-9 title=\"Other title\" body=\"Fixture body\"; got id=notice-9 title=\"Fixture title\" body=\"Fixture body\")"
        );
        assert_eq!(
            verdict_line("notice-9", "Fixture title", "Fixture body", None),
            "read back: not found (id=notice-9)"
        );
    }

    #[test]
    fn list_reads_rows_through_the_typed_port() {
        let fake = Fake::new(vec![ok(
            r#"{"data":[{"id":"notice-1","title":"Fixture one","accepted_count":2,"delivered_count":2,"created_at":1710000000}]}"#,
        )]);
        let calls = fake.calls.clone();
        let port = HttpAppsPort::new("https://acme.example.test", "acme", vec![], fake);
        let page = run(port.list_notices()).expect("list notices");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "notice-1");
        assert_eq!(page.items[0].title, "Fixture one");
        assert_eq!(page.items[0].accepted, 2);
        assert_eq!(page.items[0].delivered, 2);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/inbox/notices"
        );
    }

    #[test]
    fn create_posts_once_with_key_and_read_back_matches() {
        let fake = Fake::new(vec![
            ok(r#"{"data":{"id":"notice-9","recipientCount":3}}"#),
            ok(
                r#"{"data":{"id":"notice-9","title":"Fixture title","body":"Fixture body","acceptedCount":3,"completedCount":3,"created_at":1710000001}}"#,
            ),
        ]);
        let calls = fake.calls.clone();
        let port = HttpAppsPort::new("https://acme.example.test", "acme", vec![], fake);
        let receipt = run(port.publish_notice(
            "Fixture title",
            "Fixture body",
            erpx_apps_product_ui::NoticeAudience::Company,
            "company-1",
            "example-key-00000001",
        ))
        .expect("create notice");
        assert_eq!(receipt.id, "notice-9");
        assert_eq!(receipt.recipient_count, 3);
        assert_eq!(
            create_line(&receipt),
            "create: ok (id=notice-9, recipients=3)"
        );
        let got = run(port.get_notice("notice-9"))
            .expect("read back notice")
            .expect("notice present");
        assert_eq!(
            verdict_line("notice-9", "Fixture title", "Fixture body", Some(&got)),
            "read back: match (id, title and body agree with the created notice)"
        );
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/inbox/notices"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("example-key-00000001")
        );
        assert_eq!(
            header(&calls[0].2, "content-type"),
            Some("application/json")
        );
        let sent: serde_json::Value = serde_json::from_str(&calls[0].3).expect("sent body is json");
        assert_eq!(sent["title"], "Fixture title");
        assert_eq!(sent["body"], "Fixture body");
        assert_eq!(sent["audience"]["kind"], "company");
        assert_eq!(sent["audience"]["id"], "company-1");
        assert_eq!(calls[1].0, "GET");
        assert_eq!(
            calls[1].1,
            "https://acme.example.test/api/v1/holdings/acme/inbox/notices/notice-9"
        );
    }

    #[test]
    fn create_error_renders_the_server_message_verbatim() {
        let fake = Fake::new(vec![TransportResponse {
            status: 422,
            body: r#"{"error":{"code":"NO_RECIPIENTS","message":"No recipients matched the audience."}}"#
                .to_owned(),
        }]);
        let port = HttpAppsPort::new("https://acme.example.test", "acme", vec![], fake);
        let error = run(port.publish_notice(
            "Fixture title",
            "Fixture body",
            erpx_apps_product_ui::NoticeAudience::Company,
            "company-1",
            "example-key-00000001",
        ))
        .expect_err("create must fail closed");
        assert_eq!(
            error.to_string(),
            "invalid request: No recipients matched the audience."
        );
        assert_eq!(
            format!("create: {error}"),
            "create: invalid request: No recipients matched the audience."
        );
    }

    #[test]
    fn create_without_a_posting_key_fails_before_dispatch() {
        let line = "create: invalid request: a valid posting key is required".to_owned();
        assert_eq!(
            create_step("Fixture title", "Fixture body", "company-1", None),
            Err(line.clone())
        );
        assert_eq!(
            create_step(
                "Fixture title",
                "Fixture body",
                "company-1",
                Some(String::new())
            ),
            Err(line)
        );
        assert_eq!(
            create_step(
                "  Fixture title  ",
                "  Fixture body  ",
                "  company-1  ",
                Some("example-key-00000001".to_owned())
            ),
            Ok(Step::Create {
                title: "Fixture title".to_owned(),
                body: "Fixture body".to_owned(),
                audience_id: "company-1".to_owned(),
                key: "example-key-00000001".to_owned(),
            })
        );
        let source = include_str!("example.rs");
        let needle = concat!("new_intent_nonce().", "unwrap_or_default()");
        assert!(!source.contains(needle));
    }

    #[test]
    fn retry_reuses_the_failed_step_verbatim() {
        let create = Step::Create {
            title: "Fixture title".to_owned(),
            body: "Fixture body".to_owned(),
            audience_id: "company-1".to_owned(),
            key: "example-key-00000001".to_owned(),
        };
        assert_eq!(retry_step(&Some(create.clone())), Some(create));
        let Step::Create { key, .. } = retry_step(&Some(Step::Create {
            title: "Fixture title".to_owned(),
            body: "Fixture body".to_owned(),
            audience_id: "company-1".to_owned(),
            key: "example-key-00000001".to_owned(),
        }))
        .expect("create retry") else {
            panic!("create retry keeps the create step");
        };
        assert_eq!(key, "example-key-00000001");
        let read_back = Step::ReadBack {
            id: "notice-9".to_owned(),
            title: "Fixture title".to_owned(),
            body: "Fixture body".to_owned(),
        };
        assert_eq!(retry_step(&Some(read_back.clone())), Some(read_back));
        assert_eq!(retry_step(&Some(Step::List)), Some(Step::List));
        assert_eq!(retry_step(&None), None);
    }

    #[test]
    fn pending_and_retry_lines_name_the_failed_step() {
        assert_eq!(running_line(&Step::List), "running list…");
        assert_eq!(
            running_line(&Step::Create {
                title: "t".to_owned(),
                body: "b".to_owned(),
                audience_id: "company-1".to_owned(),
                key: "k".to_owned(),
            }),
            "running create…"
        );
        assert_eq!(retry_label(&Step::List), "Retry list");
        assert_eq!(
            retry_label(&Step::ReadBack {
                id: "notice-9".to_owned(),
                title: "t".to_owned(),
                body: "b".to_owned(),
            }),
            "Retry read back"
        );
        assert_eq!(retry_hint(&Step::List), "Retry loads the rows again.");
        assert_eq!(
            retry_hint(&Step::ReadBack {
                id: "notice-9".to_owned(),
                title: "t".to_owned(),
                body: "b".to_owned(),
            }),
            "Retry reads the same notice again."
        );
        assert!(
            retry_hint(&Step::Create {
                title: "t".to_owned(),
                body: "b".to_owned(),
                audience_id: "company-1".to_owned(),
                key: "k".to_owned(),
            })
            .contains("same idempotency key")
        );
    }

    #[test]
    fn failed_operations_offer_a_focusable_retry() {
        let source = include_str!("example.rs");
        assert!(source.contains("fx-example-retry-btn"));
        assert!(source.contains("autofocus: true"));
        assert!(source.contains("failed.set(Some(step))"));
        assert!(source.contains("aria_live: \"polite\""));
    }

    #[test]
    fn mount_bootstraps_context_before_building_the_port() {
        let source = include_str!("example.rs");
        let boot = source
            .find("crate::select::bootstrap_denied(&mut inbox)")
            .expect("bootstrap");
        let build = source.find("HttpAppsPort::new").expect("port build");
        assert!(boot < build);
        let production = &source[..source.find("#[cfg(test)]").expect("tests")];
        let resolve = production.find("port_context(held").expect("resolved context");
        let gate = production.find("port.read().is_none()").expect("sign-in gate");
        let create = production.find("fx-example-create-btn").expect("create button");
        assert!(boot < resolve && resolve < build);
        assert!(gate < create);
        assert!(production.contains("Sign in required"));
        assert!(production.contains("fn live_port() -> Option<Arc<dyn AppsPort>>"));
        let actor = production
            .find(".and_then(|work| work.user_id().map(str::to_owned))")
            .expect("context user");
        assert!(boot < resolve && resolve < actor && actor < build);
        assert_eq!(
            production.matches("inbox\n        .work_context()").count(),
            1
        );
        assert_eq!(production.matches(".with_context_user(user_id)").count(), 1);
        let stamp = production
            .find(".with_context_user(user_id)")
            .expect("context user stamp");
        assert!(build < stamp);
    }

    #[test]
    fn denied_or_contested_context_never_opens_the_example_port() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let live = ctx("co-acme", "as-7", 4, 2);
        let fallback = ctx("co-acme", "as-7", 4, 2);
        for closed in [
            port_context(Some(live.clone()), Some(fallback.clone()), true),
            port_context(None, Some(fallback.clone()), true),
            port_context(Some(live.clone()), None, true),
            port_context(None, None, true),
            port_context(None, None, false),
        ] {
            assert_eq!(closed, None);
        }
        for contested in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
        ] {
            assert_eq!(
                port_context(Some(live.clone()), Some(contested.clone()), false),
                None
            );
            assert_eq!(port_context(Some(contested), Some(live.clone()), false), None);
        }
        let agreed = port_context(Some(live.clone()), Some(fallback.clone()), false)
            .expect("agreed context");
        assert_eq!(agreed.company(), "co-acme");
        assert_eq!(agreed.assignment(), "as-7");
        assert_eq!(agreed.revision(), 4);
        assert_eq!(agreed.assignment_version(), 2);
        assert!(port_context(None, Some(fallback), false).is_some());
        assert!(port_context(Some(live), None, false).is_some());
    }
}
