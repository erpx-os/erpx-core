use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_admin_product_ui::port::{
    Access, AdminError, AdminPort, Agent, AgentAction, AgentChange, AgentVersion, Assignment,
    AssignmentChange, BillingAccount, BillingAudit, BillingCost, BillingCostDraft,
    BillingEnrollment, BillingInvoice, BillingJob, BillingPeriod, BillingPlan, BillingWorkspace,
    BrandActive, BrandCategory, BrandDraft, BrandEvent, BrandIdentity, BrandLock, BrandMedia,
    BrandVersion, BrandWorkspace, EvidenceWorkspace, Fut, GovernanceWorkspace, HttpAdminPort,
    IamAssignment, IamChange, IamRole, IamWorkspace, Invocation, KINDS, Pool, PoolAction,
    PoolChange, RecordDetail, RecordKind, Session, SessionAction, SessionChange, VersionAction,
    VersionChange,
};
use erpx_admin_product_ui::screens::{
    agent_action_key, agent_action_note, agent_create_key, agent_create_ready, agent_row,
    assignment_action_key, assignment_action_note, billing_complete_key, billing_complete_note,
    billing_cost_note, billing_cost_row, billing_delete_key, billing_invoice_row, billing_money,
    billing_period_ready, billing_period_row, billing_reason_ready, billing_record_key,
    billing_record_note, billing_record_ready, billing_rows, brand_cancel_key, brand_cancel_note,
    brand_draft_row, brand_event_row, brand_identity_ready, brand_lock_key, brand_lock_note,
    brand_lock_row, brand_media_row, brand_publish_key, brand_publish_note, brand_reason_ready,
    brand_rollback_key, brand_rollback_note, brand_save_key, brand_save_note, brand_version_row,
    error_line, governance_rows, iam_assignment_row, iam_reason_ready, iam_revoke_key,
    iam_revoke_note, iam_role_row, iam_rows, invocation_row, pool_action_key, pool_action_note,
    pool_members, pool_row, replay_held, retryable, session_action_key, session_action_note,
    session_reason_ready, session_row, version_action_key, version_action_note, workspace_rows,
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
    post: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            post: Arc::new(Err("post is not used by reads".to_owned())),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            post: Arc::new(Err("post is not used by reads".to_owned())),
        }
    }

    fn posting(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err("get is not used by session changes".to_owned())),
            post: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn post_down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err("get is not used by session changes".to_owned())),
            post: Arc::new(Err(message.to_owned())),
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
        match self.post.as_ref() {
            Ok((status, reply)) => Ok(TransportResponse {
                status: *status,
                body: reply.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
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
        if kind.evidence_kind().is_some()
            || kind.governance_kind()
            || kind.brand_kind()
            || kind.billing_kind()
            || kind == RecordKind::IamAssignment
        {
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

const CHANGE_BODY: &str = r#"{"data":{"id":"s-1","version":4,"action":"hold"}}"#;

const CONFLICT_BODY: &str =
    r#"{"error":{"code":"CONFLICT","message":"Use the current session version."}}"#;

fn manage_access() -> Access {
    Access {
        ai_read: true,
        iam_read: true,
        ai_manage: true,
        iam_manage: true,
        role: Some("holding_owner".to_owned()),
    }
}

#[test]
fn access_manage_gates_split_ai_and_iam() {
    let iam_only = Access {
        ai_read: false,
        iam_read: true,
        ai_manage: false,
        iam_manage: true,
        role: Some("it_admin".to_owned()),
    };
    let ai_only = Access {
        ai_read: true,
        iam_read: false,
        ai_manage: true,
        iam_manage: false,
        role: Some("holding_owner".to_owned()),
    };
    assert_eq!(
        session_action_note(&iam_only, &sample_session(), SessionAction::Hold).as_deref(),
        Some(
            "Your role can view sessions but cannot change them. Session changes need the ai.manage permission."
        )
    );
    assert_eq!(
        pool_action_note(&iam_only, &sample_pool(), PoolAction::Retire).as_deref(),
        Some(
            "Your role can view agent pools but cannot change them. Pool changes need the ai.manage permission."
        )
    );
    assert_eq!(
        assignment_action_note(&iam_only, &sample_assignment()).as_deref(),
        Some(
            "Your role can view agent assignments but cannot change them. Assignment changes need the ai.manage permission."
        )
    );
    assert_eq!(
        version_action_note(&iam_only, &sample_version(), VersionAction::Approve).as_deref(),
        Some(
            "Your role can view agent versions but cannot change them. Version changes need the ai.manage permission."
        )
    );
    assert_eq!(
        agent_action_note(&iam_only, &sample_agent(), AgentAction::Approve).as_deref(),
        Some(
            "Your role can view agents but cannot change them. Agent changes need the ai.manage permission."
        )
    );
    assert_eq!(
        session_action_note(&ai_only, &sample_session(), SessionAction::Hold),
        None
    );
    assert_eq!(
        iam_revoke_note(&ai_only, &sample_iam_assignment()).as_deref(),
        Some(
            "Your role can view IAM assignments but cannot revoke them. Revoking an assignment needs the iam.manage permission."
        )
    );
    assert_eq!(iam_revoke_note(&iam_only, &sample_iam_assignment()), None);
}

#[test]
fn http_change_session_posts_session_entity_and_parses_reply() {
    let rec = Rec::posting(200, CHANGE_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        "  legal review  ",
        "session-key-1",
    ))
    .expect("session change");
    assert_eq!(
        got,
        SessionChange {
            id: "s-1".into(),
            version: 4,
            action: SessionAction::Hold,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""entity":"session""#), "{sent}");
    assert!(sent.contains(r#""id":"s-1""#), "{sent}");
    assert!(sent.contains(r#""action":"hold""#), "{sent}");
    assert!(sent.contains(r#""expectedVersion":3"#), "{sent}");
    assert!(sent.contains(r#""reason":"legal review""#), "{sent}");
    assert!(!sent.contains("  legal review  "), "{sent}");
    let headers = &calls[0].2;
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "session-key-1")
    );
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1")
    );
}

#[test]
fn http_change_session_serializes_release_hold_and_expire() {
    for (action, wire) in [
        (SessionAction::ReleaseHold, "release-hold"),
        (SessionAction::Expire, "expire"),
    ] {
        assert_eq!(SessionAction::parse(wire), Some(action));
        let body = format!(r#"{{"data":{{"id":"s-1","version":4,"action":"{wire}"}}}}"#);
        let rec = Rec::posting(200, &body);
        let port = http(rec.clone());
        let got = run(port.change_session(
            "s-1",
            action,
            3,
            "legal review",
            "session-key-1",
        ))
        .expect("session change");
        assert_eq!(got.action, action);
        assert_eq!(got.version, 4);
        let sent = rec.calls()[0].0.clone();
        assert!(sent.contains(&format!(r#""action":"{wire}""#)), "{sent}");
    }
    assert_eq!(SessionAction::parse("bogus"), None);
}

#[test]
fn http_change_session_validation_fails_without_transport() {
    let cases: Vec<(&str, i64, &str, &str, AdminError)> = vec![
        (
            "",
            3,
            "legal review",
            "session-key-1",
            AdminError::Invalid("session id is required".into()),
        ),
        (
            "s-1",
            0,
            "legal review",
            "session-key-1",
            AdminError::Invalid("session version must be positive".into()),
        ),
        (
            "s-1",
            3,
            "ab",
            "session-key-1",
            AdminError::Invalid("Provide a session change reason.".into()),
        ),
        (
            "s-1",
            3,
            "legal review",
            "short",
            AdminError::Invalid("valid command key is required".into()),
        ),
        (
            "s-1",
            3,
            "legal review",
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (id, version, reason, key, want) in cases {
        let rec = Rec::posting(200, CHANGE_BODY);
        let port = http(rec.clone());
        let err = run(port.change_session(id, SessionAction::Hold, version, reason, key))
            .expect_err("invalid change must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let long_reason = "a".repeat(3001);
    let rec = Rec::posting(200, CHANGE_BODY);
    let port = http(rec.clone());
    let err = run(port.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        &long_reason,
        "session-key-1",
    ))
    .expect_err("overlong reason must fail");
    assert_eq!(
        err,
        AdminError::Invalid("Provide a session change reason.".into())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(200, CHANGE_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    let err = run(port.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        "legal review",
        "session-key-1",
    ))
    .expect_err("empty slug must fail");
    assert_eq!(err, AdminError::Invalid("holding slug is required".into()));
    assert!(rec.calls().is_empty());
}

#[test]
fn session_reason_units_count_utf16_like_the_server() {
    assert!(session_reason_ready("a\u{1F525}"));
    assert!(!session_reason_ready("\u{1F525}"));
    assert!(!session_reason_ready("éé"));
    let rec = Rec::posting(200, CHANGE_BODY);
    let port = http(rec.clone());
    let got = run(port.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        "a\u{1F525}",
        "session-key-1",
    ))
    .expect("three-unit reason must post");
    assert_eq!(got.version, 4);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::posting(200, CHANGE_BODY);
    let port = http(rec.clone());
    let err = run(port.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        "\u{1F525}",
        "session-key-1",
    ))
    .expect_err("two-unit reason must fail");
    assert_eq!(
        err,
        AdminError::Invalid("Provide a session change reason.".into())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_session_errors_are_typed_not_success() {
    let port = http(Rec::posting(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in."}}"#,
    ));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("unauthenticated must fail"),
        AdminError::Unauthorized
    );
    let port = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("denied must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::posting(404, GENERIC_404_BODY));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("missing must fail"),
        AdminError::NotFound
    );
    let port = http(Rec::posting(409, CONFLICT_BODY));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("stale version must fail"),
        AdminError::Conflict("Use the current session version.".into())
    );
    let port = http(Rec::posting(
        422,
        r#"{"error":{"code":"VALIDATION_FAILED","message":"Provide a session change reason."}}"#,
    ));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("invalid must fail"),
        AdminError::Invalid("Provide a session change reason.".into())
    );
    let rec = Rec::post_down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("transport must fail"),
        AdminError::Unavailable("connection refused".into())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_change_session_mismatch_replies_are_unavailable() {
    let wrong_id = r#"{"data":{"id":"s-9","version":4,"action":"hold"}}"#;
    let port = http(Rec::posting(200, wrong_id));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("id mismatch must fail"),
        AdminError::Unavailable("session change id mismatch".into())
    );
    let wrong_action = r#"{"data":{"id":"s-1","version":4,"action":"expire"}}"#;
    let port = http(Rec::posting(200, wrong_action));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("action mismatch must fail"),
        AdminError::Unavailable("session change action mismatch".into())
    );
    let wrong_version = r#"{"data":{"id":"s-1","version":9,"action":"hold"}}"#;
    let port = http(Rec::posting(200, wrong_version));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("version mismatch must fail"),
        AdminError::Unavailable("session change version mismatch".into())
    );
    let short = r#"{"data":{"id":"s-1"}}"#;
    let port = http(Rec::posting(200, short));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("short reply must fail"),
        AdminError::Unavailable("malformed session change row".into())
    );
    let no_data = r#"{"context":{}}"#;
    let port = http(Rec::posting(200, no_data));
    assert_eq!(
        run(port.change_session("s-1", SessionAction::Hold, 3, "legal review", "session-key-1"))
            .expect_err("missing data must fail"),
        AdminError::Unavailable("missing data envelope".into())
    );
    let port = http(Rec::posting(200, "not json"));
    assert!(matches!(
        run(port.change_session(
            "s-1",
            SessionAction::Hold,
            3,
            "legal review",
            "session-key-1"
        ))
        .expect_err("malformed json must fail"),
        AdminError::Unavailable(_)
    ));
}

#[test]
fn http_access_is_captured_from_the_context_envelope() {
    let port = http(Rec::new(200, SESSION_BODY));
    assert_eq!(run(port.access()).expect("access"), Access::none());
    let _ = run(port.get_session("s-1")).expect("session read");
    assert_eq!(
        run(port.access()).expect("access"),
        Access::none(),
        "empty context grants nothing"
    );
    let managed = SESSION_BODY.replace(
        r#""context":{}"#,
        r#""context":{"permissions":["records.read","ai.manage"],"role":"holding_owner"}"#,
    );
    assert_ne!(managed, SESSION_BODY);
    let port = http(Rec::new(200, &managed));
    let _ = run(port.get_session("s-1")).expect("session read");
    assert_eq!(
        run(port.access()).expect("access"),
        Access {
            ai_read: true,
            iam_read: false,
            ai_manage: true,
            iam_manage: false,
            role: Some("holding_owner".to_owned()),
        }
    );
    let viewer = SESSION_BODY.replace(
        r#""context":{}"#,
        r#""context":{"permissions":["records.read"],"role":"viewer"}"#,
    );
    let port = http(Rec::new(200, &viewer));
    let _ = run(port.get_session("s-1")).expect("session read");
    assert_eq!(
        run(port.access()).expect("access"),
        Access {
            ai_read: true,
            iam_read: false,
            ai_manage: false,
            iam_manage: false,
            role: Some("viewer".to_owned()),
        }
    );
}

#[test]
fn http_billing_response_does_not_capture_access() {
    let port = http(Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT)));
    let _ = run(port.get_billing_workspace()).expect("billing read");
    assert_eq!(run(port.access()).expect("access"), Access::none());
}

#[test]
fn mock_session_change_and_access_fail_closed() {
    let err = run(Mock.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        "legal review",
        "session-key-1",
    ))
    .expect_err("mock change must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable("session change is not available in this workspace.".into())
    );
    assert_eq!(run(Mock.access()).expect("access"), Access::none());
}

#[test]
fn session_action_notes_gate_by_role_and_state() {
    let perm = "Your role can view sessions but cannot change them. Session changes need the ai.manage permission.";
    let active = sample_session();
    for action in [
        SessionAction::Hold,
        SessionAction::ReleaseHold,
        SessionAction::Expire,
    ] {
        assert_eq!(
            session_action_note(&Access::none(), &active, action).as_deref(),
            Some(perm)
        );
        assert_eq!(
            session_action_note(
                &Access {
                    ai_read: true,
                    iam_read: false,
                    ai_manage: false,
                    iam_manage: false,
                    role: Some("viewer".to_owned()),
                },
                &active,
                action,
            )
            .as_deref(),
            Some(perm)
        );
    }
    let manage = manage_access();
    assert_eq!(session_action_note(&manage, &active, SessionAction::Hold), None);
    assert_eq!(
        session_action_note(&manage, &active, SessionAction::ReleaseHold).as_deref(),
        Some("This session does not have a legal hold to release.")
    );
    assert_eq!(session_action_note(&manage, &active, SessionAction::Expire), None);
    let mut held = sample_session();
    held.legal_hold = true;
    held.hold_reason = Some("legal review".into());
    assert_eq!(
        session_action_note(&manage, &held, SessionAction::Hold).as_deref(),
        Some("This session already has a legal hold.")
    );
    assert_eq!(
        session_action_note(&manage, &held, SessionAction::ReleaseHold),
        None
    );
    let mut expired = sample_session();
    expired.status = "expired".into();
    expired.effective_status = "expired".into();
    assert_eq!(
        session_action_note(&manage, &expired, SessionAction::Expire).as_deref(),
        Some("This session has already expired.")
    );
}

#[test]
fn session_reason_ready_and_action_key_are_deterministic() {
    assert!(!session_reason_ready(""));
    assert!(!session_reason_ready("ab"));
    assert!(session_reason_ready("abc"));
    assert!(session_reason_ready("  abc  "));
    assert!(session_reason_ready(&"a".repeat(3000)));
    assert!(!session_reason_ready(&"a".repeat(3001)));
    let key = session_action_key("s-1", SessionAction::Hold, 3, "legal review");
    assert_eq!(
        key,
        session_action_key("s-1", SessionAction::Hold, 3, "  legal review  ")
    );
    assert_ne!(
        key,
        session_action_key("s-1", SessionAction::Expire, 3, "legal review")
    );
    assert_ne!(
        key,
        session_action_key("s-1", SessionAction::Hold, 4, "legal review")
    );
    assert_ne!(
        key,
        session_action_key("s-2", SessionAction::Hold, 3, "legal review")
    );
    assert_ne!(
        key,
        session_action_key("s-1", SessionAction::Hold, 3, "other reason")
    );
    assert_eq!(key.len(), 72);
    assert!(key.starts_with("erpx-v1-"));
    assert!(erpx_client::wire::valid_command_key(&key));
}

const POOL_JSON: &str = r#"{"id":"pool-1","company_id":"co1","name":"Support agents","status":"active","created_by":"u1","version":2,"created_at":1730000000000,"updated_at":1730001000000}"#;

const ASSIGNMENT_JSON: &str = r#"{"id":"asg-1","company_id":"co1","agent_version_id":"ver-1","version_number":3,"agent_name":"Desk assistant","pool_id":null,"user_id":"u1","scope_path":"/finance/invoices","status":"active","created_by":"u1","revoked_by":null,"version":1,"created_at":1730000000000,"updated_at":1730001000000}"#;

const VERSION_JSON: &str = r#"{"id":"ver-1","agent_id":"agent-1","agent_name":"Desk assistant","version_number":3,"prompt":"hidden prompt text","allowed_sources_json":"[\"/finance\"]","prohibited_actions_json":"[\"pay\"]","status":"approved","created_by":"u1","reviewed_by":"u2","version":2,"created_at":1730000000000,"updated_at":1730001000000}"#;

const AGENT_JSON: &str = r#"{"id":"agent-1","company_id":"co1","name":"Desk assistant","purpose":"Answer invoice questions","status":"draft","created_by":"u1","reviewed_by":null,"version":1,"created_at":1730000000000,"updated_at":1730001000000}"#;

const AGENT_CREATE_BODY: &str = r#"{"data":{"id":"agent-1","status":"draft","version":1},"context":{}}"#;

const AGENT_APPROVE_BODY: &str = r#"{"data":{"id":"agent-1","status":"approved","version":2},"context":{}}"#;

const AGENT_REJECT_BODY: &str = r#"{"data":{"id":"agent-1","status":"rejected","version":2},"context":{}}"#;

const AGENT_RETIRE_BODY: &str = r#"{"data":{"id":"agent-1","status":"retired","version":3},"context":{}}"#;

fn gov_body(pools: &[&str], assignments: &[&str], versions: &[&str]) -> String {
    format!(
        r#"{{"data":{{"agents":[],"versions":[{}],"pools":[{}],"assignments":[{}],"invocations":[],"people":[],"members":[],"poolHistory":[],"sessions":[]}},"context":{{}}}}"#,
        versions.join(","),
        pools.join(","),
        assignments.join(",")
    )
}

fn sample_pool() -> Pool {
    Pool {
        id: "pool-1".into(),
        company_id: "co1".into(),
        name: "Support agents".into(),
        status: "active".into(),
        created_by: "u1".into(),
        version: 2,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "asg-1".into(),
        company_id: "co1".into(),
        agent_version_id: "ver-1".into(),
        version_number: 3,
        agent_name: "Desk assistant".into(),
        pool_id: None,
        user_id: Some("u1".into()),
        scope_path: "/finance/invoices".into(),
        status: "active".into(),
        created_by: "u1".into(),
        revoked_by: None,
        version: 1,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_version() -> AgentVersion {
    AgentVersion {
        id: "ver-1".into(),
        agent_id: "agent-1".into(),
        agent_name: "Desk assistant".into(),
        version_number: 3,
        status: "approved".into(),
        created_by: "u1".into(),
        reviewed_by: Some("u2".into()),
        version: 2,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn gov_body_with_agents(
    agents: &[&str],
    pools: &[&str],
    assignments: &[&str],
    versions: &[&str],
) -> String {
    format!(
        r#"{{"data":{{"agents":[{}],"versions":[{}],"pools":[{}],"assignments":[{}],"invocations":[],"people":[],"members":[],"poolHistory":[],"sessions":[]}},"context":{{}}}}"#,
        agents.join(","),
        versions.join(","),
        pools.join(","),
        assignments.join(",")
    )
}

fn sample_agent() -> Agent {
    Agent {
        id: "agent-1".into(),
        company_id: "co1".into(),
        name: "Desk assistant".into(),
        purpose: "Answer invoice questions".into(),
        status: "draft".into(),
        created_by: "u1".into(),
        reviewed_by: None,
        version: 1,
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_governance() -> GovernanceWorkspace {
    GovernanceWorkspace {
        agents: vec![sample_agent()],
        pools: vec![sample_pool()],
        assignments: vec![sample_assignment()],
        versions: vec![sample_version()],
    }
}

#[test]
fn http_get_governance_workspace_reads_three_lists() {
    let body = gov_body_with_agents(&[AGENT_JSON], &[POOL_JSON], &[ASSIGNMENT_JSON], &[VERSION_JSON]);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let got = run(port.get_governance_workspace()).expect("governance read");
    assert_eq!(got, sample_governance());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
}

#[test]
fn http_governance_workspace_empty_lists_are_ready() {
    let body = gov_body(&[], &[], &[]);
    let port = http(Rec::new(200, &body));
    let got = run(port.get_governance_workspace()).expect("governance read");
    assert_eq!(
        got,
        GovernanceWorkspace {
            agents: Vec::new(),
            pools: Vec::new(),
            assignments: Vec::new(),
            versions: Vec::new(),
        }
    );
}

#[test]
fn http_governance_workspace_rejects_bad_shapes_without_fabricating_rows() {
    let malformed = AdminError::Unavailable("malformed agent governance workspace".into());
    let missing_pools = r#"{"data":{"assignments":[],"versions":[]},"context":{}}"#;
    let port = http(Rec::new(200, missing_pools));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("missing pools must fail"),
        malformed
    );
    let not_arrays = r#"{"data":{"pools":{},"assignments":[],"versions":[]},"context":{}}"#;
    let port = http(Rec::new(200, &not_arrays));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("non-array pools must fail"),
        malformed
    );
    let body = gov_body(&[POOL_JSON, POOL_JSON], &[], &[]);
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("duplicate pool ids must fail"),
        malformed
    );
    let many: Vec<String> = (0..101)
        .map(|index| POOL_JSON.replace("pool-1", &format!("pool-{index}")))
        .collect();
    let many_refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let body = gov_body(&many_refs, &[], &[]);
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("pool limit must fail"),
        malformed
    );
    let bad_pool = gov_body(
        &[&POOL_JSON.replace(r#""status":"active""#, r#""status":"paused""#)],
        &[],
        &[],
    );
    let port = http(Rec::new(200, &bad_pool));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("bad pool status must fail"),
        AdminError::Unavailable("malformed pool row".into())
    );
    let both = gov_body(
        &[],
        &[&ASSIGNMENT_JSON.replace(r#""pool_id":null"#, r#""pool_id":"pool-1""#)],
        &[],
    );
    let port = http(Rec::new(200, &both));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("both targets must fail"),
        AdminError::Unavailable("malformed assignment row".into())
    );
    let neither = gov_body(
        &[],
        &[&ASSIGNMENT_JSON.replace(r#""user_id":"u1""#, r#""user_id":null"#)],
        &[],
    );
    let port = http(Rec::new(200, &neither));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("no target must fail"),
        AdminError::Unavailable("malformed assignment row".into())
    );
    let revoked_no_by = gov_body(
        &[],
        &[&ASSIGNMENT_JSON.replace(r#""status":"active""#, r#""status":"revoked""#)],
        &[],
    );
    let port = http(Rec::new(200, &revoked_no_by));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("revoked without by must fail"),
        AdminError::Unavailable("malformed assignment row".into())
    );
    let active_with_by = gov_body(
        &[],
        &[&ASSIGNMENT_JSON.replace(r#""revoked_by":null"#, r#""revoked_by":"u9""#)],
        &[],
    );
    let port = http(Rec::new(200, &active_with_by));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("active with by must fail"),
        AdminError::Unavailable("malformed assignment row".into())
    );
    let bad_version = gov_body(
        &[],
        &[],
        &[&VERSION_JSON.replace(r#""status":"approved""#, r#""status":"live""#)],
    );
    let port = http(Rec::new(200, &bad_version));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("bad version status must fail"),
        AdminError::Unavailable("malformed version row".into())
    );
    let port = http(Rec::new(200, "not json"));
    assert!(matches!(
        run(port.get_governance_workspace()).expect_err("malformed json must fail"),
        AdminError::Unavailable(_)
    ));
}

#[test]
fn http_governance_workspace_errors_are_not_an_empty_workspace() {
    let port = http(Rec::new(403, DENIED_BODY));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("denied must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in."}}"#,
    ));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("unauthenticated must fail"),
        AdminError::Unauthorized
    );
    let port = http(Rec::new(404, GENERIC_404_BODY));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("generic 404 must fail"),
        AdminError::NotFound
    );
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("transport must fail"),
        AdminError::Unavailable("connection refused".into())
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, &gov_body(&[], &[], &[]));
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_record_reads_governance_kinds_from_workspace() {
    let body = gov_body(&[POOL_JSON], &[ASSIGNMENT_JSON], &[VERSION_JSON]);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_pool("pool-1")).expect("pool read"),
        Some(sample_pool())
    );
    assert_eq!(
        run(port.get_assignment("asg-1")).expect("assignment read"),
        Some(sample_assignment())
    );
    assert_eq!(
        run(port.get_version("ver-1")).expect("version read"),
        Some(sample_version())
    );
    assert_eq!(run(port.get_pool("gone")).expect("absent pool"), None);
    assert_eq!(
        run(port.get_record(RecordKind::AgentPool, "pool-1")).expect("record read"),
        Some(RecordDetail::Pool(sample_pool()))
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 5);
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_eq!(
            call.1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
        );
    }
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let err = run(port.get_pool("")).expect_err("empty id must fail");
    assert_eq!(err, AdminError::Invalid("record id is required".into()));
    assert!(rec.calls().is_empty());
}

#[test]
fn mock_governance_reads_and_changes_fail_closed() {
    let err = run(Mock.get_governance_workspace()).expect_err("mock workspace must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable(
            "agent governance workspace read is not available in this workspace.".into()
        )
    );
    let err = run(Mock.get_pool("pool-1")).expect_err("mock pool must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable(
            "agent_pool record read is not available in this workspace.".into()
        )
    );
    let err = run(Mock.change_pool(
        "pool-1",
        PoolAction::Retire,
        2,
        &[],
        "pool closed",
        "pool-key-1",
    ))
    .expect_err("mock pool change must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable("pool change is not available in this workspace.".into())
    );
    let err = run(Mock.change_assignment("asg-1", 1, "no longer needed", "asg-key-1"))
        .expect_err("mock assignment change must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable("assignment change is not available in this workspace.".into())
    );
    let err = run(Mock.change_version(
        "ver-1",
        VersionAction::Approve,
        2,
        "reviewed ok",
        "ver-key-1",
    ))
    .expect_err("mock version change must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable("version change is not available in this workspace.".into())
    );
    let err = run(Mock.get_agent("agent-1")).expect_err("mock agent read must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable(
            "agent governance workspace read is not available in this workspace.".into()
        )
    );
    let err = run(Mock.create_agent("Desk assistant", "Answer invoice questions", "agent-key-1"))
        .expect_err("mock agent create must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable("agent create is not available in this workspace.".into())
    );
    let err = run(Mock.change_agent(
        "agent-1",
        AgentAction::Approve,
        1,
        "reviewed ok",
        "agent-key-1",
    ))
    .expect_err("mock agent change must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable("agent change is not available in this workspace.".into())
    );
}

#[test]
fn governance_rows_notes_and_keys() {
    let workspace = sample_governance();
    let (pools, assignments, versions) = governance_rows(&workspace);
    assert_eq!(pools, vec![pool_row(&sample_pool())]);
    assert_eq!(pools[0].title, "Support agents");
    assert_eq!(pools[0].sub, "active · pool-1");
    assert_eq!(assignments[0].title, "Desk assistant");
    assert_eq!(assignments[0].sub, "active · /finance/invoices");
    assert_eq!(assignments[0].amount, "u1");
    assert_eq!(versions[0].sub, "approved · v3");
    let empty = GovernanceWorkspace {
        agents: Vec::new(),
        pools: Vec::new(),
        assignments: Vec::new(),
        versions: Vec::new(),
    };
    let (pools, assignments, versions) = governance_rows(&empty);
    assert!(pools.is_empty() && assignments.is_empty() && versions.is_empty());
    let pool_perm = "Your role can view agent pools but cannot change them. Pool changes need the ai.manage permission.";
    let active_pool = sample_pool();
    assert_eq!(
        pool_action_note(&Access::none(), &active_pool, PoolAction::Retire).as_deref(),
        Some(pool_perm)
    );
    assert_eq!(
        pool_action_note(&Access::none(), &active_pool, PoolAction::ReplaceMembers).as_deref(),
        Some(pool_perm)
    );
    let manage = manage_access();
    assert_eq!(
        pool_action_note(&manage, &active_pool, PoolAction::Retire),
        None
    );
    let mut retired = sample_pool();
    retired.status = "retired".into();
    assert_eq!(
        pool_action_note(&manage, &retired, PoolAction::Retire).as_deref(),
        Some("This pool is already retired.")
    );
    assert_eq!(
        pool_action_note(&manage, &retired, PoolAction::ReplaceMembers).as_deref(),
        Some("This pool is retired and cannot take members.")
    );
    let asg_perm = "Your role can view agent assignments but cannot change them. Assignment changes need the ai.manage permission.";
    let active_asg = sample_assignment();
    assert_eq!(
        assignment_action_note(&Access::none(), &active_asg).as_deref(),
        Some(asg_perm)
    );
    assert_eq!(assignment_action_note(&manage, &active_asg), None);
    let mut revoked = sample_assignment();
    revoked.status = "revoked".into();
    revoked.revoked_by = Some("u9".into());
    assert_eq!(
        assignment_action_note(&manage, &revoked).as_deref(),
        Some("This assignment has already been revoked.")
    );
    let key = pool_action_key("pool-1", PoolAction::Retire, 2, "pool closed", &[]);
    assert_eq!(
        key,
        pool_action_key("pool-1", PoolAction::Retire, 2, "  pool closed  ", &[])
    );
    assert_ne!(
        key,
        pool_action_key(
            "pool-1",
            PoolAction::ReplaceMembers,
            2,
            "pool closed",
            &["u1".to_owned()]
        )
    );
    assert_ne!(
        key,
        assignment_action_key("pool-1", 2, "pool closed")
    );
    let asg_key = assignment_action_key("asg-1", 1, "no longer needed");
    assert_ne!(
        asg_key,
        assignment_action_key("asg-1", 2, "no longer needed")
    );
    assert_eq!(key.len(), 72);
    assert!(key.starts_with("erpx-v1-"));
    assert!(erpx_client::wire::valid_command_key(&key));
    assert!(erpx_client::wire::valid_command_key(&asg_key));
    assert_eq!(PoolAction::parse("retire"), Some(PoolAction::Retire));
    assert_eq!(
        PoolAction::parse("replace-members"),
        Some(PoolAction::ReplaceMembers)
    );
    assert_eq!(PoolAction::parse("bogus"), None);
}

const POOL_RETIRE_BODY: &str = r#"{"data":{"id":"pool-1","status":"retired","version":3}}"#;
const POOL_MEMBERS_BODY: &str = r#"{"data":{"id":"pool-1","status":"active","version":3}}"#;
const ASSIGNMENT_REVOKE_BODY: &str = r#"{"data":{"id":"asg-1","status":"revoked","version":2}}"#;

#[test]
fn http_change_pool_retire_posts_pool_entity_and_parses_reply() {
    let rec = Rec::posting(200, POOL_RETIRE_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.change_pool(
        "pool-1",
        PoolAction::Retire,
        2,
        &[],
        "  pool closed  ",
        "pool-key-1",
    ))
    .expect("pool retire");
    assert_eq!(
        got,
        PoolChange {
            id: "pool-1".into(),
            status: "retired".into(),
            version: 3,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""entity":"pool""#), "{sent}");
    assert!(sent.contains(r#""id":"pool-1""#), "{sent}");
    assert!(sent.contains(r#""action":"retire""#), "{sent}");
    assert!(sent.contains(r#""expectedVersion":2"#), "{sent}");
    assert!(sent.contains(r#""reason":"pool closed""#), "{sent}");
    assert!(!sent.contains("userIds"), "{sent}");
    let headers = &calls[0].2;
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "pool-key-1")
    );
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1")
    );
}

#[test]
fn http_change_pool_replace_members_sends_trimmed_user_ids() {
    let rec = Rec::posting(200, POOL_MEMBERS_BODY);
    let port = http(rec.clone());
    let members = vec!["u1".to_owned(), "  u2  ".to_owned()];
    let got = run(port.change_pool(
        "pool-1",
        PoolAction::ReplaceMembers,
        2,
        &members,
        "rotate members",
        "pool-key-2",
    ))
    .expect("pool replace members");
    assert_eq!(
        got,
        PoolChange {
            id: "pool-1".into(),
            status: "active".into(),
            version: 3,
        }
    );
    let sent = rec.calls()[0].0.clone();
    assert!(sent.contains(r#""action":"replace-members""#), "{sent}");
    assert!(sent.contains(r#""userIds":["u1","u2"]"#), "{sent}");
}

#[test]
fn http_change_pool_validation_fails_without_transport() {
    let cases: Vec<(&str, i64, Vec<String>, &str, &str, AdminError)> = vec![
        (
            "",
            2,
            vec![],
            "pool closed",
            "pool-key-1",
            AdminError::Invalid("pool id is required".into()),
        ),
        (
            "pool-1",
            0,
            vec![],
            "pool closed",
            "pool-key-1",
            AdminError::Invalid("pool version must be positive".into()),
        ),
        (
            "pool-1",
            2,
            vec![],
            "ab",
            "pool-key-1",
            AdminError::Invalid("Provide a pool change reason.".into()),
        ),
        (
            "pool-1",
            2,
            vec![],
            "pool closed",
            "short",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (id, version, members, reason, key, want) in cases {
        let rec = Rec::posting(200, POOL_RETIRE_BODY);
        let port = http(rec.clone());
        let err = run(port.change_pool(id, PoolAction::Retire, version, &members, reason, key))
            .expect_err("invalid pool change must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let member_cases: Vec<(Vec<String>, AdminError)> = vec![
        (
            vec![],
            AdminError::Invalid("Choose 1 to 100 eligible pool members.".into()),
        ),
        (
            vec!["u1".into(), "u1".into()],
            AdminError::Invalid("Choose an eligible pool member.".into()),
        ),
        (
            vec!["  ".into()],
            AdminError::Invalid("Choose an eligible pool member.".into()),
        ),
        (
            (0..101).map(|index| format!("u{index}")).collect(),
            AdminError::Invalid("Choose 1 to 100 eligible pool members.".into()),
        ),
    ];
    for (members, want) in member_cases {
        let rec = Rec::posting(200, POOL_MEMBERS_BODY);
        let port = http(rec.clone());
        let err = run(port.change_pool(
            "pool-1",
            PoolAction::ReplaceMembers,
            2,
            &members,
            "rotate members",
            "pool-key-2",
        ))
        .expect_err("invalid members must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, POOL_RETIRE_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    let err = run(port.change_pool(
        "pool-1",
        PoolAction::Retire,
        2,
        &[],
        "pool closed",
        "pool-key-1",
    ))
    .expect_err("empty slug must fail");
    assert_eq!(err, AdminError::Invalid("holding slug is required".into()));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_change_pool_errors_and_mismatches_are_typed() {
    let port = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(port.change_pool("pool-1", PoolAction::Retire, 2, &[], "pool closed", "pool-key-1"))
            .expect_err("denied must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::posting(409, CONFLICT_BODY));
    assert_eq!(
        run(port.change_pool("pool-1", PoolAction::Retire, 2, &[], "pool closed", "pool-key-1"))
            .expect_err("stale version must fail"),
        AdminError::Conflict("Use the current session version.".into())
    );
    let rec = Rec::post_down("connection refused");
    let port = http(rec.clone());
    assert_eq!(
        run(port.change_pool("pool-1", PoolAction::Retire, 2, &[], "pool closed", "pool-key-1"))
            .expect_err("transport must fail"),
        AdminError::Unavailable("connection refused".into())
    );
    assert_eq!(rec.calls().len(), 1);
    let wrong_status = r#"{"data":{"id":"pool-1","status":"active","version":3}}"#;
    let port = http(Rec::posting(200, wrong_status));
    assert_eq!(
        run(port.change_pool("pool-1", PoolAction::Retire, 2, &[], "pool closed", "pool-key-1"))
            .expect_err("status mismatch must fail"),
        AdminError::Unavailable("pool change status mismatch".into())
    );
    let wrong_id = r#"{"data":{"id":"pool-9","status":"retired","version":3}}"#;
    let port = http(Rec::posting(200, wrong_id));
    assert_eq!(
        run(port.change_pool("pool-1", PoolAction::Retire, 2, &[], "pool closed", "pool-key-1"))
            .expect_err("id mismatch must fail"),
        AdminError::Unavailable("pool change id mismatch".into())
    );
    let wrong_version = r#"{"data":{"id":"pool-1","status":"retired","version":9}}"#;
    let port = http(Rec::posting(200, wrong_version));
    assert_eq!(
        run(port.change_pool("pool-1", PoolAction::Retire, 2, &[], "pool closed", "pool-key-1"))
            .expect_err("version mismatch must fail"),
        AdminError::Unavailable("pool change version mismatch".into())
    );
    let short = r#"{"data":{"id":"pool-1"}}"#;
    let port = http(Rec::posting(200, short));
    assert_eq!(
        run(port.change_pool("pool-1", PoolAction::Retire, 2, &[], "pool closed", "pool-key-1"))
            .expect_err("short reply must fail"),
        AdminError::Unavailable("malformed pool change row".into())
    );
}

#[test]
fn http_change_assignment_revoke_posts_and_parses() {
    let rec = Rec::posting(200, ASSIGNMENT_REVOKE_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.change_assignment(
        "asg-1",
        1,
        "  no longer needed  ",
        "asg-key-1",
    ))
    .expect("assignment revoke");
    assert_eq!(
        got,
        AssignmentChange {
            id: "asg-1".into(),
            status: "revoked".into(),
            version: 2,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""entity":"assignment""#), "{sent}");
    assert!(sent.contains(r#""id":"asg-1""#), "{sent}");
    assert!(sent.contains(r#""action":"revoke""#), "{sent}");
    assert!(sent.contains(r#""expectedVersion":1"#), "{sent}");
    assert!(sent.contains(r#""reason":"no longer needed""#), "{sent}");
    assert!(
        calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "asg-key-1")
    );
}

#[test]
fn http_change_assignment_validation_and_mismatches_fail_closed() {
    let cases: Vec<(&str, i64, &str, &str, AdminError)> = vec![
        (
            "",
            1,
            "no longer needed",
            "asg-key-1",
            AdminError::Invalid("assignment id is required".into()),
        ),
        (
            "asg-1",
            0,
            "no longer needed",
            "asg-key-1",
            AdminError::Invalid("assignment version must be positive".into()),
        ),
        (
            "asg-1",
            1,
            "ab",
            "asg-key-1",
            AdminError::Invalid("Provide an assignment change reason.".into()),
        ),
        (
            "asg-1",
            1,
            "no longer needed",
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (id, version, reason, key, want) in cases {
        let rec = Rec::posting(200, ASSIGNMENT_REVOKE_BODY);
        let port = http(rec.clone());
        let err = run(port.change_assignment(id, version, reason, key))
            .expect_err("invalid assignment change must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, ASSIGNMENT_REVOKE_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    let err = run(port.change_assignment("asg-1", 1, "no longer needed", "asg-key-1"))
        .expect_err("empty slug must fail");
    assert_eq!(err, AdminError::Invalid("holding slug is required".into()));
    assert!(rec.calls().is_empty());
    let port = http(Rec::posting(409, CONFLICT_BODY));
    assert_eq!(
        run(port.change_assignment("asg-1", 1, "no longer needed", "asg-key-1"))
            .expect_err("stale version must fail"),
        AdminError::Conflict("Use the current session version.".into())
    );
    let wrong_status = r#"{"data":{"id":"asg-1","status":"active","version":2}}"#;
    let port = http(Rec::posting(200, wrong_status));
    assert_eq!(
        run(port.change_assignment("asg-1", 1, "no longer needed", "asg-key-1"))
            .expect_err("status mismatch must fail"),
        AdminError::Unavailable("assignment change status mismatch".into())
    );
    let wrong_version = r#"{"data":{"id":"asg-1","status":"revoked","version":7}}"#;
    let port = http(Rec::posting(200, wrong_version));
    assert_eq!(
        run(port.change_assignment("asg-1", 1, "no longer needed", "asg-key-1"))
            .expect_err("version mismatch must fail"),
        AdminError::Unavailable("assignment change version mismatch".into())
    );
    let short = r#"{"data":{"id":"asg-1"}}"#;
    let port = http(Rec::posting(200, short));
    assert_eq!(
        run(port.change_assignment("asg-1", 1, "no longer needed", "asg-key-1"))
            .expect_err("short reply must fail"),
        AdminError::Unavailable("malformed assignment change row".into())
    );
}

const VERSION_APPROVE_BODY: &str = r#"{"data":{"id":"ver-1","status":"approved","version":3}}"#;
const VERSION_REJECT_BODY: &str = r#"{"data":{"id":"ver-1","status":"rejected","version":3}}"#;
const VERSION_RETIRE_BODY: &str = r#"{"data":{"id":"ver-1","status":"retired","version":3}}"#;

#[test]
fn http_change_version_approve_posts_and_parses() {
    let rec = Rec::posting(200, VERSION_APPROVE_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.change_version(
        "ver-1",
        VersionAction::Approve,
        2,
        "  reviewed ok  ",
        "ver-key-1",
    ))
    .expect("version approve");
    assert_eq!(
        got,
        VersionChange {
            id: "ver-1".into(),
            status: "approved".into(),
            version: 3,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""entity":"version""#), "{sent}");
    assert!(sent.contains(r#""id":"ver-1""#), "{sent}");
    assert!(sent.contains(r#""action":"approve""#), "{sent}");
    assert!(sent.contains(r#""expectedVersion":2"#), "{sent}");
    assert!(sent.contains(r#""reason":"reviewed ok""#), "{sent}");
    assert!(
        calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "ver-key-1")
    );
    assert!(
        calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1")
    );
}

#[test]
fn http_change_version_reject_and_retire_serialize_actions() {
    let rec = Rec::posting(200, VERSION_REJECT_BODY);
    let port = http(rec.clone());
    let got = run(port.change_version(
        "ver-1",
        VersionAction::Reject,
        2,
        "not ready",
        "ver-key-2",
    ))
    .expect("version reject");
    assert_eq!(
        got,
        VersionChange {
            id: "ver-1".into(),
            status: "rejected".into(),
            version: 3,
        }
    );
    let sent = rec.calls()[0].0.clone();
    assert!(sent.contains(r#""action":"reject""#), "{sent}");
    let rec = Rec::posting(200, VERSION_RETIRE_BODY);
    let port = http(rec.clone());
    let got = run(port.change_version(
        "ver-1",
        VersionAction::Retire,
        2,
        "superseded",
        "ver-key-3",
    ))
    .expect("version retire");
    assert_eq!(
        got,
        VersionChange {
            id: "ver-1".into(),
            status: "retired".into(),
            version: 3,
        }
    );
    let sent = rec.calls()[0].0.clone();
    assert!(sent.contains(r#""action":"retire""#), "{sent}");
}

#[test]
fn http_change_version_validation_and_mismatches_fail_closed() {
    let cases: Vec<(&str, i64, &str, &str, AdminError)> = vec![
        (
            "",
            2,
            "reviewed ok",
            "ver-key-1",
            AdminError::Invalid("version id is required".into()),
        ),
        (
            "ver-1",
            0,
            "reviewed ok",
            "ver-key-1",
            AdminError::Invalid("agent version must be positive".into()),
        ),
        (
            "ver-1",
            2,
            "ab",
            "ver-key-1",
            AdminError::Invalid("Provide an agent version change reason.".into()),
        ),
        (
            "ver-1",
            2,
            "reviewed ok",
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (id, version, reason, key, want) in cases {
        let rec = Rec::posting(200, VERSION_APPROVE_BODY);
        let port = http(rec.clone());
        let err = run(port.change_version(id, VersionAction::Approve, version, reason, key))
            .expect_err("invalid version change must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, VERSION_APPROVE_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    let err = run(port.change_version(
        "ver-1",
        VersionAction::Approve,
        2,
        "reviewed ok",
        "ver-key-1",
    ))
    .expect_err("empty slug must fail");
    assert_eq!(err, AdminError::Invalid("holding slug is required".into()));
    assert!(rec.calls().is_empty());
    let port = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(port.change_version(
            "ver-1",
            VersionAction::Approve,
            2,
            "reviewed ok",
            "ver-key-1"
        ))
        .expect_err("denied must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::posting(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Independent review is required."}}"#,
    ));
    assert_eq!(
        run(port.change_version(
            "ver-1",
            VersionAction::Approve,
            2,
            "reviewed ok",
            "ver-key-1"
        ))
        .expect_err("independent review must fail"),
        AdminError::Conflict("Independent review is required.".into())
    );
    let port = http(Rec::posting(200, VERSION_REJECT_BODY));
    assert_eq!(
        run(port.change_version(
            "ver-1",
            VersionAction::Approve,
            2,
            "reviewed ok",
            "ver-key-1"
        ))
        .expect_err("status mismatch must fail"),
        AdminError::Unavailable("version change status mismatch".into())
    );
    let wrong_id = r#"{"data":{"id":"ver-9","status":"approved","version":3}}"#;
    let port = http(Rec::posting(200, wrong_id));
    assert_eq!(
        run(port.change_version(
            "ver-1",
            VersionAction::Approve,
            2,
            "reviewed ok",
            "ver-key-1"
        ))
        .expect_err("id mismatch must fail"),
        AdminError::Unavailable("version change id mismatch".into())
    );
    let wrong_version = r#"{"data":{"id":"ver-1","status":"approved","version":9}}"#;
    let port = http(Rec::posting(200, wrong_version));
    assert_eq!(
        run(port.change_version(
            "ver-1",
            VersionAction::Approve,
            2,
            "reviewed ok",
            "ver-key-1"
        ))
        .expect_err("version mismatch must fail"),
        AdminError::Unavailable("version change version mismatch".into())
    );
    let short = r#"{"data":{"id":"ver-1"}}"#;
    let port = http(Rec::posting(200, short));
    assert_eq!(
        run(port.change_version(
            "ver-1",
            VersionAction::Approve,
            2,
            "reviewed ok",
            "ver-key-1"
        ))
        .expect_err("short reply must fail"),
        AdminError::Unavailable("malformed version change row".into())
    );
}

#[test]
fn version_action_notes_keys_and_parse() {
    let manage = manage_access();
    let ver_perm = "Your role can view agent versions but cannot change them. Version changes need the ai.manage permission.";
    let draft = AgentVersion {
        status: "draft".into(),
        reviewed_by: None,
        ..sample_version()
    };
    for action in [
        VersionAction::Approve,
        VersionAction::Reject,
        VersionAction::Retire,
    ] {
        assert_eq!(
            version_action_note(&Access::none(), &draft, action).as_deref(),
            Some(ver_perm)
        );
    }
    assert_eq!(version_action_note(&manage, &draft, VersionAction::Approve), None);
    assert_eq!(version_action_note(&manage, &draft, VersionAction::Reject), None);
    assert_eq!(
        version_action_note(&manage, &draft, VersionAction::Retire).as_deref(),
        Some("Only an approved agent version can be retired.")
    );
    let approved = sample_version();
    assert_eq!(
        version_action_note(&manage, &approved, VersionAction::Approve).as_deref(),
        Some("Only a draft agent version can be approved.")
    );
    assert_eq!(
        version_action_note(&manage, &approved, VersionAction::Reject).as_deref(),
        Some("Only a draft agent version can be rejected.")
    );
    assert_eq!(
        version_action_note(&manage, &approved, VersionAction::Retire),
        None
    );
    let retired = AgentVersion {
        status: "retired".into(),
        ..sample_version()
    };
    assert_eq!(
        version_action_note(&manage, &retired, VersionAction::Retire).as_deref(),
        Some("Only an approved agent version can be retired.")
    );
    let key = version_action_key("ver-1", VersionAction::Approve, 2, "reviewed ok");
    assert_eq!(
        key,
        version_action_key("ver-1", VersionAction::Approve, 2, "  reviewed ok  ")
    );
    assert_ne!(
        key,
        version_action_key("ver-1", VersionAction::Reject, 2, "reviewed ok")
    );
    assert_ne!(
        key,
        version_action_key("ver-1", VersionAction::Approve, 3, "reviewed ok")
    );
    assert_ne!(
        key,
        pool_action_key("ver-1", PoolAction::Retire, 2, "reviewed ok", &[])
    );
    assert_eq!(key.len(), 72);
    assert!(key.starts_with("erpx-v1-"));
    assert!(erpx_client::wire::valid_command_key(&key));
    assert_eq!(VersionAction::parse("approve"), Some(VersionAction::Approve));
    assert_eq!(VersionAction::parse("reject"), Some(VersionAction::Reject));
    assert_eq!(VersionAction::parse("retire"), Some(VersionAction::Retire));
    assert_eq!(VersionAction::parse("revoke"), None);
    assert_eq!(VersionAction::Approve.status(), "approved");
    assert_eq!(VersionAction::Reject.status(), "rejected");
    assert_eq!(VersionAction::Retire.status(), "retired");
}

#[test]
fn pool_members_parse_rules_and_key_includes_members() {
    assert_eq!(
        pool_members("u1, u2"),
        Some(vec!["u1".to_owned(), "u2".to_owned()])
    );
    assert_eq!(
        pool_members("  u1  "),
        Some(vec!["u1".to_owned()])
    );
    assert_eq!(pool_members(""), None);
    assert_eq!(pool_members("   "), None);
    assert_eq!(pool_members("u1,,u2"), None);
    assert_eq!(pool_members("u1,"), None);
    assert_eq!(pool_members(",u1"), None);
    assert_eq!(pool_members("u1,u1"), None);
    assert_eq!(pool_members("u1, u1 "), None);
    assert_eq!(pool_members("u\u{0001}"), None);
    assert_eq!(pool_members(&"x".repeat(201)), None);
    let many = (1..=101)
        .map(|n| format!("u{n}"))
        .collect::<Vec<String>>()
        .join(",");
    assert_eq!(pool_members(&many), None);
    let hundred = (1..=100)
        .map(|n| format!("u{n}"))
        .collect::<Vec<String>>()
        .join(",");
    assert_eq!(pool_members(&hundred).map(|members| members.len()), Some(100));
    let one = pool_action_key(
        "pool-1",
        PoolAction::ReplaceMembers,
        2,
        "rotate members",
        &["u1".to_owned()],
    );
    let two = pool_action_key(
        "pool-1",
        PoolAction::ReplaceMembers,
        2,
        "rotate members",
        &["u2".to_owned()],
    );
    assert_ne!(one, two);
    assert_eq!(
        one,
        pool_action_key(
            "pool-1",
            PoolAction::ReplaceMembers,
            2,
            "  rotate members  ",
            &["u1".to_owned()]
        )
    );
}

#[test]
fn conflict_error_line_and_retryable() {
    let error = AdminError::Conflict("Use the current session version.".into());
    assert_eq!(
        error_line(&error),
        "Use the current session version."
    );
    assert!(retryable(&error));
    assert_eq!(
        error.to_string(),
        "conflict: Use the current session version."
    );
}

#[test]
fn http_get_agent_reads_from_workspace_and_misses_to_none() {
    let body = gov_body_with_agents(&[AGENT_JSON], &[POOL_JSON], &[ASSIGNMENT_JSON], &[VERSION_JSON]);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let got = run(port.get_agent("agent-1")).expect("agent read");
    assert_eq!(got, Some(sample_agent()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let port = http(Rec::new(200, &body));
    assert_eq!(run(port.get_agent("agent-9")).expect("missing agent"), None);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_agent("")).expect_err("empty agent id must fail"),
        AdminError::Invalid("record id is required".into())
    );
    assert!(rec.calls().is_empty());
    let bad_status = gov_body_with_agents(
        &[&AGENT_JSON.replace(r#""status":"draft""#, r#""status":"live""#)],
        &[],
        &[],
        &[],
    );
    let port = http(Rec::new(200, &bad_status));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("bad agent status must fail"),
        AdminError::Unavailable("malformed agent row".into())
    );
    let dup = gov_body_with_agents(&[AGENT_JSON, AGENT_JSON], &[], &[], &[]);
    let port = http(Rec::new(200, &dup));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("duplicate agent ids must fail"),
        AdminError::Unavailable("malformed agent governance workspace".into())
    );
    let missing_agents = r#"{"data":{"pools":[],"assignments":[],"versions":[]},"context":{}}"#;
    let port = http(Rec::new(200, missing_agents));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("missing agents must fail"),
        AdminError::Unavailable("malformed agent governance workspace".into())
    );
}

#[test]
fn http_create_agent_posts_entity_agent_and_parses_draft() {
    let rec = Rec::posting(200, AGENT_CREATE_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.create_agent(
        "  Desk assistant  ",
        "  Answer invoice questions  ",
        "agent-key-1",
    ))
    .expect("agent create");
    assert_eq!(
        got,
        AgentChange {
            id: "agent-1".into(),
            status: "draft".into(),
            version: 1,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""entity":"agent""#), "{sent}");
    assert!(sent.contains(r#""name":"Desk assistant""#), "{sent}");
    assert!(
        sent.contains(r#""purpose":"Answer invoice questions""#),
        "{sent}"
    );
    assert!(!sent.contains(r#""id":""#), "{sent}");
    assert!(!sent.contains("expectedVersion"), "{sent}");
    assert!(
        calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "agent-key-1")
    );
    assert!(
        calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1")
    );
}

#[test]
fn http_change_agent_approve_posts_and_parses() {
    let rec = Rec::posting(200, AGENT_APPROVE_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.change_agent(
        "agent-1",
        AgentAction::Approve,
        1,
        "  reviewed ok  ",
        "agent-key-1",
    ))
    .expect("agent approve");
    assert_eq!(
        got,
        AgentChange {
            id: "agent-1".into(),
            status: "approved".into(),
            version: 2,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""entity":"agent""#), "{sent}");
    assert!(sent.contains(r#""id":"agent-1""#), "{sent}");
    assert!(sent.contains(r#""action":"approve""#), "{sent}");
    assert!(sent.contains(r#""expectedVersion":1"#), "{sent}");
    assert!(sent.contains(r#""reason":"reviewed ok""#), "{sent}");
    assert!(
        calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "agent-key-1")
    );
}

#[test]
fn http_change_agent_reject_and_retire_serialize_actions() {
    let rec = Rec::posting(200, AGENT_REJECT_BODY);
    let port = http(rec.clone());
    let got = run(port.change_agent(
        "agent-1",
        AgentAction::Reject,
        1,
        "not ready",
        "agent-key-1",
    ))
    .expect("agent reject");
    assert_eq!(got.status, "rejected");
    assert!(rec.calls()[0].0.contains(r#""action":"reject""#));
    let rec = Rec::posting(200, AGENT_RETIRE_BODY);
    let port = http(rec.clone());
    let got = run(port.change_agent(
        "agent-1",
        AgentAction::Retire,
        2,
        "superseded",
        "agent-key-2",
    ))
    .expect("agent retire");
    assert_eq!(
        got,
        AgentChange {
            id: "agent-1".into(),
            status: "retired".into(),
            version: 3,
        }
    );
    assert!(rec.calls()[0].0.contains(r#""action":"retire""#));
}

#[test]
fn http_agent_validation_and_mismatches_fail_closed() {
    for (name, purpose, key, want) in [
        (
            "x",
            "Answer invoice questions",
            "agent-key-1",
            AdminError::Invalid("Use an Agent name of 2 to 120 characters.".into()),
        ),
        (
            "Desk assistant",
            "ab",
            "agent-key-1",
            AdminError::Invalid("Provide an Agent purpose.".into()),
        ),
        (
            "Desk assistant",
            "Answer invoice questions",
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ] {
        let rec = Rec::posting(200, AGENT_CREATE_BODY);
        let port = http(rec.clone());
        let err = run(port.create_agent(name, purpose, key)).expect_err("invalid create must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, AGENT_CREATE_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.create_agent("Desk assistant", "Answer invoice questions", "agent-key-1"))
            .expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
    let cases: Vec<(&str, i64, &str, &str, AdminError)> = vec![
        (
            "",
            1,
            "reviewed ok",
            "agent-key-1",
            AdminError::Invalid("agent id is required".into()),
        ),
        (
            "agent-1",
            0,
            "reviewed ok",
            "agent-key-1",
            AdminError::Invalid("agent version must be positive".into()),
        ),
        (
            "agent-1",
            1,
            "ab",
            "agent-key-1",
            AdminError::Invalid("Provide an agent change reason.".into()),
        ),
        (
            "agent-1",
            1,
            "reviewed ok",
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (id, version, reason, key, want) in cases {
        let rec = Rec::posting(200, AGENT_APPROVE_BODY);
        let port = http(rec.clone());
        let err = run(port.change_agent(id, AgentAction::Approve, version, reason, key))
            .expect_err("invalid agent change must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let port = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(port.change_agent("agent-1", AgentAction::Approve, 1, "reviewed ok", "agent-key-1"))
            .expect_err("denied must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::posting(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Independent review is required."}}"#,
    ));
    assert_eq!(
        run(port.change_agent("agent-1", AgentAction::Approve, 1, "reviewed ok", "agent-key-1"))
            .expect_err("independent review must fail"),
        AdminError::Conflict("Independent review is required.".into())
    );
    let port = http(Rec::posting(200, AGENT_REJECT_BODY));
    assert_eq!(
        run(port.change_agent("agent-1", AgentAction::Approve, 1, "reviewed ok", "agent-key-1"))
            .expect_err("status mismatch must fail"),
        AdminError::Unavailable("agent change status mismatch".into())
    );
    let wrong_id = r#"{"data":{"id":"agent-9","status":"approved","version":2}}"#;
    let port = http(Rec::posting(200, wrong_id));
    assert_eq!(
        run(port.change_agent("agent-1", AgentAction::Approve, 1, "reviewed ok", "agent-key-1"))
            .expect_err("id mismatch must fail"),
        AdminError::Unavailable("agent change id mismatch".into())
    );
    let wrong_version = r#"{"data":{"id":"agent-1","status":"approved","version":9}}"#;
    let port = http(Rec::posting(200, wrong_version));
    assert_eq!(
        run(port.change_agent("agent-1", AgentAction::Approve, 1, "reviewed ok", "agent-key-1"))
            .expect_err("version mismatch must fail"),
        AdminError::Unavailable("agent change version mismatch".into())
    );
    let created_wrong_status = r#"{"data":{"id":"agent-1","status":"approved","version":1}}"#;
    let port = http(Rec::posting(200, created_wrong_status));
    assert_eq!(
        run(port.create_agent("Desk assistant", "Answer invoice questions", "agent-key-1"))
            .expect_err("create status mismatch must fail"),
        AdminError::Unavailable("agent change status mismatch".into())
    );
}

#[test]
fn agent_action_notes_keys_and_parse() {
    let draft = sample_agent();
    let approved = Agent {
        status: "approved".into(),
        ..sample_agent()
    };
    let perm = "Your role can view agents but cannot change them. Agent changes need the ai.manage permission.";
    assert_eq!(
        agent_action_note(&Access::none(), &draft, AgentAction::Approve).as_deref(),
        Some(perm)
    );
    assert_eq!(
        agent_action_note(&Access::none(), &approved, AgentAction::Retire).as_deref(),
        Some(perm)
    );
    assert_eq!(
        agent_action_note(&manage_access(), &draft, AgentAction::Approve),
        None
    );
    assert_eq!(
        agent_action_note(&manage_access(), &draft, AgentAction::Reject),
        None
    );
    assert_eq!(
        agent_action_note(&manage_access(), &approved, AgentAction::Retire),
        None
    );
    assert_eq!(
        agent_action_note(&manage_access(), &approved, AgentAction::Approve).as_deref(),
        Some("Only a draft agent can be approved.")
    );
    assert_eq!(
        agent_action_note(&manage_access(), &draft, AgentAction::Retire).as_deref(),
        Some("Only an approved agent can be retired.")
    );
    assert_eq!(AgentAction::Approve.as_str(), "approve");
    assert_eq!(AgentAction::Reject.status(), "rejected");
    assert_eq!(AgentAction::Retire.status(), "retired");
    for action in [AgentAction::Approve, AgentAction::Reject, AgentAction::Retire] {
        assert_eq!(AgentAction::parse(action.as_str()), Some(action));
    }
    assert_eq!(AgentAction::parse("revoke"), None);
    assert_eq!(AgentAction::parse(""), None);
    let key = agent_action_key("agent-1", AgentAction::Approve, 1, "reviewed ok");
    assert_eq!(key.len(), 72);
    assert!(key.starts_with("erpx-v1-"));
    assert!(erpx_client::wire::valid_command_key(&key));
    assert_eq!(
        key,
        agent_action_key("agent-1", AgentAction::Approve, 1, "  reviewed ok  ")
    );
    assert_ne!(
        key,
        agent_action_key("agent-1", AgentAction::Reject, 1, "reviewed ok")
    );
    assert_ne!(
        key,
        version_action_key("agent-1", VersionAction::Approve, 1, "reviewed ok")
    );
}

#[test]
fn agent_create_ready_key_and_row() {
    assert!(agent_create_ready("Desk assistant", "Answer invoice questions"));
    assert!(agent_create_ready("  Desk assistant  ", "  Answer invoice questions  "));
    assert!(!agent_create_ready("x", "Answer invoice questions"));
    assert!(!agent_create_ready("Desk assistant", "ab"));
    assert!(!agent_create_ready("", "Answer invoice questions"));
    assert!(agent_create_ready(&"n".repeat(120), "Answer invoice questions"));
    assert!(!agent_create_ready(&"n".repeat(121), "Answer invoice questions"));
    assert!(agent_create_ready("😀", "Answer invoice questions"));
    assert!(agent_create_ready("Desk assistant", &"p".repeat(3000)));
    assert!(!agent_create_ready("Desk assistant", &"p".repeat(3001)));
    let key = agent_create_key("Desk assistant", "Answer invoice questions");
    assert_eq!(key.len(), 72);
    assert!(erpx_client::wire::valid_command_key(&key));
    assert_eq!(
        key,
        agent_create_key("  Desk assistant  ", "  Answer invoice questions  ")
    );
    assert_ne!(
        key,
        agent_create_key("Desk assistant", "Different purpose here")
    );
    let row = agent_row(&sample_agent());
    assert_eq!(row.id, "agent-1");
    assert_eq!(row.title, "Desk assistant");
    assert_eq!(row.sub, "draft · agent-1");
    assert!(row.amount.is_empty());
}

const IAM_ASSIGNMENT_ROW: &str = r#"{"id":"iam-asg-1","user_id":"u-target","role":"employee","modules_json":"{}","company_id":"co1","branch_id":null,"valid_from":1730000000000,"valid_until":1730003600000,"revoked_at":null,"version":1,"scope_kind":"branch","scope_node_id":"branch-9","parent_id":null,"source":"manual","source_id":null,"identity_status":"active","login_policy":"local","person_id":null,"connection_id":null,"identity_version":null,"group_name":null,"mapping_connection_id":null,"directory_enabled":null,"observed_at":null,"connection_status":null,"active":true}"#;

const IAM_REVOKED_ROW: &str = r#"{"id":"iam-asg-2","user_id":"u-old","role":"viewer","modules_json":"{}","company_id":"co1","branch_id":null,"valid_from":1730000000000,"valid_until":1730003600000,"revoked_at":1730001000000,"version":2,"scope_kind":"holding","scope_node_id":null,"parent_id":null,"source":"manual","source_id":null,"identity_status":null,"login_policy":null,"person_id":null,"connection_id":null,"identity_version":null,"group_name":null,"mapping_connection_id":null,"directory_enabled":null,"observed_at":null,"connection_status":null,"active":false}"#;

const IAM_ROLE_ROW: &str = r#"{"id":"employee","name":"Employee","companyId":"co1","revision":3,"builtIn":false,"permissions":["records.read"],"grantablePermissions":[],"scopes":["branch"],"status":"active"}"#;

fn iam_workspace_body() -> String {
    format!(
        "{{\"data\":{{\"assignments\":[{IAM_ASSIGNMENT_ROW},{IAM_REVOKED_ROW}],\"roles\":[{IAM_ROLE_ROW}],\"evaluatedAt\":1730002000000,\"currentAssignmentId\":\"asg-admin\",\"currentUserId\":\"admin-1\",\"scopeKind\":\"holding\",\"scopeNodeId\":null}},\"context\":{{\"permissions\":[\"iam.read\",\"iam.manage\"],\"role\":\"it_admin\"}}}}"
    )
}

fn sample_iam_assignment() -> IamAssignment {
    IamAssignment {
        id: "iam-asg-1".into(),
        user_id: "u-target".into(),
        role: "employee".into(),
        company_id: "co1".into(),
        branch_id: None,
        valid_from: 1730000000000,
        valid_until: 1730003600000,
        revoked_at: None,
        version: 1,
        scope_kind: "branch".into(),
        scope_node_id: Some("branch-9".into()),
        source: "manual".into(),
        active: true,
    }
}

fn sample_iam_workspace() -> IamWorkspace {
    let mut revoked = sample_iam_assignment();
    revoked.id = "iam-asg-2".into();
    revoked.user_id = "u-old".into();
    revoked.role = "viewer".into();
    revoked.revoked_at = Some(1730001000000);
    revoked.version = 2;
    revoked.scope_kind = "holding".into();
    revoked.scope_node_id = None;
    revoked.active = false;
    IamWorkspace {
        assignments: vec![sample_iam_assignment(), revoked],
        roles: vec![IamRole {
            id: "employee".into(),
            name: "Employee".into(),
            status: "active".into(),
            revision: 3,
        }],
        evaluated_at: 1730002000000,
        current_assignment_id: "asg-admin".into(),
        current_user_id: "admin-1".into(),
        scope_kind: "holding".into(),
        scope_node_id: None,
    }
}

#[test]
fn http_get_iam_workspace_reads_assignments_and_roles() {
    let body = iam_workspace_body();
    let rec = Rec::new(200, &body);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.get_iam_workspace()).expect("iam workspace read");
    assert_eq!(got, sample_iam_workspace());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
    assert_eq!(
        run(port.access()).expect("access"),
        Access {
            ai_read: false,
            iam_read: true,
            ai_manage: false,
            iam_manage: true,
            role: Some("it_admin".to_owned()),
        }
    );
    let rec = Rec::new(200, &body);
    let port = http(rec);
    assert_eq!(
        run(port.get_iam_assignment("iam-asg-1")).expect("iam assignment read"),
        Some(sample_iam_assignment())
    );
    assert_eq!(
        run(port.get_record(RecordKind::IamAssignment, "iam-asg-1")).expect("record read"),
        Some(RecordDetail::IamAssignment(sample_iam_assignment()))
    );
    assert_eq!(
        run(port.get_iam_assignment("iam-missing")).expect("missing assignment"),
        None
    );
}

#[test]
fn http_iam_workspace_empty_lists_are_ready() {
    let body = r#"{"data":{"assignments":[],"roles":[],"evaluatedAt":1730002000000,"currentAssignmentId":"asg-admin","currentUserId":"admin-1","scopeKind":"holding","scopeNodeId":null},"context":{"permissions":["iam.read"],"role":"viewer"}}"#;
    let port = http(Rec::new(200, body));
    let got = run(port.get_iam_workspace()).expect("empty iam workspace");
    assert!(got.assignments.is_empty());
    assert!(got.roles.is_empty());
    assert_eq!(got.current_user_id, "admin-1");
}

#[test]
fn http_iam_workspace_rejects_bad_shapes_without_fabricating_rows() {
    let body = iam_workspace_body();
    let row_err = AdminError::Unavailable("malformed iam assignment row".into());
    let workspace_err = AdminError::Unavailable("malformed iam assignment workspace".into());
    let cases: Vec<(String, AdminError)> = vec![
        (
            body.replace(r#""scope_kind":"branch""#, r#""scope_kind":"nowhere""#),
            row_err.clone(),
        ),
        (
            body.replace(
                r#""valid_until":1730003600000"#,
                r#""valid_until":1730000000000"#,
            ),
            row_err.clone(),
        ),
        (
            body.replace(r#""source":"manual""#, r#""source":"unknown""#),
            row_err.clone(),
        ),
        (
            body.replace(r#""modules_json":"{}""#, r#""modules_json":"not-json""#),
            row_err.clone(),
        ),
        (
            body.replace(r#""revoked_at":null,"version":1"#, r#""revoked_at":1730001000000,"version":1"#),
            row_err.clone(),
        ),
        (
            body.replace(r#""id":"iam-asg-2""#, r#""id":"iam-asg-1""#),
            workspace_err.clone(),
        ),
        (
            body.replace(r#""status":"active""#, r#""status":"draft""#),
            AdminError::Unavailable("malformed iam role row".into()),
        ),
        (
            body.replace(r#""permissions":["records.read"]"#, r#""permissions":"records.read""#),
            AdminError::Unavailable("malformed iam role row".into()),
        ),
        (
            body.replace(r#""evaluatedAt":1730002000000,"#, ""),
            workspace_err.clone(),
        ),
        (
            body.replace(r#""scopeKind":"holding""#, r#""scopeKind":"platform""#),
            workspace_err,
        ),
    ];
    for (mutated, want) in cases {
        assert_ne!(mutated, body);
        let port = http(Rec::new(200, &mutated));
        assert_eq!(
            run(port.get_iam_workspace()).expect_err("bad iam workspace must fail"),
            want
        );
    }
}

#[test]
fn http_iam_workspace_errors_are_not_an_empty_workspace() {
    let port = http(Rec::new(403, DENIED_BODY));
    assert_eq!(
        run(port.get_iam_workspace()).expect_err("denied workspace must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::new(401, DENIED_BODY));
    assert_eq!(
        run(port.get_iam_workspace()).expect_err("unauthorized workspace must fail"),
        AdminError::Unauthorized
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_iam_workspace()).expect_err("down workspace must fail"),
        AdminError::Unavailable("connection refused".into())
    );
    let rec = Rec::new(200, &iam_workspace_body());
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.get_iam_workspace()).expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
}

const IAM_REVOKE_BODY: &str =
    r#"{"data":{"id":"iam-asg-1","status":"revoked","version":2},"context":{"permissions":["iam.read","iam.manage"],"role":"it_admin"}}"#;

#[test]
fn http_revoke_iam_assignment_posts_and_parses() {
    let rec = Rec::posting(200, IAM_REVOKE_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.revoke_iam_assignment(
        "iam-asg-1",
        1,
        "  no longer needed  ",
        "iam-revoke-key-1",
    ))
    .expect("iam revoke");
    assert_eq!(
        got,
        IamChange {
            id: "iam-asg-1".into(),
            status: "revoked".into(),
            version: 2,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments/iam-asg-1/revoke"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""expectedVersion":1"#), "{sent}");
    assert!(sent.contains(r#""reason":"no longer needed""#), "{sent}");
    assert!(!sent.contains("entity"), "{sent}");
    assert!(!sent.contains("  no longer needed  "), "{sent}");
    let headers = &calls[0].2;
    assert!(headers
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == "iam-revoke-key-1"));
    assert!(headers
        .iter()
        .any(|(name, value)| name == "content-type" && value == "application/json"));
    assert!(headers
        .iter()
        .any(|(name, value)| name == "x-erpx-context-company" && value == "co1"));
}

#[test]
fn http_revoke_iam_assignment_replay_returns_same_receipt() {
    let rec = Rec::posting(200, IAM_REVOKE_BODY);
    let port = http(rec.clone());
    let first = run(port.revoke_iam_assignment(
        "iam-asg-1",
        1,
        "no longer needed",
        "iam-revoke-key-1",
    ))
    .expect("first revoke");
    let replay = run(port.revoke_iam_assignment(
        "iam-asg-1",
        1,
        "no longer needed",
        "iam-revoke-key-1",
    ))
    .expect("replayed revoke");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}

#[test]
fn http_revoke_iam_assignment_validation_fails_without_transport() {
    let long_reason = "r".repeat(1001);
    let cases: Vec<(&str, i64, &str, &str, AdminError)> = vec![
        (
            "",
            1,
            "no longer needed",
            "iam-revoke-key-1",
            AdminError::Invalid("assignment id is required".into()),
        ),
        (
            "iam-asg-1",
            0,
            "no longer needed",
            "iam-revoke-key-1",
            AdminError::Invalid("assignment version must be positive".into()),
        ),
        (
            "iam-asg-1",
            1_000_000_001,
            "no longer needed",
            "iam-revoke-key-1",
            AdminError::Invalid("assignment version must be positive".into()),
        ),
        (
            "iam-asg-1",
            1,
            "ab",
            "iam-revoke-key-1",
            AdminError::Invalid("Provide an IAM assignment revoke reason.".into()),
        ),
        (
            "iam-asg-1",
            1,
            &long_reason,
            "iam-revoke-key-1",
            AdminError::Invalid("Provide an IAM assignment revoke reason.".into()),
        ),
        (
            "iam-asg-1",
            1,
            "bad\u{0007}reason",
            "iam-revoke-key-1",
            AdminError::Invalid("Provide an IAM assignment revoke reason.".into()),
        ),
        (
            "iam-asg-1",
            1,
            "no longer needed",
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (id, version, reason, key, want) in cases {
        let rec = Rec::posting(200, IAM_REVOKE_BODY);
        let port = http(rec.clone());
        let err = run(port.revoke_iam_assignment(id, version, reason, key))
            .expect_err("invalid iam revoke must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, IAM_REVOKE_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.revoke_iam_assignment("iam-asg-1", 1, "no longer needed", "iam-revoke-key-1"))
            .expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_revoke_iam_assignment_errors_and_mismatches_fail_closed() {
    let port = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(port.revoke_iam_assignment("iam-asg-1", 1, "no longer needed", "iam-revoke-key-1"))
            .expect_err("forbidden revoke must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::posting(409, CONFLICT_BODY));
    assert_eq!(
        run(port.revoke_iam_assignment("iam-asg-1", 1, "no longer needed", "iam-revoke-key-1"))
            .expect_err("stale revoke must fail"),
        AdminError::Conflict("Use the current session version.".into())
    );
    let wrong_status = r#"{"data":{"id":"iam-asg-1","status":"active","version":2}}"#;
    let port = http(Rec::posting(200, wrong_status));
    assert_eq!(
        run(port.revoke_iam_assignment("iam-asg-1", 1, "no longer needed", "iam-revoke-key-1"))
            .expect_err("status mismatch must fail"),
        AdminError::Unavailable("iam assignment change status mismatch".into())
    );
    let wrong_version = r#"{"data":{"id":"iam-asg-1","status":"revoked","version":7}}"#;
    let port = http(Rec::posting(200, wrong_version));
    assert_eq!(
        run(port.revoke_iam_assignment("iam-asg-1", 1, "no longer needed", "iam-revoke-key-1"))
            .expect_err("version mismatch must fail"),
        AdminError::Unavailable("iam assignment change version mismatch".into())
    );
    let wrong_id = r#"{"data":{"id":"iam-asg-9","status":"revoked","version":2}}"#;
    let port = http(Rec::posting(200, wrong_id));
    assert_eq!(
        run(port.revoke_iam_assignment("iam-asg-1", 1, "no longer needed", "iam-revoke-key-1"))
            .expect_err("id mismatch must fail"),
        AdminError::Unavailable("iam assignment change id mismatch".into())
    );
    let short = r#"{"data":{"id":"iam-asg-1"}}"#;
    let port = http(Rec::posting(200, short));
    assert_eq!(
        run(port.revoke_iam_assignment("iam-asg-1", 1, "no longer needed", "iam-revoke-key-1"))
            .expect_err("short reply must fail"),
        AdminError::Unavailable("malformed iam assignment change row".into())
    );
}

#[test]
fn iam_helpers_gate_by_role_and_state_and_key_is_deterministic() {
    let perm = "Your role can view IAM assignments but cannot revoke them. Revoking an assignment needs the iam.manage permission.";
    let active = sample_iam_assignment();
    assert_eq!(
        iam_revoke_note(&Access::none(), &active).as_deref(),
        Some(perm)
    );
    assert_eq!(
        iam_revoke_note(
            &Access {
                ai_read: false,
                iam_read: true,
                ai_manage: false,
                iam_manage: false,
                role: Some("viewer".to_owned()),
            },
            &active,
        )
        .as_deref(),
        Some(perm)
    );
    let manage = manage_access();
    assert_eq!(iam_revoke_note(&manage, &active), None);
    let mut revoked = active.clone();
    revoked.revoked_at = Some(1730001000000);
    revoked.active = false;
    assert_eq!(
        iam_revoke_note(&manage, &revoked).as_deref(),
        Some("This assignment has already been revoked.")
    );
    assert!(!iam_reason_ready("ab"));
    assert!(iam_reason_ready("abc"));
    assert!(iam_reason_ready("  abc  "));
    assert!(iam_reason_ready(&"r".repeat(1000)));
    assert!(!iam_reason_ready(&"r".repeat(1001)));
    assert!(!iam_reason_ready("bad\u{0007}reason"));
    let key = iam_revoke_key("iam-asg-1", 1, "no longer needed");
    assert!(erpx_client::wire::valid_command_key(&key));
    assert_eq!(key, iam_revoke_key("iam-asg-1", 1, "  no longer needed  "));
    assert_ne!(key, iam_revoke_key("iam-asg-1", 2, "no longer needed"));
    assert_ne!(key, iam_revoke_key("iam-asg-2", 1, "no longer needed"));
    assert_ne!(key, iam_revoke_key("iam-asg-1", 1, "different reason"));
    let row = iam_assignment_row(&active);
    assert_eq!(row.id, "iam-asg-1");
    assert_eq!(row.title, "employee");
    assert_eq!(row.sub, "active · u-target");
    let role = iam_role_row(&sample_iam_workspace().roles[0]);
    assert_eq!(role.title, "Employee");
    assert_eq!(role.sub, "active · employee");
    let (assignments, roles) = iam_rows(&sample_iam_workspace());
    assert_eq!(assignments.len(), 2);
    assert_eq!(assignments[1].sub, "revoked · u-old");
    assert_eq!(roles.len(), 1);
    let empty = IamWorkspace {
        assignments: Vec::new(),
        roles: Vec::new(),
        evaluated_at: 0,
        current_assignment_id: "asg-admin".into(),
        current_user_id: "admin-1".into(),
        scope_kind: "holding".into(),
        scope_node_id: None,
    };
    let (assignments, roles) = iam_rows(&empty);
    assert!(assignments.is_empty());
    assert!(roles.is_empty());
}

#[test]
fn mock_iam_reads_and_revoke_fail_closed() {
    assert_eq!(
        run(Mock.get_iam_workspace()).expect_err("mock iam workspace must fail closed"),
        AdminError::Unavailable(
            "iam assignment workspace read is not available in this workspace.".into()
        )
    );
    assert_eq!(
        run(Mock.get_iam_assignment("iam-asg-1")).expect_err("mock iam assignment must fail closed"),
        AdminError::Unavailable(
            "iam_assignment record read is not available in this workspace.".into()
        )
    );
    assert_eq!(
        run(Mock.revoke_iam_assignment(
            "iam-asg-1",
            1,
            "no longer needed",
            "iam-revoke-key-1",
        ))
        .expect_err("mock iam revoke must fail closed"),
        AdminError::Unavailable(
            "iam assignment revoke is not available in this workspace.".into()
        )
    );
}

fn brand_identity_text(short: &str, tagline: &str, accent: &str, logo: Option<&str>) -> String {
    let logo = match logo {
        Some(value) => format!("\"{value}\""),
        None => "null".to_owned(),
    };
    format!(
        "{{\"identity\":{{\"shortName\":\"{short}\",\"tagline\":\"{tagline}\"}},\"visual\":{{\"accentColor\":\"{accent}\",\"logoPublicationId\":{logo}}}}}"
    )
}

fn brand_escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn brand_draft_text(
    id: &str,
    status: &str,
    based_revision: i64,
    version: i64,
    created_by: &str,
    updated_by: &str,
    short: &str,
) -> String {
    let identity = brand_escaped(&brand_identity_text(short, "Draft tagline", "#112233", Some("logo-1")));
    format!(
        "{{\"id\":\"{id}\",\"company_id\":\"co1\",\"based_revision\":{based_revision},\"identity_json\":\"{identity}\",\"status\":\"{status}\",\"version\":{version},\"created_by\":\"{created_by}\",\"updated_by\":\"{updated_by}\",\"created_at\":1730000000000,\"updated_at\":1730001000000}}"
    )
}

fn brand_version_text(
    id: &str,
    revision: i64,
    short: &str,
    published_at: i64,
) -> String {
    let identity = brand_escaped(&brand_identity_text(short, "Approved goods", "#224488", None));
    format!(
        "{{\"id\":\"{id}\",\"company_id\":\"co1\",\"revision\":{revision},\"identity_json\":\"{identity}\",\"draft_id\":\"bd-0\",\"draft_version\":2,\"created_by\":\"u2\",\"published_by\":\"u9\",\"published_at\":{published_at}}}"
    )
}

fn brand_active_text() -> String {
    let identity = brand_identity_text("Acme Two", "Current goods", "#445566", Some("logo-1"));
    let escaped = brand_escaped(&identity);
    format!(
        "{{\"id\":\"bv-2\",\"company_id\":\"co1\",\"revision\":2,\"identity_json\":\"{escaped}\",\"identity\":{identity},\"draft_id\":\"bd-9\",\"draft_version\":3,\"created_by\":\"u2\",\"published_by\":\"u9\",\"published_at\":1730002000000,\"active_version\":4}}"
    )
}

fn brand_event_text() -> String {
    "{\"id\":\"ev-1\",\"company_id\":\"co1\",\"record_id\":\"bd-1\",\"action\":\"brand.identity.save\",\"version\":3,\"actor_id\":\"u2\",\"reason\":\"Saved the reviewed draft\",\"details_json\":\"{}\",\"created_at\":1730001000000}".to_owned()
}

fn brand_workspace_body(
    drafts: &[String],
    versions: &[String],
    active: &str,
) -> String {
    brand_workspace_body_with_history(drafts, versions, &[brand_event_text()], active)
}

fn brand_workspace_body_with_history(
    drafts: &[String],
    versions: &[String],
    history: &[String],
    active: &str,
) -> String {
    let drafts = drafts.join(",");
    let versions = versions.join(",");
    let history = history.join(",");
    let snapshot = brand_escaped(&brand_identity_text("Acme Two", "Current goods", "#445566", Some("logo-1")));
    let initial = brand_identity_text("Acme Two", "Current goods", "#445566", Some("logo-1"));
    format!(
        "{{\"data\":{{\"drafts\":[{drafts}],\"versions\":[{versions}],\"locks\":[{{\"company_id\":\"co1\",\"category\":\"identity\",\"locked\":true,\"approved_snapshot_json\":\"{snapshot}\",\"version\":2,\"updated_by\":\"owner-1\",\"reason\":\"Protect the approved identity\",\"updated_at\":1730000500000}},{{\"company_id\":\"co1\",\"category\":\"visual\",\"locked\":false,\"approved_snapshot_json\":\"{{}}\",\"version\":1,\"updated_by\":\"owner-1\",\"reason\":\"Keep the visual category open\",\"updated_at\":1730000500000}}],\"history\":[{history}],\"active\":{active},\"initial\":{initial},\"media\":[{{\"id\":\"logo-1\",\"name\":\"Acme logo\"}},{{\"id\":\"logo-2\",\"name\":null}}],\"actor_id\":\"admin-1\",\"can_manage\":true,\"can_lock\":true}}}}"
    )
}

fn sample_brand_identity(short: &str) -> BrandIdentity {
    BrandIdentity {
        short_name: short.to_owned(),
        tagline: "Draft tagline".to_owned(),
        accent_color: "#112233".to_owned(),
        logo_publication_id: Some("logo-1".to_owned()),
    }
}

fn sample_brand_draft() -> BrandDraft {
    BrandDraft {
        id: "bd-1".to_owned(),
        company_id: "co1".to_owned(),
        based_revision: 2,
        identity: sample_brand_identity("Acme New"),
        status: "draft".to_owned(),
        version: 3,
        created_by: "u2".to_owned(),
        updated_by: "u3".to_owned(),
        created_at: 1730000000000,
        updated_at: 1730001000000,
    }
}

fn sample_brand_version() -> BrandVersion {
    BrandVersion {
        id: "bv-1".to_owned(),
        company_id: "co1".to_owned(),
        revision: 1,
        identity: BrandIdentity {
            short_name: "Acme".to_owned(),
            tagline: "Approved goods".to_owned(),
            accent_color: "#224488".to_owned(),
            logo_publication_id: None,
        },
        draft_id: "bd-0".to_owned(),
        draft_version: 2,
        created_by: "u2".to_owned(),
        published_by: "u9".to_owned(),
        published_at: 1720000000000,
    }
}

fn sample_brand_workspace() -> BrandWorkspace {
    let active_identity = BrandIdentity {
        short_name: "Acme Two".to_owned(),
        tagline: "Current goods".to_owned(),
        accent_color: "#445566".to_owned(),
        logo_publication_id: Some("logo-1".to_owned()),
    };
    BrandWorkspace {
        drafts: vec![sample_brand_draft()],
        versions: vec![
            BrandVersion {
                id: "bv-2".to_owned(),
                revision: 2,
                identity: BrandIdentity {
                    short_name: "Acme Two".to_owned(),
                    tagline: "Approved goods".to_owned(),
                    accent_color: "#224488".to_owned(),
                    logo_publication_id: None,
                },
                published_at: 1730002000000,
                ..sample_brand_version()
            },
            sample_brand_version(),
        ],
        locks: vec![
            BrandLock {
                company_id: "co1".to_owned(),
                category: BrandCategory::Identity,
                locked: true,
                version: 2,
                updated_by: "owner-1".to_owned(),
                reason: "Protect the approved identity".to_owned(),
                updated_at: 1730000500000,
            },
            BrandLock {
                company_id: "co1".to_owned(),
                category: BrandCategory::Visual,
                locked: false,
                version: 1,
                updated_by: "owner-1".to_owned(),
                reason: "Keep the visual category open".to_owned(),
                updated_at: 1730000500000,
            },
        ],
        history: vec![BrandEvent {
            id: "ev-1".to_owned(),
            company_id: "co1".to_owned(),
            record_id: "bd-1".to_owned(),
            action: "brand.identity.save".to_owned(),
            version: 3,
            actor_id: "u2".to_owned(),
            reason: "Saved the reviewed draft".to_owned(),
            created_at: 1730001000000,
        }],
        active: Some(BrandActive {
            id: "bv-2".to_owned(),
            company_id: "co1".to_owned(),
            revision: 2,
            identity: active_identity.clone(),
            draft_id: "bd-9".to_owned(),
            draft_version: 3,
            created_by: "u2".to_owned(),
            published_by: "u9".to_owned(),
            published_at: 1730002000000,
            active_version: 4,
        }),
        initial: active_identity,
        media: vec![
            BrandMedia {
                id: "logo-1".to_owned(),
                name: Some("Acme logo".to_owned()),
            },
            BrandMedia {
                id: "logo-2".to_owned(),
                name: None,
            },
        ],
        actor_id: "admin-1".to_owned(),
        can_manage: true,
        can_lock: true,
    }
}

fn brand_body() -> String {
    brand_workspace_body(
        &[brand_draft_text("bd-1", "draft", 2, 3, "u2", "u3", "Acme New")],
        &[
            brand_version_text("bv-2", 2, "Acme Two", 1730002000000),
            brand_version_text("bv-1", 1, "Acme", 1720000000000),
        ],
        &brand_active_text(),
    )
}

#[test]
fn http_get_brand_workspace_reads_all_lists() {
    let rec = Rec::new(200, &brand_body());
    let port = http(rec.clone());
    let page = run(port.get_brand_workspace()).expect("brand workspace read");
    assert_eq!(page, sample_brand_workspace());
    assert_eq!(page.published_version(), 4);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/v1/holdings/acme/brand");
}

#[test]
fn http_brand_workspace_empty_lists_are_ready() {
    let rec = Rec::new(
        200,
        &brand_workspace_body_with_history(&[], &[], &[], "null"),
    );
    let port = http(rec.clone());
    let page = run(port.get_brand_workspace()).expect("empty brand workspace is ready");
    assert!(page.drafts.is_empty());
    assert!(page.versions.is_empty());
    assert!(page.history.is_empty());
    assert!(page.active.is_none());
    assert_eq!(page.published_version(), 0);
    assert_eq!(page.initial.short_name, "Acme Two");
}

#[test]
fn http_brand_workspace_rejects_bad_shapes_without_fabricating_rows() {
    let good = brand_body();
    let mut cases: Vec<String> = Vec::new();
    cases.push(good.replace("\"status\":\"draft\"", "\"status\":\"archived\""));
    cases.push(good.replace("1730001000000", "\"soon\""));
    cases.push(good.replace("\"published_by\":\"u9\",\"published_at\":1720000000000", "\"published_by\":\"u2\",\"published_at\":1720000000000"));
    cases.push(good.replace("\"can_manage\":true", "\"can_manage\":\"yes\""));
    cases.push(good.replace("\"category\":\"identity\"", "\"category\":\"other\""));
    cases.push(good.replace("\"accentColor\":\"#445566\",", "\"accentColor\":\"red\","));
    let dup_draft = brand_draft_text("bd-1", "draft", 2, 3, "u2", "u3", "Acme New");
    cases.push(brand_workspace_body(
        &[dup_draft.clone(), dup_draft],
        &[],
        "null",
    ));
    let events: Vec<String> = (0..201)
        .map(|index| {
            format!(
                "{{\"id\":\"ev-{index}\",\"company_id\":\"co1\",\"record_id\":\"bd-1\",\"action\":\"save\",\"version\":1,\"actor_id\":\"u2\",\"reason\":\"Saved a draft\",\"details_json\":\"{{}}\",\"created_at\":1730001000000}}"
            )
        })
        .collect();
    let start = good.find("\"history\":[").expect("history marker");
    let end = start + good[start..].find("],\"active\"").expect("history end") + 1;
    let mut big = good.clone();
    big.replace_range(start..end, &format!("\"history\":[{}]", events.join(",")));
    cases.push(big);
    for body in cases {
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let err = run(port.get_brand_workspace()).expect_err("malformed brand workspace must fail");
        assert!(
            matches!(err, AdminError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn http_brand_workspace_errors_are_not_an_empty_workspace() {
    let rec = Rec::new(403, DENIED_BODY);
    let port = http(rec);
    assert_eq!(
        run(port.get_brand_workspace()).expect_err("denied brand read must fail"),
        AdminError::Forbidden
    );
    let rec = Rec::new(401, DENIED_BODY);
    let port = http(rec);
    assert_eq!(
        run(port.get_brand_workspace()).expect_err("unauthorized brand read must fail"),
        AdminError::Unauthorized
    );
    let rec = Rec::new(404, GENERIC_404_BODY);
    let port = http(rec);
    assert_eq!(
        run(port.get_brand_workspace()).expect_err("missing brand workspace must fail"),
        AdminError::NotFound
    );
    let rec = Rec::down("connection refused");
    let port = http(rec);
    assert_eq!(
        run(port.get_brand_workspace()).expect_err("down brand read must fail"),
        AdminError::Unavailable("connection refused".into())
    );
}

#[test]
fn http_get_record_reads_brand_kinds_from_workspace() {
    let rec = Rec::new(200, &brand_body());
    let port = http(rec.clone());
    let draft = run(port.get_brand_draft("bd-1")).expect("brand draft by id");
    assert_eq!(draft, Some(sample_brand_draft()));
    let version = run(port.get_brand_version("bv-1")).expect("brand version by id");
    assert_eq!(version, Some(sample_brand_version()));
    let missing = run(port.get_record(RecordKind::BrandDraft, "gone")).expect("missing brand draft");
    assert!(missing.is_none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls
        .iter()
        .all(|call| call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/brand"));
}

const BRAND_KEY: &str = "brand-cmd-key-0001";

fn brand_reason() -> &'static str {
    "Reviewed the new Brand identity"
}

#[test]
fn http_save_brand_draft_create_posts_and_parses() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"brand-draft-brand-cmd-key-0001","status":"draft","version":1}}"#,
    );
    let port = http(rec.clone());
    let change = run(port.save_brand_draft(
        None,
        None,
        4,
        &sample_brand_identity("Acme New"),
        brand_reason(),
        BRAND_KEY,
    ))
    .expect("brand draft create");
    assert_eq!(change.id, "brand-draft-brand-cmd-key-0001");
    assert_eq!(change.status, "draft");
    assert_eq!(change.version, 1);
    assert!(change.published_id.is_none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST {\"action\":\"save\""));
    assert!(calls[0].0.contains("\"expectedPublishedVersion\":4"));
    assert!(calls[0].0.contains("\"shortName\":\"Acme New\""));
    assert!(calls[0].0.contains("\"accentColor\":\"#112233\""));
    assert!(calls[0].0.contains("\"logoPublicationId\":\"logo-1\""));
    assert!(!calls[0].0.contains("\"expectedVersion\""));
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/v1/holdings/acme/brand");
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == BRAND_KEY));
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "content-type" && value == "application/json"));
}

#[test]
fn http_save_brand_draft_edit_posts_id_and_expected_version() {
    let rec = Rec::posting(200, r#"{"data":{"id":"bd-1","status":"draft","version":4}}"#);
    let port = http(rec.clone());
    let change = run(port.save_brand_draft(
        Some("bd-1"),
        Some(3),
        4,
        &sample_brand_identity("Acme New"),
        brand_reason(),
        "brand-edit-key-001",
    ))
    .expect("brand draft edit");
    assert_eq!(change.version, 4);
    let calls = rec.calls();
    assert!(calls[0].0.contains("\"id\":\"bd-1\""));
    assert!(calls[0].0.contains("\"expectedVersion\":3"));
}

#[test]
fn http_publish_brand_draft_posts_and_parses_published_receipt() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"bd-1","status":"published","version":4,"publishedId":"brand-version-brand-cmd-key-0001","revision":3,"publishedVersion":5}}"#,
    );
    let port = http(rec.clone());
    let change = run(port.publish_brand_draft("bd-1", 3, 4, brand_reason(), BRAND_KEY))
        .expect("brand draft publish");
    assert_eq!(change.id, "bd-1");
    assert_eq!(change.status, "published");
    assert_eq!(change.version, 4);
    assert_eq!(
        change.published_id.as_deref(),
        Some("brand-version-brand-cmd-key-0001")
    );
    assert_eq!(change.revision, Some(3));
    assert_eq!(change.published_version, Some(5));
    let calls = rec.calls();
    assert!(calls[0].0.starts_with("POST {\"action\":\"publish\""));
    assert!(calls[0].0.contains("\"expectedPublishedVersion\":4"));
}

#[test]
fn http_publish_brand_draft_replay_returns_same_receipt() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"bd-1","status":"published","version":4,"publishedId":"brand-version-brand-cmd-key-0001","revision":3,"publishedVersion":5}}"#,
    );
    let port = http(rec.clone());
    let first = run(port.publish_brand_draft("bd-1", 3, 4, brand_reason(), BRAND_KEY))
        .expect("first publish");
    let second = run(port.publish_brand_draft("bd-1", 3, 4, brand_reason(), BRAND_KEY))
        .expect("published replay");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    let keys: Vec<&str> = calls
        .iter()
        .map(|call| {
            call.2
                .iter()
                .find(|(name, _)| name == "idempotency-key")
                .map(|(_, value)| value.as_str())
                .expect("idempotency key")
        })
        .collect();
    assert_eq!(keys, vec![BRAND_KEY, BRAND_KEY]);
}

#[test]
fn http_cancel_brand_draft_posts_and_parses() {
    let rec = Rec::posting(200, r#"{"data":{"id":"bd-1","status":"cancelled","version":4}}"#);
    let port = http(rec.clone());
    let change = run(port.cancel_brand_draft("bd-1", 3, brand_reason(), BRAND_KEY))
        .expect("brand draft cancel");
    assert_eq!(change.status, "cancelled");
    assert_eq!(change.version, 4);
    assert!(rec.calls()[0].0.starts_with("POST {\"action\":\"cancel\""));
}

#[test]
fn http_rollback_brand_version_posts_and_parses() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"bv-1","revision":1,"publishedVersion":5}}"#,
    );
    let port = http(rec.clone());
    let change = run(port.rollback_brand_version("bv-1", 4, brand_reason(), BRAND_KEY))
        .expect("brand rollback");
    assert_eq!(change.id, "bv-1");
    assert_eq!(change.revision, 1);
    assert_eq!(change.published_version, 5);
    let calls = rec.calls();
    assert!(calls[0].0.starts_with("POST {\"action\":\"rollback\""));
    assert!(calls[0].0.contains("\"publishedId\":\"bv-1\""));
    assert!(calls[0].0.contains("\"expectedPublishedVersion\":4"));
}

#[test]
fn http_change_brand_category_lock_posts_and_parses() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"category":"visual","locked":true,"version":2}}"#,
    );
    let port = http(rec.clone());
    let change = run(port.change_brand_category_lock(
        BrandCategory::Visual,
        true,
        1,
        4,
        brand_reason(),
        BRAND_KEY,
    ))
    .expect("brand category lock");
    assert_eq!(change.category, BrandCategory::Visual);
    assert!(change.locked);
    assert_eq!(change.version, 2);
    let calls = rec.calls();
    assert!(calls[0].0.starts_with("POST {\"action\":\"category-lock\""));
    assert!(calls[0].0.contains("\"category\":\"visual\""));
    assert!(calls[0].0.contains("\"locked\":true"));
    assert!(calls[0].0.contains("\"expectedVersion\":1"));
}

#[test]
fn http_brand_command_validation_fails_without_transport() {
    let rec = Rec::posting(200, "{}");
    let port = http(rec.clone());
    let identity = sample_brand_identity("Acme New");
    let long_short = BrandIdentity {
        short_name: "😀".repeat(41),
        ..identity.clone()
    };
    let empty_short = BrandIdentity {
        short_name: "  ".to_owned(),
        ..identity.clone()
    };
    let long_tagline = BrandIdentity {
        tagline: "x".repeat(161),
        ..identity.clone()
    };
    let bad_accent = BrandIdentity {
        accent_color: "224488".to_owned(),
        ..identity.clone()
    };
    let empty_logo = BrandIdentity {
        logo_publication_id: Some("  ".to_owned()),
        ..identity.clone()
    };
    for (label, ident) in [
        ("long short", &long_short),
        ("empty short", &empty_short),
        ("long tagline", &long_tagline),
        ("bad accent", &bad_accent),
        ("empty logo", &empty_logo),
    ] {
        let err = run(port.save_brand_draft(None, None, 4, ident, brand_reason(), BRAND_KEY))
            .expect_err(label);
        assert!(matches!(err, AdminError::Invalid(_)), "{label}: {err:?}");
    }
    let err = run(port.save_brand_draft(Some("bd-1"), None, 4, &identity, brand_reason(), BRAND_KEY))
        .expect_err("edit without expected version");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.save_brand_draft(None, Some(1), 4, &identity, brand_reason(), BRAND_KEY))
        .expect_err("create with expected version");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.save_brand_draft(None, None, -1, &identity, brand_reason(), BRAND_KEY))
        .expect_err("negative published version");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.save_brand_draft(None, None, 4, &identity, "no", BRAND_KEY))
        .expect_err("short brand reason");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.save_brand_draft(None, None, 4, &identity, brand_reason(), "bad key!"))
        .expect_err("invalid command key");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.publish_brand_draft("bd-1", 0, 4, brand_reason(), BRAND_KEY))
        .expect_err("publish zero draft version");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.cancel_brand_draft("", 3, brand_reason(), BRAND_KEY))
        .expect_err("cancel empty draft id");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.rollback_brand_version("bv-1", 0, brand_reason(), BRAND_KEY))
        .expect_err("rollback zero published version");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.change_brand_category_lock(
        BrandCategory::Identity,
        true,
        -1,
        4,
        brand_reason(),
        BRAND_KEY,
    ))
    .expect_err("lock negative version");
    assert!(matches!(err, AdminError::Invalid(_)));
    let err = run(port.change_brand_category_lock(
        BrandCategory::Identity,
        true,
        0,
        0,
        brand_reason(),
        BRAND_KEY,
    ))
    .expect_err("lock zero published version");
    assert!(matches!(err, AdminError::Invalid(_)));
    assert!(rec.calls().is_empty(), "validation must not reach transport");
    let rec = Rec::posting(200, "{}");
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    let err = run(port.save_brand_draft(None, None, 0, &identity, brand_reason(), BRAND_KEY))
        .expect_err("empty slug");
    assert_eq!(err, AdminError::Invalid("holding slug is required".into()));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_brand_command_errors_and_mismatches_fail_closed() {
    let rec = Rec::posting(409, DENIED_BODY);
    let port = http(rec);
    let err = run(port.publish_brand_draft("bd-1", 3, 4, brand_reason(), BRAND_KEY))
        .expect_err("conflict publish");
    assert!(matches!(err, AdminError::Conflict(_)), "{err:?}");
    let rec = Rec::post_down("connection refused");
    let port = http(rec);
    assert_eq!(
        run(port.cancel_brand_draft("bd-1", 3, brand_reason(), BRAND_KEY))
            .expect_err("down cancel"),
        AdminError::Unavailable("connection refused".into())
    );
    for reply in [
        r#"{"data":{"id":"bd-1","status":"draft","version":4,"publishedId":"bv-x","revision":3,"publishedVersion":5}}"#,
        r#"{"data":{"id":"bd-1","status":"published","version":9,"publishedId":"bv-x","revision":3,"publishedVersion":5}}"#,
        r#"{"data":{"id":"bd-1","status":"published","version":4,"revision":3,"publishedVersion":5}}"#,
        r#"{"data":{"id":"bd-2","status":"published","version":4,"publishedId":"bv-x","revision":3,"publishedVersion":5}}"#,
        r#"{"data":{"id":"bd-1","status":"published","version":4,"publishedId":"bv-x","revision":3,"publishedVersion":6}}"#,
    ] {
        let rec = Rec::posting(200, reply);
        let port = http(rec);
        let err = run(port.publish_brand_draft("bd-1", 3, 4, brand_reason(), BRAND_KEY))
            .expect_err("mismatched publish reply");
        assert!(matches!(err, AdminError::Unavailable(_)), "{err:?} for {reply}");
    }
    let rec = Rec::posting(200, r#"{"data":{"id":"bv-1","revision":1,"publishedVersion":9}}"#);
    let port = http(rec);
    let err = run(port.rollback_brand_version("bv-1", 4, brand_reason(), BRAND_KEY))
        .expect_err("mismatched rollback reply");
    assert!(matches!(err, AdminError::Unavailable(_)));
    let rec = Rec::posting(200, r#"{"data":{"category":"visual","locked":false,"version":2}}"#);
    let port = http(rec);
    let err = run(port.change_brand_category_lock(
        BrandCategory::Visual,
        true,
        1,
        4,
        brand_reason(),
        BRAND_KEY,
    ))
    .expect_err("mismatched lock reply");
    assert!(matches!(err, AdminError::Unavailable(_)));
    let rec = Rec::posting(200, r#"{"data":{"id":"bd-1","status":"draft","version":1,"publishedId":"bv-x"}}"#);
    let port = http(rec);
    let err = run(port.save_brand_draft(
        None,
        None,
        4,
        &sample_brand_identity("Acme New"),
        brand_reason(),
        BRAND_KEY,
    ))
    .expect_err("save reply with publish fields");
    assert!(matches!(err, AdminError::Unavailable(_)));
}

#[test]
fn brand_helpers_rows_notes_keys_and_bounds() {
    let draft = sample_brand_draft();
    let row = brand_draft_row(&draft);
    assert_eq!(row.id, "bd-1");
    assert_eq!(row.title, "Acme New");
    assert_eq!(row.sub, "draft · bd-1");
    assert_eq!(row.amount, "v3");
    let version = sample_brand_version();
    let row = brand_version_row(&version);
    assert_eq!(row.title, "Acme");
    assert_eq!(row.sub, "revision 1 · bv-1");
    assert_eq!(row.amount, "1720000000000");
    let workspace = sample_brand_workspace();
    let lock = &workspace.locks[0];
    let row = brand_lock_row(lock);
    assert_eq!(row.title, "identity");
    assert_eq!(row.sub, "locked · owner-1");
    assert_eq!(row.amount, "v2");
    let row = brand_event_row(&workspace.history[0]);
    assert_eq!(row.title, "brand.identity.save");
    assert!(row.sub.contains("Saved the reviewed draft"));
    let row = brand_media_row(&workspace.media[1]);
    assert_eq!(row.title, "logo-2");
    assert_eq!(row.sub, "");
    assert!(brand_save_note(true).is_none());
    assert!(brand_save_note(false)
        .expect("save note")
        .contains("organization.manage"));
    assert!(brand_publish_note(true, "admin-1", &draft).is_none());
    assert!(brand_publish_note(true, "u2", &draft)
        .expect("creator cannot publish")
        .contains("different person"));
    assert!(brand_publish_note(true, "u3", &draft)
        .expect("updater cannot publish")
        .contains("different person"));
    assert!(brand_publish_note(false, "admin-1", &draft)
        .expect("publish needs manage")
        .contains("organization.manage"));
    let mut published = draft.clone();
    published.status = "published".to_owned();
    assert!(brand_publish_note(true, "admin-1", &published)
        .expect("only draft publishes")
        .contains("Only a draft"));
    assert!(brand_cancel_note(true, &draft).is_none());
    assert!(brand_cancel_note(true, &published)
        .expect("only draft cancels")
        .contains("Only a draft"));
    assert!(brand_rollback_note(true, Some("bv-2"), "bv-1").is_none());
    assert!(brand_rollback_note(true, Some("bv-2"), "bv-2")
        .expect("active cannot rollback")
        .contains("already the published"));
    assert!(brand_rollback_note(true, None, "bv-1")
        .expect("no active no rollback")
        .contains("no published"));
    assert!(brand_rollback_note(false, Some("bv-2"), "bv-1")
        .expect("rollback needs manage")
        .contains("organization.manage"));
    assert!(brand_lock_note(true, true).is_none());
    assert!(brand_lock_note(false, true)
        .expect("lock needs owner")
        .contains("company.owner"));
    assert!(brand_lock_note(true, false)
        .expect("lock needs active")
        .contains("Publish a Brand identity"));
    assert!(brand_identity_ready("😀".repeat(40).as_str(), "", "#224488", ""));
    assert!(!brand_identity_ready("😀".repeat(41).as_str(), "", "#224488", ""));
    assert!(brand_identity_ready("Acme", &"😀".repeat(160), "#224488", ""));
    assert!(!brand_identity_ready("Acme", &"😀".repeat(161), "#224488", ""));
    assert!(brand_identity_ready("Acme", "", "#AABBCC", "logo-1"));
    assert!(!brand_identity_ready("Acme", "", "#aabbcc ", "logo-1") == false);
    assert!(!brand_identity_ready("", "", "#224488", ""));
    assert!(!brand_identity_ready("Acme", "", "224488", ""));
    assert!(!brand_identity_ready("Acme", "", "#22448", ""));
    assert!(!brand_identity_ready("Acme", "", "#22448g", ""));
    assert!(brand_reason_ready("😀😀😀"));
    assert!(!brand_reason_ready("😀😀"));
    assert!(brand_reason_ready(&"x".repeat(4000)));
    assert!(!brand_reason_ready(&"x".repeat(4001)));
    let identity = sample_brand_identity("Acme New");
    let key = brand_save_key("bd-1", 3, 4, &identity, brand_reason());
    assert_eq!(key, brand_save_key("bd-1", 3, 4, &identity, brand_reason()));
    assert_ne!(key, brand_save_key("bd-1", 4, 4, &identity, brand_reason()));
    assert_ne!(key, brand_save_key("bd-1", 3, 4, &identity, "Another reviewed reason"));
    assert_ne!(
        brand_publish_key("bd-1", 3, 4, brand_reason()),
        brand_cancel_key("bd-1", 3, brand_reason())
    );
    assert_ne!(
        brand_lock_key(BrandCategory::Identity, true, 0, 4, brand_reason()),
        brand_lock_key(BrandCategory::Visual, true, 0, 4, brand_reason())
    );
    assert_ne!(
        brand_rollback_key("bv-1", 4, brand_reason()),
        brand_rollback_key("bv-1", 5, brand_reason())
    );
}

#[test]
fn mock_brand_workspace_and_commands_fail_closed() {
    assert_eq!(
        run(Mock.get_brand_workspace()).expect_err("mock brand workspace must fail closed"),
        AdminError::Unavailable(
            "brand identity workspace read is not available in this workspace.".into()
        )
    );
    assert_eq!(
        run(Mock.get_brand_draft("bd-1")).expect_err("mock brand draft must fail closed"),
        AdminError::Unavailable(
            "brand_draft record read is not available in this workspace.".into()
        )
    );
    assert_eq!(
        run(Mock.save_brand_draft(
            None,
            None,
            0,
            &sample_brand_identity("Acme"),
            brand_reason(),
            BRAND_KEY,
        ))
        .expect_err("mock brand save must fail closed"),
        AdminError::Unavailable("brand draft save is not available in this workspace.".into())
    );
    assert_eq!(
        run(Mock.publish_brand_draft("bd-1", 1, 0, brand_reason(), BRAND_KEY))
            .expect_err("mock brand publish must fail closed"),
        AdminError::Unavailable("brand draft publish is not available in this workspace.".into())
    );
    assert_eq!(
        run(Mock.cancel_brand_draft("bd-1", 1, brand_reason(), BRAND_KEY))
            .expect_err("mock brand cancel must fail closed"),
        AdminError::Unavailable("brand draft cancel is not available in this workspace.".into())
    );
    assert_eq!(
        run(Mock.rollback_brand_version("bv-1", 1, brand_reason(), BRAND_KEY))
            .expect_err("mock brand rollback must fail closed"),
        AdminError::Unavailable(
            "brand version rollback is not available in this workspace.".into()
        )
    );
    assert_eq!(
        run(Mock.change_brand_category_lock(
            BrandCategory::Identity,
            true,
            0,
            1,
            brand_reason(),
            BRAND_KEY,
        ))
        .expect_err("mock brand lock must fail closed"),
        AdminError::Unavailable(
            "brand category lock change is not available in this workspace.".into()
        )
    );
}

fn billing_workspace_body(context: &str) -> String {
    format!(
        "{{\"data\":{{\"sandbox\":true,\"now\":1733000000000,\"account\":{{\"holding_id\":\"h001\",\"version\":7,\"customer_id\":\"cus_1\",\"payment_mode\":\"manual\",\"consent_at\":1730000000000,\"setup_state\":\"ready\",\"card_json\":\"{{\\\"brand\\\":\\\"visa\\\"}}\"}},\"enrollment\":{{\"id\":\"enr-1\",\"plan_id\":\"standard\",\"started_at\":1730000000000,\"ended_at\":null,\"pending_plan\":null,\"pending_end\":false,\"effective_at\":null}},\"plans\":[{{\"id\":\"standard\",\"revision\":2,\"name\":\"Standard\",\"support_satang\":9900,\"effective_month\":\"2026-01\"}}],\"periods\":[{{\"id\":\"per-1\",\"month\":\"2026-11\",\"start_at\":1730000000000,\"end_at\":1733000000000,\"plan_id\":\"standard\",\"plan_revision\":2,\"support_satang\":9900,\"costs_complete\":false,\"closed_at\":null}}],\"costs\":[{{\"id\":\"bc-1\",\"period_id\":\"per-1\",\"category\":\"hosting\",\"amount_satang\":12500,\"service_start\":1730000000000,\"service_end\":1731000000000,\"note\":\"November hosting\",\"simulated\":false,\"evidence_id\":\"ev-1\",\"invoice_id\":null,\"original_invoice_id\":null}},{{\"id\":\"bc-2\",\"period_id\":\"per-1\",\"category\":\"adjustment\",\"amount_satang\":-500,\"service_start\":1730000000000,\"service_end\":1731000000000,\"note\":\"Hosting correction\",\"simulated\":true,\"evidence_id\":null,\"invoice_id\":\"inv-1\",\"original_invoice_id\":\"inv-1\"}}],\"invoices\":[{{\"id\":\"inv-1\",\"period_id\":\"per-1\",\"kind\":\"main\",\"status\":\"open\",\"total_satang\":22400,\"lines_json\":\"[{{\\\"label\\\":\\\"support\\\"}},{{\\\"label\\\":\\\"hosting\\\"}}]\",\"stripe_id\":\"in_1\",\"hosted_url\":\"https://example.test/h/inv-1\",\"pdf_url\":null,\"due_at\":1734000000000,\"payment_state\":null,\"created_at\":1732000000000,\"original_invoice_id\":null}}],\"audit\":[{{\"id\":\"au-1\",\"actor\":\"admin-1\",\"action\":\"cost\",\"reason\":\"Recorded November hosting\",\"created_at\":1731000000000}}],\"jobs\":[{{\"id\":\"job-1\",\"state\":\"idle\",\"last_error\":null}}],\"legacy\":null}},\"context\":{context}}}"
    )
}

const BILLING_ADMIN_CONTEXT: &str =
    r#"{"userId":"admin-1","holdingId":"h001","platform":true,"role":"platform_admin","assignmentId":"asg-1","expiresAt":null}"#;

fn sample_billing_period() -> BillingPeriod {
    BillingPeriod {
        id: "per-1".into(),
        month: "2026-11".into(),
        start_at: 1730000000000,
        end_at: 1733000000000,
        plan_id: "standard".into(),
        plan_revision: 2,
        support_satang: 9900,
        costs_complete: false,
        closed_at: None,
    }
}

fn sample_billing_cost() -> BillingCost {
    BillingCost {
        id: "bc-1".into(),
        period_id: "per-1".into(),
        category: "hosting".into(),
        amount_satang: 12500,
        service_start: 1730000000000,
        service_end: 1731000000000,
        note: "November hosting".into(),
        simulated: false,
        evidence_id: Some("ev-1".into()),
        invoice_id: None,
        original_invoice_id: None,
    }
}

fn sample_billing_workspace() -> BillingWorkspace {
    BillingWorkspace {
        now: 1733000000000,
        account: Some(BillingAccount {
            holding_id: "h001".into(),
            version: 7,
            customer_id: Some("cus_1".into()),
            payment_mode: "manual".into(),
            consent_at: Some(1730000000000),
            setup_state: Some("ready".into()),
            card_present: true,
        }),
        enrollment: Some(BillingEnrollment {
            id: "enr-1".into(),
            plan_id: "standard".into(),
            started_at: 1730000000000,
            ended_at: None,
            pending_plan: None,
            pending_end: false,
            effective_at: None,
        }),
        plans: vec![BillingPlan {
            id: "standard".into(),
            revision: 2,
            name: "Standard".into(),
            support_satang: 9900,
            effective_month: "2026-01".into(),
        }],
        periods: vec![sample_billing_period()],
        costs: vec![
            sample_billing_cost(),
            BillingCost {
                id: "bc-2".into(),
                category: "adjustment".into(),
                amount_satang: -500,
                note: "Hosting correction".into(),
                simulated: true,
                evidence_id: None,
                invoice_id: Some("inv-1".into()),
                original_invoice_id: Some("inv-1".into()),
                ..sample_billing_cost()
            },
        ],
        invoices: vec![BillingInvoice {
            id: "inv-1".into(),
            period_id: "per-1".into(),
            kind: "main".into(),
            status: "open".into(),
            total_satang: 22400,
            line_count: 2,
            stripe_id: Some("in_1".into()),
            has_hosted_url: true,
            has_pdf_url: false,
            due_at: Some(1734000000000),
            payment_state: None,
            created_at: 1732000000000,
            original_invoice_id: None,
        }],
        audit: vec![BillingAudit {
            id: "au-1".into(),
            actor: "admin-1".into(),
            action: "cost".into(),
            reason: "Recorded November hosting".into(),
            created_at: 1731000000000,
        }],
        jobs: vec![BillingJob {
            id: "job-1".into(),
            state: "idle".into(),
            last_error: None,
        }],
        legacy: None,
        can_manage: true,
    }
}

#[test]
fn http_get_billing_workspace_reads_all_lists() {
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let port = http(rec.clone());
    let page = run(port.get_billing_workspace()).expect("billing workspace read");
    assert_eq!(page, sample_billing_workspace());
    assert_eq!(page.account_version(), Some(7));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    );
}

#[test]
fn http_billing_workspace_non_admin_contexts_cannot_manage() {
    for context in [
        r#"{"userId":"aud-1","holdingId":"h001","platform":true,"role":"platform_auditor","assignmentId":"asg-2","expiresAt":null}"#,
        r#"{"userId":"own-1","holdingId":"h001","platform":false,"role":"holding_owner","assignmentId":"asg-3","expiresAt":null}"#,
    ] {
        let rec = Rec::new(200, &billing_workspace_body(context));
        let port = http(rec);
        let page = run(port.get_billing_workspace()).expect("billing read for non-admin role");
        assert!(!page.can_manage);
        assert_eq!(page.costs.len(), 2);
    }
}

#[test]
fn http_billing_workspace_empty_lists_are_ready() {
    let body = r#"{"data":{"sandbox":true,"now":1733000000000,"account":null,"enrollment":null,"plans":[],"periods":[],"costs":[],"invoices":[],"audit":[],"jobs":[],"legacy":null},"context":{"userId":"admin-1","holdingId":"h001","platform":true,"role":"platform_admin","assignmentId":"asg-1","expiresAt":null}}"#;
    let rec = Rec::new(200, body);
    let port = http(rec);
    let page = run(port.get_billing_workspace()).expect("empty billing workspace is ready");
    assert!(page.account.is_none());
    assert!(page.periods.is_empty());
    assert!(page.costs.is_empty());
    assert!(page.invoices.is_empty());
    assert!(page.can_manage);
    assert_eq!(page.account_version(), None);
}

#[test]
fn http_billing_workspace_rejects_bad_shapes_without_fabricating_rows() {
    let good = billing_workspace_body(BILLING_ADMIN_CONTEXT);
    let mut cases: Vec<String> = Vec::new();
    cases.push(good.replace("\"sandbox\":true", "\"sandbox\":false"));
    cases.push(good.replace("\"category\":\"hosting\"", "\"category\":\"other\""));
    cases.push(good.replace("\"amount_satang\":12500", "\"amount_satang\":-12500"));
    cases.push(good.replace("\"period_id\":\"per-1\",\"category\":\"hosting\"", "\"period_id\":\"per-9\",\"category\":\"hosting\""));
    cases.push(good.replace("\"lines_json\":\"[{\\\"label\\\":\\\"support\\\"},{\\\"label\\\":\\\"hosting\\\"}]\"", "\"lines_json\":\"{}\"" ));
    cases.push(good.replace("\"month\":\"2026-11\"", "\"month\":\"2026-13\""));
    cases.push(good.replace("\"id\":\"bc-1\"", "\"id\":\"bc-2\""));
    cases.push(billing_workspace_body("{}"));
    for body in cases {
        let rec = Rec::new(200, &body);
        let port = http(rec.clone());
        let err = run(port.get_billing_workspace()).expect_err("malformed billing workspace must fail");
        assert!(
            matches!(err, AdminError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn http_billing_workspace_errors_are_not_an_empty_workspace() {
    let rec = Rec::new(403, DENIED_BODY);
    let port = http(rec);
    assert_eq!(
        run(port.get_billing_workspace()).expect_err("denied billing read must fail"),
        AdminError::Forbidden
    );
    let rec = Rec::new(401, DENIED_BODY);
    let port = http(rec);
    assert_eq!(
        run(port.get_billing_workspace()).expect_err("unauthorized billing read must fail"),
        AdminError::Unauthorized
    );
    let rec = Rec::new(404, GENERIC_404_BODY);
    let port = http(rec);
    assert_eq!(
        run(port.get_billing_workspace()).expect_err("missing billing workspace must fail"),
        AdminError::NotFound
    );
    let rec = Rec::down("connection refused");
    let port = http(rec);
    assert_eq!(
        run(port.get_billing_workspace()).expect_err("down billing read must fail"),
        AdminError::Unavailable("connection refused".into())
    );
}

#[test]
fn http_get_record_reads_billing_kinds_from_workspace() {
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let port = http(rec.clone());
    let cost = run(port.get_billing_cost("bc-1")).expect("billing cost by id");
    assert_eq!(cost, Some(sample_billing_cost()));
    let statement = run(port.get_billing_statement("inv-1")).expect("billing statement by id");
    assert_eq!(statement.as_ref().map(|row| row.id.as_str()), Some("inv-1"));
    assert_eq!(statement.expect("some statement").line_count, 2);
    let missing = run(port.get_record(RecordKind::BillingCost, "gone")).expect("missing billing cost");
    assert!(missing.is_none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls
        .iter()
        .all(|call| call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/billing"));
}

const BILLING_KEY: &str = "billing-cmd-key-0001";

fn billing_reason() -> &'static str {
    "Recorded the November hosting cost"
}

fn sample_billing_draft() -> BillingCostDraft {
    BillingCostDraft {
        period_id: "per-1".into(),
        cost_id: None,
        category: "hosting".into(),
        amount_satang: 12500,
        service_start: 1730000000000,
        service_end: 1731000000000,
        note: "November hosting".into(),
        simulated: false,
        evidence_id: Some("ev-1".into()),
        original_invoice_id: None,
    }
}

#[test]
fn http_record_billing_cost_posts_and_parses() {
    let rec = Rec::posting(200, r#"{"data":{"ok":true},"context":{}}"#);
    let port = http(rec.clone());
    let change = run(port.record_billing_cost(&sample_billing_draft(), 7, billing_reason(), BILLING_KEY))
        .expect("record billing cost");
    assert!(change.ok);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST {\"amountSatang\":12500"));
    assert!(calls[0].0.contains("\"version\":7"));
    assert!(calls[0].0.contains("\"periodId\":\"per-1\""));
    assert!(calls[0].0.contains("\"costId\":null"));
    assert!(calls[0].0.contains("\"category\":\"hosting\""));
    assert!(calls[0].0.contains("\"amountSatang\":12500"));
    assert!(calls[0].0.contains("\"serviceStart\":1730000000000"));
    assert!(calls[0].0.contains("\"serviceEnd\":1731000000000"));
    assert!(calls[0].0.contains("\"simulated\":false"));
    assert!(calls[0].0.contains("\"evidenceId\":\"ev-1\""));
    assert!(calls[0].0.contains("\"originalInvoiceId\":null"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing/costs/record"
    );
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == BILLING_KEY));
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "content-type" && value == "application/json"));
}

#[test]
fn http_record_billing_cost_replay_posts_identical_body_and_key() {
    let rec = Rec::posting(200, r#"{"data":{"ok":true}}"#);
    let port = http(rec.clone());
    let first = run(port.record_billing_cost(&sample_billing_draft(), 7, billing_reason(), BILLING_KEY))
        .expect("first record");
    let second = run(port.record_billing_cost(&sample_billing_draft(), 7, billing_reason(), BILLING_KEY))
        .expect("record replay");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
}

#[test]
fn http_record_billing_cost_rejects_invalid_drafts_without_posting() {
    let mut drafts: Vec<BillingCostDraft> = Vec::new();
    drafts.push(BillingCostDraft {
        amount_satang: -1,
        ..sample_billing_draft()
    });
    drafts.push(BillingCostDraft {
        category: "adjustment".into(),
        ..sample_billing_draft()
    });
    drafts.push(BillingCostDraft {
        evidence_id: None,
        ..sample_billing_draft()
    });
    drafts.push(BillingCostDraft {
        service_end: 1730000000000,
        ..sample_billing_draft()
    });
    drafts.push(BillingCostDraft {
        category: "other".into(),
        ..sample_billing_draft()
    });
    drafts.push(BillingCostDraft {
        note: "  ".into(),
        ..sample_billing_draft()
    });
    for draft in drafts {
        let rec = Rec::posting(200, r#"{"data":{"ok":true}}"#);
        let port = http(rec.clone());
        let err = run(port.record_billing_cost(&draft, 7, billing_reason(), BILLING_KEY))
            .expect_err("invalid billing draft must fail");
        assert!(matches!(err, AdminError::Invalid(_)), "got {err:?}");
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, r#"{"data":{"ok":true}}"#);
    let port = http(rec.clone());
    let err = run(port.record_billing_cost(&sample_billing_draft(), -1, billing_reason(), BILLING_KEY))
        .expect_err("negative billing version must fail");
    assert!(matches!(err, AdminError::Invalid(_)), "got {err:?}");
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(200, r#"{"data":{"ok":true}}"#);
    let port = http(rec.clone());
    let err = run(port.record_billing_cost(&sample_billing_draft(), 7, "no", BILLING_KEY))
        .expect_err("short billing reason must fail");
    assert!(matches!(err, AdminError::Invalid(_)), "got {err:?}");
    assert!(rec.calls().is_empty());
}

#[test]
fn http_delete_billing_cost_posts_and_parses() {
    let rec = Rec::posting(200, r#"{"data":{"ok":true}}"#);
    let port = http(rec.clone());
    let change = run(port.delete_billing_cost("bc-1", 7, billing_reason(), BILLING_KEY))
        .expect("delete billing cost");
    assert!(change.ok);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST {\"costId\":\"bc-1\""));
    assert!(calls[0].0.contains("\"version\":7"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing/costs/delete"
    );
}

#[test]
fn http_complete_billing_costs_posts_and_parses() {
    let rec = Rec::posting(200, r#"{"data":{"ok":true}}"#);
    let port = http(rec.clone());
    let change = run(port.complete_billing_costs("per-1", true, 7, billing_reason(), BILLING_KEY))
        .expect("complete billing costs");
    assert!(change.ok);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains("\"periodId\":\"per-1\""));
    assert!(calls[0].0.contains("\"complete\":true"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing/costs/complete"
    );
}

#[test]
fn http_billing_commands_reject_bad_receipts() {
    for body in [r#"{"data":{"ok":false}}"#, r#"{"data":{}}"#, r#"{"data":{"ok":true,"extra":1}}"#] {
        let rec = Rec::posting(200, body);
        let port = http(rec);
        let err = run(port.delete_billing_cost("bc-1", 7, billing_reason(), BILLING_KEY))
            .expect_err("bad billing receipt must fail");
        assert!(
            matches!(err, AdminError::Unavailable(_)),
            "expected Unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn billing_money_formats_satang() {
    assert_eq!(billing_money(0), "0.00");
    assert_eq!(billing_money(5), "0.05");
    assert_eq!(billing_money(12500), "125.00");
    assert_eq!(billing_money(-500), "-5.00");
    assert_eq!(billing_money(-1), "-0.01");
    assert_eq!(billing_money(100_000_000), "1000000.00");
}

#[test]
fn billing_notes_match_server_roles() {
    let page = sample_billing_workspace();
    let row = &page.costs[0];
    let issued = &page.costs[1];
    let period = &page.periods[0];
    assert!(billing_record_note(false, true, true).is_some());
    assert!(billing_record_note(true, false, true)
        .is_some_and(|note| note.contains("Enroll this Holding")));
    assert!(billing_record_note(true, true, false)
        .is_some_and(|note| note.contains("Choose a billing period")));
    assert!(billing_record_note(true, true, true).is_none());
    assert!(billing_cost_note(false, row).is_some());
    assert!(billing_cost_note(true, row).is_none());
    assert!(billing_cost_note(true, issued)
        .is_some_and(|note| note.contains("Issued costs cannot be removed")));
    assert!(billing_complete_note(false, period, true).is_some());
    assert!(billing_complete_note(true, period, true).is_none());
    assert!(billing_complete_note(true, period, false)
        .is_some_and(|note| note.contains("not marked complete")));
    let closed = BillingPeriod {
        closed_at: Some(1733000000000),
        ..period.clone()
    };
    assert!(billing_complete_note(true, &closed, true)
        .is_some_and(|note| note.contains("closed")));
}

#[test]
fn billing_record_and_period_ready_rules() {
    assert!(billing_record_ready("hosting", 12500, false, "ev-1", "", "November hosting"));
    assert!(billing_record_ready("adjustment", -500, true, "", "inv-1", "Correction"));
    assert!(!billing_record_ready("hosting", -1, false, "ev-1", "", "Negative"));
    assert!(!billing_record_ready("adjustment", -500, true, "", "", "Correction"));
    assert!(!billing_record_ready("hosting", 100, false, "", "", "No evidence"));
    assert!(!billing_record_ready("other", 100, true, "", "", "Bad category"));
    assert!(!billing_record_ready("hosting", 100, true, "", "", "  "));
    assert!(billing_reason_ready("Recorded the cost"));
    assert!(!billing_reason_ready("no"));
    let period = sample_billing_period();
    assert!(billing_period_ready(&period, 1730000000000, 1731000000000));
    assert!(!billing_period_ready(&period, 1729999999999, 1731000000000));
    assert!(!billing_period_ready(&period, 1730000000000, 1733000000001));
    assert!(!billing_period_ready(&period, 1731000000000, 1731000000000));
}

#[test]
fn billing_keys_are_stable_and_distinct() {
    let draft = sample_billing_draft();
    let key = billing_record_key(&draft, 7, billing_reason());
    assert_eq!(key, billing_record_key(&draft, 7, billing_reason()));
    let other = BillingCostDraft {
        amount_satang: 12600,
        ..draft.clone()
    };
    assert_ne!(key, billing_record_key(&other, 7, billing_reason()));
    assert_ne!(key, billing_record_key(&draft, 8, billing_reason()));
    assert_eq!(
        billing_delete_key("bc-1", 7, billing_reason()),
        billing_delete_key("bc-1", 7, billing_reason())
    );
    assert_ne!(
        billing_delete_key("bc-1", 7, billing_reason()),
        billing_complete_key("per-1", true, 7, billing_reason())
    );
    assert!(billing_complete_key("per-1", true, 7, billing_reason())
        != billing_complete_key("per-1", false, 7, billing_reason()));
}

#[test]
fn billing_rows_map_workspace_lists() {
    let page = sample_billing_workspace();
    let (periods, costs, invoices, audit) = billing_rows(&page);
    assert_eq!(periods.len(), 1);
    assert_eq!(periods[0].title, "2026-11");
    assert_eq!(periods[0].amount, "99.00");
    assert_eq!(billing_period_row(&page.periods[0]).id, "per-1");
    assert_eq!(costs[0].title, "hosting");
    assert_eq!(costs[0].amount, "125.00");
    assert_eq!(billing_cost_row(&page.costs[1]).amount, "-5.00");
    assert_eq!(invoices[0].title, "main");
    assert_eq!(invoices[0].amount, "224.00");
    assert_eq!(billing_invoice_row(&page.invoices[0]).id, "inv-1");
    assert_eq!(audit[0].title, "cost");
}

#[test]
fn mock_billing_port_fails_closed() {
    assert_eq!(
        run(Mock.get_billing_workspace()).expect_err("mock billing workspace must fail closed"),
        AdminError::Unavailable("billing workspace read is not available in this workspace.".into())
    );
    assert_eq!(
        run(Mock.record_billing_cost(&sample_billing_draft(), 7, billing_reason(), BILLING_KEY))
            .expect_err("mock billing record must fail closed"),
        AdminError::Unavailable("billing cost record is not available in this workspace.".into())
    );
    assert_eq!(
        run(Mock.delete_billing_cost("bc-1", 7, billing_reason(), BILLING_KEY))
            .expect_err("mock billing delete must fail closed"),
        AdminError::Unavailable("billing cost delete is not available in this workspace.".into())
    );
    assert_eq!(
        run(Mock.complete_billing_costs("per-1", true, 7, billing_reason(), BILLING_KEY))
            .expect_err("mock billing complete must fail closed"),
        AdminError::Unavailable(
            "billing cost review complete is not available in this workspace.".into()
        )
    );
}

#[test]
fn workspaces_reject_company_mismatch_and_mixed_rows() {
    let evidence_err =
        AdminError::Unavailable("company mismatch in agent evidence workspace".into());
    let mixed_session = ws_session("s-1").replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    let mixed = ws_body(1730002000000, &[ws_invocation("ai-1")], &[mixed_session]);
    let port = http(Rec::new(200, &mixed));
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("mixed evidence companies must fail"),
        evidence_err.clone()
    );
    let foreign = ws_body(
        1730002000000,
        &[ws_invocation("ai-1").replace(r#""company_id":"co1""#, r#""company_id":"co2""#)],
        &[ws_session("s-1").replace(r#""company_id":"co1""#, r#""company_id":"co2""#)],
    );
    let port = http(Rec::new(200, &foreign)).with_context(ctx());
    assert_eq!(
        run(port.get_evidence_workspace()).expect_err("foreign evidence company must fail"),
        evidence_err
    );
    let governance_err =
        AdminError::Unavailable("company mismatch in agent governance workspace".into());
    let mixed_pool = POOL_JSON.replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    let mixed = gov_body_with_agents(
        &[AGENT_JSON],
        &[mixed_pool.as_str()],
        &[ASSIGNMENT_JSON],
        &[VERSION_JSON],
    );
    let port = http(Rec::new(200, &mixed));
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("mixed governance companies must fail"),
        governance_err.clone()
    );
    let foreign = gov_body_with_agents(&[AGENT_JSON], &[POOL_JSON], &[ASSIGNMENT_JSON], &[VERSION_JSON])
        .replace("co1", "co2");
    let port = http(Rec::new(200, &foreign)).with_context(ctx());
    assert_eq!(
        run(port.get_governance_workspace()).expect_err("foreign governance company must fail"),
        governance_err
    );
    let iam_err = AdminError::Unavailable("company mismatch in iam assignment workspace".into());
    let mixed_role =
        iam_workspace_body().replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
    let port = http(Rec::new(200, &mixed_role));
    assert_eq!(
        run(port.get_iam_workspace()).expect_err("mixed iam companies must fail"),
        iam_err.clone()
    );
    let foreign = iam_workspace_body().replace("co1", "co2");
    let port = http(Rec::new(200, &foreign)).with_context(ctx());
    assert_eq!(
        run(port.get_iam_workspace()).expect_err("foreign iam company must fail"),
        iam_err
    );
    let brand_err = AdminError::Unavailable("company mismatch in brand identity workspace".into());
    let mixed_draft =
        brand_draft_text("bd-1", "draft", 2, 3, "u2", "u3", "Acme New")
            .replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    let mixed = brand_workspace_body(&[mixed_draft], &[], "null");
    let port = http(Rec::new(200, &mixed));
    assert_eq!(
        run(port.get_brand_workspace()).expect_err("mixed brand companies must fail"),
        brand_err.clone()
    );
    let foreign = brand_body().replace("co1", "co2");
    let port = http(Rec::new(200, &foreign)).with_context(ctx());
    assert_eq!(
        run(port.get_brand_workspace()).expect_err("foreign brand company must fail"),
        brand_err
    );
}
