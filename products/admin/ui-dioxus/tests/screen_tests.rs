use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_admin_product_ui::port::{
    AdminError, AdminPort, EvidenceWorkspace, Fut, HttpAdminPort, Invocation, KINDS,
    RecordDetail, RecordKind, Session,
};
use erpx_admin_product_ui::screens::{
    error_line, invocation_row, replay_held, retryable, session_row, workspace_rows,
};
use erpx_client::{Context, Transport, TransportResponse};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

type Call = (String, String, Vec<(String, String)>);

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<Call>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

fn http(transport: Rec) -> HttpAdminPort<Rec> {
    HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

struct Mock;

impl AdminPort for Mock {
    fn get_record<'a>(&'a self, kind: RecordKind, _id: &'a str) -> Fut<'a, Option<RecordDetail>> {
        Box::pin(async move {
            Err(AdminError::Unavailable(format!(
                "{} record read is not available in this workspace.",
                kind.as_str()
            )))
        })
    }
}

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

const INVOCATION_BODY: &str = r#"{"data":{"kind":"invocation","record":{"id":"ai-1","session_id":"s-1","turn_id":"t-1","company_id":"co1","user_id":"u1","agent_version_id":"v1","question_digest":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","sources_digest":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","outcome":"succeeded","input_tokens":120,"output_tokens":45,"error":null,"created_at":1730000000000}},"context":{}}"#;

const SESSION_BODY: &str = r#"{"data":{"kind":"session","record":{"id":"s-1","company_id":"co1","user_id":"u1","assignment_id":"asg1","conversation_key":"conv-1","generation":2,"created_at":1730000000000,"status":"active","expires_at":1730003600000,"legal_hold":false,"hold_reason":null,"version":3,"last_used_at":1730001000000,"updated_at":1730001000000,"effective_status":"active"}},"context":{}}"#;

const NOT_FOUND_BODY: &str = r#"{"error":{"code":"AGENT_RECORD_NOT_FOUND","message":"Agent record not found in this work scope."}}"#;

const GENERIC_404_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;

const DENIED_BODY: &str = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;

fn sample_invocation() -> Invocation {
    Invocation {
        id: "ai-1".into(),
        session_id: "s-1".into(),
        turn_id: "t-1".into(),
        company_id: "co1".into(),
        user_id: "u1".into(),
        agent_version_id: Some("v1".into()),
        question_digest: DIGEST.into(),
        sources_digest: DIGEST.into(),
        outcome: "succeeded".into(),
        input_tokens: Some(120),
        output_tokens: Some(45),
        error: None,
        created_at: 1730000000000,
    }
}

fn sample_session() -> Session {
    Session {
        id: "s-1".into(),
        company_id: "co1".into(),
        user_id: "u1".into(),
        assignment_id: "asg1".into(),
        conversation_key: "conv-1".into(),
        generation: 2,
        created_at: 1730000000000,
        status: "active".into(),
        expires_at: 1730003600000,
        legal_hold: false,
        hold_reason: None,
        version: 3,
        last_used_at: 1730001000000,
        updated_at: 1730001000000,
        effective_status: "active".into(),
    }
}

#[test]
fn http_get_invocation_reads_by_id_not_workspace() {
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = http(rec.clone());
    let got = run(port.get_invocation("ai-1")).expect("invocation read");
    let row = got.expect("some invocation");
    assert_eq!(row, sample_invocation());
    assert_eq!(row.question_digest.len(), 64);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/ai-1"
    );
}

#[test]
fn http_get_session_reads_by_id_not_workspace() {
    let rec = Rec::new(200, SESSION_BODY);
    let port = http(rec.clone());
    let got = run(port.get_session("s-1")).expect("session read");
    let row = got.expect("some session");
    assert_eq!(row, sample_session());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/session/s-1"
    );
}

#[test]
fn http_get_record_dispatches_evidence_kinds() {
    let rec = Rec::new(200, SESSION_BODY);
    let port = http(rec.clone());
    let got = run(port.get_record(RecordKind::AgentSession, "s-1")).expect("record read");
    assert_eq!(
        got.map(|detail| detail.id().to_owned()),
        Some("s-1".to_owned())
    );
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = http(rec);
    let got = run(port.get_record(RecordKind::AgentInvocation, "ai-1")).expect("record read");
    assert_eq!(got, Some(RecordDetail::Invocation(sample_invocation())));
}

#[test]
fn http_evidence_not_found_is_none_not_error() {
    let rec = Rec::new(404, NOT_FOUND_BODY);
    let port = http(rec.clone());
    assert_eq!(run(port.get_invocation("gone")).expect("read"), None);
    assert_eq!(run(port.get_session("gone")).expect("read"), None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/gone"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/session/gone"
    );
}

#[test]
fn http_generic_404_is_not_found_error_not_none() {
    let port = http(Rec::new(404, GENERIC_404_BODY));
    let err = run(port.get_invocation("ai-1")).expect_err("generic 404 must fail");
    assert_eq!(err, AdminError::NotFound);
    let port = http(Rec::new(404, GENERIC_404_BODY));
    let err = run(port.get_session("s-1")).expect_err("generic 404 must fail");
    assert_eq!(err, AdminError::NotFound);
}

#[test]
fn http_record_kind_mismatch_is_unavailable() {
    let port = http(Rec::new(200, SESSION_BODY));
    let err = run(port.get_invocation("ai-1")).expect_err("kind mismatch must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("record kind mismatch in Agent evidence response".into())
    );
    let workspace = r#"{"data":{"now":1,"invocations":[],"sessions":[]},"context":{}}"#;
    let port = http(Rec::new(200, workspace));
    let err = run(port.get_session("s-1")).expect_err("workspace shape must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("record kind mismatch in Agent evidence response".into())
    );
    let missing = r#"{"data":{"kind":"invocation"},"context":{}}"#;
    let port = http(Rec::new(200, missing));
    let err = run(port.get_invocation("ai-1")).expect_err("missing record must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("missing record in Agent evidence response".into())
    );
}

#[test]
fn http_invocation_id_mismatch_and_malformed_are_unavailable() {
    let mismatched = INVOCATION_BODY.replace(r#""id":"ai-1""#, r#""id":"ai-9""#);
    assert_ne!(mismatched, INVOCATION_BODY);
    let port = http(Rec::new(200, &mismatched));
    let err = run(port.get_invocation("ai-1")).expect_err("mismatched id must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("invocation id mismatch".into())
    );
    let bad_digest = INVOCATION_BODY.replace(DIGEST, "not-a-digest");
    assert_ne!(bad_digest, INVOCATION_BODY);
    let port = http(Rec::new(200, &bad_digest));
    let err = run(port.get_invocation("ai-1")).expect_err("bad digest must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("malformed invocation row".into())
    );
    let bad_outcome = INVOCATION_BODY.replace(r#""outcome":"succeeded""#, r#""outcome":"pending""#);
    let port = http(Rec::new(200, &bad_outcome));
    let err = run(port.get_invocation("ai-1")).expect_err("bad outcome must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("malformed invocation row".into())
    );
    let port = http(Rec::new(200, "not json"));
    let err = run(port.get_invocation("ai-1")).expect_err("malformed json must fail");
    assert!(matches!(err, AdminError::Unavailable(_)));
}

#[test]
fn http_session_id_mismatch_and_inconsistent_rows_are_unavailable() {
    let mismatched = SESSION_BODY.replace(r#""id":"s-1""#, r#""id":"s-9""#);
    assert_ne!(mismatched, SESSION_BODY);
    let port = http(Rec::new(200, &mismatched));
    let err = run(port.get_session("s-1")).expect_err("mismatched id must fail");
    assert_eq!(err, AdminError::Unavailable("session id mismatch".into()));
    let hold = SESSION_BODY.replace(r#""legal_hold":false"#, r#""legal_hold":true"#);
    let port = http(Rec::new(200, &hold));
    let err = run(port.get_session("s-1")).expect_err("hold without reason must fail");
    assert_eq!(err, AdminError::Unavailable("malformed session row".into()));
    let expired_active = SESSION_BODY.replace(r#""status":"active""#, r#""status":"expired""#);
    let port = http(Rec::new(200, &expired_active));
    let err = run(port.get_session("s-1")).expect_err("expired active must fail");
    assert_eq!(err, AdminError::Unavailable("malformed session row".into()));
}

#[test]
fn http_transport_and_denied_are_errors_not_none() {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    let err = run(port.get_invocation("ai-1")).expect_err("transport must fail");
    assert_eq!(err, AdminError::Unavailable("connection refused".into()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/ai-1"
    );
    let rec = Rec::down("connection refused");
    let port = http(rec);
    let err = run(port.get_session("s-1")).expect_err("transport must fail");
    assert_eq!(err, AdminError::Unavailable("connection refused".into()));
    let port = http(Rec::new(403, DENIED_BODY));
    let err = run(port.get_invocation("ai-1")).expect_err("denied must fail");
    assert_eq!(err, AdminError::Forbidden);
    let port = http(Rec::new(403, DENIED_BODY));
    let err = run(port.get_session("s-1")).expect_err("denied must fail");
    assert_eq!(err, AdminError::Forbidden);
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in."}}"#,
    ));
    let err = run(port.get_session("s-1")).expect_err("denied must fail");
    assert_eq!(err, AdminError::Unauthorized);
}

#[test]
fn http_unsupported_kinds_fail_closed_without_transport() {
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = http(rec.clone());
    for kind in KINDS {
        if kind.evidence_kind().is_some() {
            continue;
        }
        let err = run(port.get_record(kind, "any-1")).expect_err("unsupported kind must fail");
        assert_eq!(
            err,
            AdminError::Unavailable(format!(
                "{} record read is not available in this workspace.",
                kind.as_str()
            ))
        );
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_empty_id_and_slug_are_invalid_without_transport() {
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = http(rec.clone());
    let err = run(port.get_invocation("")).expect_err("empty id must fail");
    assert_eq!(err, AdminError::Invalid("record id is required".into()));
    let err = run(port.get_session("")).expect_err("empty id must fail");
    assert_eq!(err, AdminError::Invalid("record id is required".into()));
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    let err = run(port.get_invocation("ai-1")).expect_err("empty slug must fail");
    assert_eq!(err, AdminError::Invalid("holding slug is required".into()));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_context_headers_are_forwarded_and_stale_headers_replaced() {
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    let _ = run(port.get_invocation("ai-1")).expect("invocation read");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    let headers = &calls[0].2;
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1")
    );
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "x-erpx-context-assignment" && value == "asg1")
    );
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "x-erpx-context-revision" && value == "7")
    );
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "x-erpx-workspace-branch" && value == "bkk")
    );
    assert!(!headers.iter().any(|(_, value)| value == "stale"));
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "accept" && value == "application/json")
    );
}

#[test]
fn mock_record_reads_fail_closed_not_fabricated() {
    let err = run(Mock.get_invocation("ai-1")).expect_err("mock invocation must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable(
            "agent_invocation record read is not available in this workspace.".into()
        )
    );
    let err = run(Mock.get_session("s-1")).expect_err("mock session must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable(
            "agent_session record read is not available in this workspace.".into()
        )
    );
    let err =
        run(Mock.get_record(RecordKind::IamGroup, "g1")).expect_err("mock group must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable("iam_group record read is not available in this workspace.".into())
    );
}

#[test]
fn record_kinds_cover_every_admin_record_kind() {
    assert_eq!(KINDS.len(), 24);
    let mut names: Vec<&str> = KINDS.iter().map(|kind| kind.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 24);
    let evidence: Vec<&str> = KINDS
        .iter()
        .filter(|kind| kind.evidence_kind().is_some())
        .map(|kind| kind.as_str())
        .collect();
    assert_eq!(evidence, vec!["agent_invocation", "agent_session"]);
}

#[test]
fn screen_rows_and_error_lines() {
    let invocation = sample_invocation();
    let row = invocation_row(&invocation);
    assert_eq!(row.id, "ai-1");
    assert_eq!(row.title, "ai-1");
    assert_eq!(row.sub, "succeeded · v1");
    assert_eq!(row.amount, "165 tok");
    let session = sample_session();
    let row = session_row(&session);
    assert_eq!(row.id, "s-1");
    assert_eq!(row.sub, "active · u1");
    assert_eq!(row.amount, "");
    assert_eq!(
        error_line(&AdminError::Unauthorized),
        "Sign-in required — your session has expired. Sign in again, then try again."
    );
    assert_eq!(
        error_line(&AdminError::NotFound),
        "That record was not found."
    );
    assert_eq!(
        error_line(&AdminError::Forbidden),
        "You don't have permission to do this in this workspace. Ask an administrator if you need access."
    );
    assert_eq!(error_line(&AdminError::Invalid("bad".into())), "bad");
    assert!(retryable(&AdminError::Unauthorized));
    assert!(retryable(&AdminError::Forbidden));
    assert!(retryable(&AdminError::Unavailable("down".into())));
    assert!(!retryable(&AdminError::NotFound));
    assert!(!retryable(&AdminError::Invalid("bad".into())));
    assert!(replay_held(
        &Some(invocation),
        Some(&AdminError::Unavailable("down".into()))
    ));
    assert!(!replay_held(
        &None::<Invocation>,
        Some(&AdminError::Unavailable("down".into()))
    ));
}

#[test]
fn invocation_token_total_saturates_instead_of_overflowing() {
    let mut huge = sample_invocation();
    huge.input_tokens = Some(i64::MAX);
    huge.output_tokens = Some(i64::MAX);
    assert_eq!(invocation_row(&huge).amount, "9223372036854775807 tok");
    let mut partial = sample_invocation();
    partial.output_tokens = None;
    partial.input_tokens = Some(7);
    assert_eq!(invocation_row(&partial).amount, "7 tok");
}

#[test]
fn css_fallbacks_are_canonical_horizon_pulse_values() {
    let css = include_str!("../src/admin.css");
    for want in [
        "var(--ui-brand,#2f69f5)",
        "var(--ui-brand-strong,#2457d6)",
        "var(--ui-brand-soft,#eaf0ff)",
        "var(--ui-ink-strong,#182534)",
        "var(--ui-muted,#586577)",
        "var(--ui-line,#dce2e9)",
        "var(--ui-line-strong,#b9c4d1)",
        "var(--ui-red,#a43f39)",
        "var(--ui-radius-md,9px)",
        "var(--ui-ease-standard,cubic-bezier(0.2,0,0,1))",
    ] {
        assert!(css.contains(want), "{want}");
    }
    for legacy in [
        "#1d5fb8", "#17202b", "#62748a", "#d8e0ea", "#e6ecf2", "#b9cbdf", "#eef4fc", "#b3261e",
    ] {
        assert!(!css.contains(legacy), "{legacy}");
    }
    assert!(css.contains("@media (prefers-reduced-motion:reduce)"));
    assert!(css.contains(":focus-visible"));
}

#[test]
fn text_bounds_count_unicode_scalars_not_bytes() {
    let wide_user = INVOCATION_BODY.replace(
        r#""user_id":"u1""#,
        &format!(r#""user_id":"{}""#, "é".repeat(200)),
    );
    let port = http(Rec::new(200, &wide_user));
    let row = run(port.get_invocation("ai-1"))
        .expect("200-scalar multibyte user id must parse")
        .expect("some invocation");
    assert_eq!(row.user_id, "é".repeat(200));
    let over_user = INVOCATION_BODY.replace(
        r#""user_id":"u1""#,
        &format!(r#""user_id":"{}""#, "é".repeat(201)),
    );
    let port = http(Rec::new(200, &over_user));
    let err = run(port.get_invocation("ai-1")).expect_err("201-scalar user id must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("malformed invocation row".into())
    );
    let wide_version = INVOCATION_BODY.replace(
        r#""agent_version_id":"v1""#,
        &format!(r#""agent_version_id":"{}""#, "é".repeat(200)),
    );
    let port = http(Rec::new(200, &wide_version));
    let row = run(port.get_invocation("ai-1"))
        .expect("200-scalar multibyte version id must parse")
        .expect("some invocation");
    assert_eq!(row.agent_version_id, Some("é".repeat(200)));
    let wide_error = INVOCATION_BODY.replace(
        r#""error":null"#,
        &format!(r#""error":"{}""#, "é".repeat(2000)),
    );
    let port = http(Rec::new(200, &wide_error));
    let row = run(port.get_invocation("ai-1"))
        .expect("2000-scalar multibyte error must parse")
        .expect("some invocation");
    assert_eq!(row.error, Some("é".repeat(2000)));
    let over_error = INVOCATION_BODY.replace(
        r#""error":null"#,
        &format!(r#""error":"{}""#, "é".repeat(2001)),
    );
    let port = http(Rec::new(200, &over_error));
    let err = run(port.get_invocation("ai-1")).expect_err("2001-scalar error must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("malformed invocation row".into())
    );
    let wide_hold = SESSION_BODY
        .replace(r#""legal_hold":false"#, r#""legal_hold":true"#)
        .replace(
            r#""hold_reason":null"#,
            &format!(r#""hold_reason":"{}""#, "é".repeat(2000)),
        );
    let port = http(Rec::new(200, &wide_hold));
    let row = run(port.get_session("s-1"))
        .expect("2000-scalar multibyte hold reason must parse")
        .expect("some session");
    assert_eq!(row.hold_reason, Some("é".repeat(2000)));
    let over_hold = SESSION_BODY
        .replace(r#""legal_hold":false"#, r#""legal_hold":true"#)
        .replace(
            r#""hold_reason":null"#,
            &format!(r#""hold_reason":"{}""#, "é".repeat(2001)),
        );
    let port = http(Rec::new(200, &over_hold));
    let err = run(port.get_session("s-1")).expect_err("2001-scalar hold reason must fail");
    assert_eq!(
        err,
        AdminError::Unavailable("malformed session row".into())
    );
}

fn ws_invocation(id: &str) -> String {
    format!(
        r#"{{"id":"{id}","session_id":"s-1","turn_id":"t-1","company_id":"co1","user_id":"u1","agent_version_id":"v1","question_digest":"{DIGEST}","sources_digest":"{DIGEST}","outcome":"succeeded","input_tokens":120,"output_tokens":45,"error":null,"created_at":1730000000000}}"#
    )
}

fn ws_session(id: &str) -> String {
    format!(
        r#"{{"id":"{id}","company_id":"co1","user_id":"u1","assignment_id":"asg1","conversation_key":"conv-1","generation":2,"created_at":1730000000000,"status":"active","expires_at":1730003600000,"legal_hold":false,"hold_reason":null,"version":3,"last_used_at":1730001000000,"updated_at":1730001000000,"effective_status":"active"}}"#
    )
}

fn ws_body(now: i64, invocations: &[String], sessions: &[String]) -> String {
    format!(
        r#"{{"data":{{"now":{now},"invocations":[{}],"sessions":[{}]}},"context":{{}}}}"#,
        invocations.join(","),
        sessions.join(",")
    )
}

fn sample_workspace() -> EvidenceWorkspace {
    EvidenceWorkspace {
        now: 1730002000000,
        invocations: vec![sample_invocation()],
        sessions: vec![sample_session()],
    }
}

#[test]
fn http_get_evidence_workspace_reads_both_lists() {
    let body = ws_body(
        1730002000000,
        &[ws_invocation("ai-1")],
        &[ws_session("s-1")],
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let got = run(port.get_evidence_workspace()).expect("workspace read");
    assert_eq!(got, sample_workspace());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence"
    );
}

#[test]
fn http_evidence_workspace_empty_lists_are_ready() {
    let body = ws_body(1730002000000, &[], &[]);
    let port = http(Rec::new(200, &body));
    let got = run(port.get_evidence_workspace()).expect("workspace read");
    assert_eq!(
        got,
        EvidenceWorkspace {
            now: 1730002000000,
            invocations: Vec::new(),
            sessions: Vec::new(),
        }
    );
}

#[test]
fn http_evidence_workspace_rejects_bad_shapes_without_fabricating_rows() {
    let malformed =
        AdminError::Unavailable("malformed agent evidence workspace".into());
    let zero_now = ws_body(0, &[ws_invocation("ai-1")], &[ws_session("s-1")]);
    let port = http(Rec::new(200, &zero_now));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("now zero must fail"),
        malformed
    );
    let missing_sessions = r#"{"data":{"now":1730002000000,"invocations":[]},"context":{}}"#;
    let port = http(Rec::new(200, missing_sessions));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("missing sessions must fail"),
        malformed
    );
    let not_arrays = r#"{"data":{"now":1730002000000,"invocations":{},"sessions":[]},"context":{}}"#;
    let port = http(Rec::new(200, not_arrays));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("non-array invocations must fail"),
        malformed
    );
    let port = http(Rec::new(200, INVOCATION_BODY));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("record shape must fail"),
        malformed
    );
    let duplicates = ws_body(
        1730002000000,
        &[ws_invocation("ai-1"), ws_invocation("ai-1")],
        &[],
    );
    let port = http(Rec::new(200, &duplicates));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("duplicate ids must fail"),
        malformed
    );
    let many: Vec<String> = (0..51)
        .map(|index| ws_invocation(&format!("ai-{index}")))
        .collect();
    let over_limit = ws_body(1730002000000, &many, &[]);
    let port = http(Rec::new(200, &over_limit));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("invocation limit must fail"),
        malformed
    );
    let bad_invocation = ws_body(
        1730002000000,
        &[ws_invocation("ai-1").replace(DIGEST, "not-a-digest")],
        &[],
    );
    let port = http(Rec::new(200, &bad_invocation));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("bad invocation row must fail"),
        AdminError::Unavailable("malformed invocation row".into())
    );
    let bad_session = ws_body(
        1730002000000,
        &[],
        &[ws_session("s-1").replace(r#""legal_hold":false"#, r#""legal_hold":true"#)],
    );
    let port = http(Rec::new(200, &bad_session));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("bad session row must fail"),
        AdminError::Unavailable("malformed session row".into())
    );
    let port = http(Rec::new(200, "not json"));
    assert!(matches!(
        run(port.get_evidence_workspace()).expect_err("malformed json must fail"),
        AdminError::Unavailable(_)
    ));
}

#[test]
fn http_evidence_workspace_errors_are_not_an_empty_workspace() {
    let body = ws_body(1730002000000, &[], &[]);
    let port = http(Rec::new(403, DENIED_BODY));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("denied must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in."}}"#,
    ));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("unauthenticated must fail"),
        AdminError::Unauthorized
    );
    let port = http(Rec::new(404, GENERIC_404_BODY));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("generic 404 must fail"),
        AdminError::NotFound
    );
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_evidence_workspace())
            .expect_err("transport must fail"),
        AdminError::Unavailable("connection refused".into())
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, &body);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_evidence_workspace_fails_closed_not_fabricated() {
    let err = run(Mock.get_evidence_workspace()).expect_err("mock workspace must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable(
            "agent evidence workspace read is not available in this workspace.".into()
        )
    );
}

#[test]
fn workspace_rows_map_both_lists_and_empty_workspace() {
    let workspace = sample_workspace();
    let (invocations, sessions) = workspace_rows(&workspace);
    assert_eq!(invocations, vec![invocation_row(&workspace.invocations[0])]);
    assert_eq!(sessions, vec![session_row(&workspace.sessions[0])]);
    assert_eq!(invocations[0].sub, "succeeded · v1");
    assert_eq!(sessions[0].sub, "active · u1");
    let empty = EvidenceWorkspace {
        now: 1730002000000,
        invocations: Vec::new(),
        sessions: Vec::new(),
    };
    let (invocations, sessions) = workspace_rows(&empty);
    assert!(invocations.is_empty());
    assert!(sessions.is_empty());
}
