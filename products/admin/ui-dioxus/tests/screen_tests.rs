use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;

use erpx_admin_product_ui::port::{
    AUTOMATION_CROSS_COMPANY_MANAGE, AUTOMATION_MANAGE_MODULE, Access, AccountInvitation,
    AdminError, AdminPort, Agent, AgentAction, AgentChange,
    AgentVersion, Assignment, AssignmentChange, BillingAccount, BillingAudit, BillingCost,
    BillingCostDraft,
    BillingEnrollment, BillingInvoice, BillingJob, BillingLine, BillingPeriod, BillingPlan,
    BillingWorkspace,
    BrandActive, BrandCategory, BrandDraft, BrandEvent, BrandIdentity, BrandLock, BrandMedia,
    BrandVersion, BrandWorkspace, CompanySection, EvidenceWorkspace, ExecutiveUsage, Fut,
    GovernanceWorkspace, HttpAdminPort,
    IamAssignment, IamChange, IamGroup, IamReviewDecision, IamReviewDraft, IamReviewReceipt,
    IamRole,
    IamRoleDraft, IamRoleSaveReceipt, IamUserAction, IamUserChange, IamWorkspace, Invocation,
    InviteDraft, InviteReceipt, InvitationReceipt, KINDS, PlatformProvisionRow, Pool, PoolAction,
    PoolChange, PreviewEmployee, ProvisioningChange, ProvisioningDraft, ProvisioningPreview,
    ReadinessEvidenceEntry, ReadinessEvidenceFile, ReadinessGate, ReadinessInputs,
    ReadinessRelease, ReadinessReviewDraft, ReadinessReviewState, ReadinessRevokeDraft,
    ReadinessScope, ReadinessSubmitDraft, ReadinessWorkspace,
    RecordDetail, RecordKind, Session, SessionAction, SessionChange, TechnologyApplication,
    company_record, iam_group_record, iam_record,
    TechnologyOperation, TechnologyWorkspace, VersionAction,
    VersionChange,
};
use erpx_admin_product_ui::screens::{
    AdminEntry, AdminSection, AssignmentRecordSection, BillingCostRecord,
    BillingLineRecordSection, BillingSourceRecordSection, BillingStatementRecordSection,
    BrandDraftRecordSection, BrandVersionRecordSection,
    IamGroupRecordSection, InvocationRecordSection,
    PoolRecordSection, SessionRecord, TechnologyWorkspaceScreen,
    VersionRecordSection,
    agent_action_key,
    agent_action_note,
    agent_create_key,
    agent_create_ready, agent_row,
    assignment_action_key, assignment_action_note, billing_complete_key, billing_complete_note,
    billing_cost_note, billing_cost_row, billing_delete_key, billing_invoice_row, billing_money,
    billing_period_ready, billing_period_row, billing_reason_ready, billing_record_key,
    billing_record_note, billing_record_ready, billing_rows, brand_cancel_key, brand_cancel_note,
    brand_draft_row, brand_event_row, brand_identity_ready, brand_lock_key, brand_lock_note,
    brand_lock_row, brand_media_row, brand_publish_key, brand_publish_note, brand_reason_ready,
    brand_rollback_key, brand_rollback_note, brand_save_key, brand_save_note, brand_version_row,
    error_line, evidence_detail, governance_rows, iam_assignment_row, iam_reason_ready,
    iam_revoke_key,
    iam_revoke_note, iam_review_key, iam_review_line, iam_review_note, iam_review_ready,
    iam_role_list, iam_role_row, iam_role_save_draft, iam_role_save_key, iam_role_save_line,
    iam_role_save_note, iam_role_save_ready, iam_rows, iam_user_change_line,
    iam_user_id_ready,
    invite_draft, invite_key, invite_line, invite_ready, invitation_change_line,
    invitation_manage_note, invitation_note, invitation_retry_key, invitation_retry_note,
    invitation_revoke_key, invitation_revoke_note, invitation_row, invitation_rows,
    approvals_link_rows, approvals_read_note, automation_boundary_rows, automation_manage_note,
    iam_user_note, iam_user_restore_key,
    iam_user_rows, iam_user_sessions_key,
    iam_user_suspend_key, iam_user_version, invocation_row, ops_provision_rows, pool_action_key,
    pool_action_note, pool_create_key, pool_create_note, pool_create_ready, pool_members, pool_row,
    replay_held,
    readiness_review_key, readiness_review_note, readiness_revoke_key, readiness_revoke_note,
    readiness_submit_key, readiness_submit_note,
    retryable, section_detail, session_action_key, session_action_note, session_reason_ready,
    session_row,
    tech_apply_key, tech_application_row, tech_draft, tech_draft_ready, tech_employee_row,
    tech_id_list, tech_operation_row, tech_preview_key, tech_provision_note, tech_reason_ready,
    tech_retry_key, tech_retry_note, tech_workspace_rows, version_action_key,
    version_action_note, workspace_rows,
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

#[derive(Clone)]
struct Routed {
    log: Arc<Mutex<Vec<Call>>>,
    route: Arc<dyn Fn(&str) -> (u16, String) + Send + Sync>,
}

impl Routed {
    fn new(route: impl Fn(&str) -> (u16, String) + Send + Sync + 'static) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            route: Arc::new(route),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Routed {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        let (status, body) = (self.route)(url);
        Ok(TransportResponse { status, body })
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

fn http_routed(transport: Routed) -> HttpAdminPort<Routed> {
    HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
}

#[derive(Clone)]
struct SeqPost {
    log: Arc<Mutex<Vec<Call>>>,
    replies: Arc<Mutex<std::collections::VecDeque<Result<(u16, String), String>>>>,
}

impl SeqPost {
    fn new(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for SeqPost {
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        Err("get is not used by sequenced posts".to_owned())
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
        match self
            .replies
            .lock()
            .expect("replies lock")
            .pop_front()
            .expect("sequenced post reply")
        {
            Ok((status, reply)) => Ok(TransportResponse {
                status,
                body: reply,
            }),
            Err(message) => Err(message),
        }
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by sequenced posts".to_owned())
    }
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn ctx_admin() -> Context {
    Context::new("co1", "asg-admin", 7, 3, Some("bkk".to_owned()), None).expect("context")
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
fn http_evidence_record_rejects_foreign_company_response() {
    let mismatch =
        AdminError::Unavailable("company mismatch in Agent evidence response".into());
    let foreign_invocation =
        INVOCATION_BODY.replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    assert_ne!(foreign_invocation, INVOCATION_BODY);
    let rec = Rec::new(200, &foreign_invocation);
    let port = http(rec.clone()).with_context(ctx());
    assert_eq!(
        run(port.get_invocation("ai-1")).expect_err("foreign invocation must fail"),
        mismatch
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/ai-1"
    );
    let foreign_session = SESSION_BODY.replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    assert_ne!(foreign_session, SESSION_BODY);
    let port = http(Rec::new(200, &foreign_session)).with_context(ctx());
    assert_eq!(
        run(port.get_session("s-1")).expect_err("foreign session must fail"),
        mismatch
    );
    let port = http(Rec::new(200, INVOCATION_BODY)).with_context(ctx());
    assert_eq!(
        run(port.get_record(RecordKind::AgentInvocation, "ai-1")).expect("local invocation"),
        Some(RecordDetail::Invocation(sample_invocation()))
    );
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
            || kind == RecordKind::IamGroup
            || kind == RecordKind::PlatformProvision
            || kind == RecordKind::Person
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
    let err = run(port.get_record(RecordKind::Person, "any-1"))
        .expect_err("person kind must dispatch");
    assert_eq!(
        err,
        AdminError::Invalid("Company context is required for technology organization.".into())
    );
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
fn http_context_user_stamp_reaches_invocation_get_and_session_post_once() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn company_header(headers: &[(String, String)]) -> Option<&str> {
        headers
            .iter()
            .find(|(name, _)| name == "x-erpx-context-company")
            .map(|(_, value)| value.as_str())
    }
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    let _ = run(port.get_invocation("ai-1")).expect("invocation read");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
    assert_eq!(company_header(&calls[0].2), Some("co1"));
    let rec = Rec::posting(200, CHANGE_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    let _ = run(port.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        "legal review",
        "session-key-1",
    ))
    .expect("session change");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
    assert_eq!(company_header(&calls[0].2), Some("co1"));
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    let _ = run(port.get_invocation("ai-1")).expect("invocation read");
    let calls = rec.calls();
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
}

#[test]
fn http_stale_mixed_case_context_user_never_transmitted_without_valid_replacement() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn captured() -> Vec<(String, String)> {
        vec![
            ("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ]
    }
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        captured(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("bad\u{0001}user");
    let _ = run(port.get_invocation("ai-1")).expect("invocation read");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    let rec = Rec::new(200, SESSION_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        captured(),
        rec.clone(),
    )
    .with_context(ctx());
    let _ = run(port.get_session("s-1")).expect("session read");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    let rec = Rec::posting(200, CHANGE_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        captured(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    let _ = run(port.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        "legal review",
        "session-key-1",
    ))
    .expect("session change");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    const EXEC_BODY: &str = r#"{"companyId":"co1","month":"2026-06","generationJobs":9}"#;
    let rec = Rec::new(200, EXEC_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        captured(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("bad\u{0001}user");
    let _ = run(port.get_executive_usage("2026-06")).expect("usage read");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        captured(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    let _ = run(port.get_invocation("ai-1")).expect("invocation read");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
}

#[test]
fn http_context_user_sequential_invalid_replacement_clears_prior_actor() {
    fn vals<'a>(headers: &'a [(String, String)]) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn base(rec: Rec) -> HttpAdminPort<Rec> {
        HttpAdminPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("X-ErPx-CoNtExT-UsEr".to_owned(), "actor-stale".to_owned())],
            rec,
        )
        .with_context(ctx())
    }
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = base(rec.clone())
        .with_context_user("actor-a")
        .with_context_user("bad\u{0001}user");
    let _ = run(port.get_invocation("ai-1")).expect("invocation read");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(vals(&calls[0].2), Vec::<&str>::new());
    let rec = Rec::posting(200, CHANGE_BODY);
    let port = base(rec.clone())
        .with_context_user("actor-a")
        .with_context_user("bad\u{0001}user");
    let _ = run(port.change_session(
        "s-1",
        SessionAction::Hold,
        3,
        "legal review",
        "session-key-1",
    ))
    .expect("session change");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(vals(&calls[0].2), Vec::<&str>::new());
    let rec = Rec::new(200, INVOCATION_BODY);
    let port = base(rec.clone())
        .with_context_user("actor-a")
        .with_context_user("bad\u{0001}user")
        .with_context_user("actor-c");
    let _ = run(port.get_invocation("ai-1")).expect("invocation read");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(vals(&calls[0].2), vec!["actor-c"]);
}

#[test]
fn http_executive_usage_propagates_selected_window_and_rejects_cross_company() {
    fn header_values<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(seen, _)| seen == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }
    const BODY: &str = r#"{"companyId":"co1","month":"2026-06","generationJobs":9}"#;
    let rec = Rec::new(200, BODY);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-workspace-branch".to_owned(), "stale".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    assert_eq!(
        run(port.get_executive_usage("2026-06")).expect("usage read"),
        ExecutiveUsage {
            company_id: "co1".into(),
            month: "2026-06".into(),
            generation_jobs: 9,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/platform/usage/executive?month=2026-06"
    );
    assert_eq!(
        header_values(&calls[0].2, "x-erpx-context-company"),
        vec!["co1"]
    );
    assert_eq!(
        header_values(&calls[0].2, "x-erpx-workspace-branch"),
        vec!["bkk"]
    );
    assert_eq!(
        header_values(&calls[0].2, "x-erpx-context-assignment"),
        vec!["asg1"]
    );
    assert_eq!(header_values(&calls[0].2, "x-erpx-context-user"), vec!["u-1"]);
    let foreign = BODY.replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
    assert_ne!(foreign, BODY);
    let port = http(Rec::new(200, &foreign)).with_context(ctx());
    assert_eq!(
        run(port.get_executive_usage("2026-06"))
            .expect_err("cross-company usage must fail"),
        AdminError::Unavailable("executive usage company mismatch".into())
    );
    let wrong_month = BODY.replace(r#""month":"2026-06""#, r#""month":"2026-05""#);
    assert_ne!(wrong_month, BODY);
    let port = http(Rec::new(200, &wrong_month)).with_context(ctx());
    assert_eq!(
        run(port.get_executive_usage("2026-06"))
            .expect_err("wrong month window must fail"),
        AdminError::Unavailable("executive usage month mismatch".into())
    );
    let port = http(Rec::new(403, DENIED_BODY)).with_context(ctx());
    assert_eq!(
        run(port.get_executive_usage("2026-06")).expect_err("denied usage must fail"),
        AdminError::Forbidden
    );
    let rec = Rec::new(200, BODY);
    let port = http(rec.clone()).with_context(ctx());
    for bad in ["", "2026-13", "2026-1", "0000-01"] {
        assert_eq!(
            run(port.get_executive_usage(bad)).expect_err("invalid month window must fail"),
            AdminError::Invalid("Use a UTC month as YYYY-MM.".into())
        );
    }
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, BODY);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_executive_usage("2026-06"))
            .expect_err("missing company window must fail"),
        AdminError::Invalid("Company context is required for executive usage.".into())
    );
    assert!(rec.calls().is_empty());
    assert_eq!(
        run(Mock.get_executive_usage("2026-06")).expect_err("mock usage must fail closed"),
        AdminError::Unavailable("executive usage is not available in this workspace.".into())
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
fn http_evidence_workspace_allows_context_company_and_rejects_foreign_company() {
    let body = ws_body(
        1730002000000,
        &[ws_invocation("ai-1")],
        &[ws_session("s-1")],
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone()).with_context(ctx());
    assert_eq!(
        run(port.get_evidence_workspace()).expect("local workspace"),
        sample_workspace()
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence"
    );
    let foreign = ws_body(
        1730002000000,
        &[ws_invocation("ai-1").replace(r#""company_id":"co1""#, r#""company_id":"co2""#)],
        &[ws_session("s-1").replace(r#""company_id":"co1""#, r#""company_id":"co2""#)],
    );
    assert_ne!(foreign, body);
    let rec = Rec::new(200, &foreign);
    let port = http(rec.clone()).with_context(ctx());
    assert_eq!(
        run(port.get_evidence_workspace())
            .expect_err("foreign workspace must fail"),
        AdminError::Unavailable("company mismatch in agent evidence workspace".into())
    );
    assert_eq!(rec.calls().len(), 1);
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
        directory_apply: true,
        directory_manage: true,
        iam_roles_manage: true,
        iam_review: true,
        iam_self: false,
        manage_erpx_access: false,
        automation_cross_company_manage: false,
        modules: Vec::new(),
        scope_kind: None,
        deployment_edition: None,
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
        directory_apply: false,
        directory_manage: false,
        iam_roles_manage: false,
        iam_review: false,
        iam_self: false,
        manage_erpx_access: false,
        automation_cross_company_manage: false,
        modules: Vec::new(),
        scope_kind: None,
        deployment_edition: None,
        role: Some("it_admin".to_owned()),
    };
    let ai_only = Access {
        ai_read: true,
        iam_read: false,
        ai_manage: true,
        iam_manage: false,
        directory_apply: false,
        directory_manage: false,
        iam_roles_manage: false,
        iam_review: false,
        iam_self: false,
        manage_erpx_access: false,
        automation_cross_company_manage: false,
        modules: Vec::new(),
        scope_kind: None,
        deployment_edition: None,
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
            directory_apply: false,
            directory_manage: false,
            iam_roles_manage: false,
            iam_review: false,
            iam_self: false,
            manage_erpx_access: false,
            automation_cross_company_manage: false,
            modules: Vec::new(),
            scope_kind: None,
            deployment_edition: None,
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
            directory_apply: false,
            directory_manage: false,
            iam_roles_manage: false,
            iam_review: false,
            iam_self: false,
            manage_erpx_access: false,
            automation_cross_company_manage: false,
            modules: Vec::new(),
            scope_kind: None,
            deployment_edition: None,
            role: Some("viewer".to_owned()),
        }
    );
}

#[test]
fn http_access_captures_automation_permission_module_and_scope() {
    let body = SESSION_BODY.replace(
        r#""context":{}"#,
        r#""context":{"permissions":["automation.cross_company.manage"],"modules":["identity_access","finance.read"],"assignmentScopeKind":"holding","edition":"enterprise","role":"holding_owner"}"#,
    );
    assert_ne!(body, SESSION_BODY);
    let port = http(Rec::new(200, &body));
    let _ = run(port.get_session("s-1")).expect("session read");
    let access = run(port.access()).expect("access");
    assert!(access.automation_cross_company_manage);
    assert!(access.can_automation_cross_company_manage());
    assert_eq!(access.scope_kind.as_deref(), Some("holding"));
    assert_eq!(access.deployment_edition.as_deref(), Some("enterprise"));
    let community_body = SESSION_BODY.replace(
        r#""context":{}"#,
        r#""context":{"permissions":["finance.write"],"modules":["identity_access"],"assignmentScopeKind":"branch","role":"it_admin"}"#,
    );
    let port = http(Rec::new(200, &community_body));
    let _ = run(port.get_session("s-1")).expect("session read");
    let access = run(port.access()).expect("access");
    assert!(!access.automation_cross_company_manage);
    assert!(!access.can_automation_cross_company_manage());
    assert_eq!(access.scope_kind.as_deref(), Some("branch"));
    let bogus_scope = SESSION_BODY.replace(
        r#""context":{}"#,
        r#""context":{"permissions":["automation.cross_company.manage"],"modules":["identity_access"],"assignmentScopeKind":"planet","role":"holding_owner"}"#,
    );
    let port = http(Rec::new(200, &bogus_scope));
    let _ = run(port.get_session("s-1")).expect("session read");
    let access = run(port.access()).expect("access");
    assert!(access.can_automation_cross_company_manage());
    assert_eq!(access.scope_kind, None);
    assert_eq!(
        AUTOMATION_CROSS_COMPANY_MANAGE,
        "automation.cross_company.manage"
    );
    assert_eq!(AUTOMATION_MANAGE_MODULE, "identity_access");
}

#[test]
fn automation_boundary_requires_permission_and_module() {
    let granted = Access {
        automation_cross_company_manage: true,
        modules: vec!["identity_access".to_owned()],
        scope_kind: Some("holding".to_owned()),
        deployment_edition: Some("enterprise".to_owned()),
        ..Access::none()
    };
    assert_eq!(automation_manage_note(&granted), None);
    let permission_only = Access {
        automation_cross_company_manage: true,
        ..Access::none()
    };
    let note = automation_manage_note(&permission_only).expect("module boundary must deny");
    assert!(note.contains(AUTOMATION_MANAGE_MODULE), "{note}");
    let module_only = Access {
        modules: vec!["identity_access".to_owned()],
        ..Access::none()
    };
    let note = automation_manage_note(&module_only).expect("permission boundary must deny");
    assert!(note.contains(AUTOMATION_CROSS_COMPANY_MANAGE), "{note}");
    assert!(automation_manage_note(&Access::none()).is_some());
    let rows = automation_boundary_rows(&granted);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].id, AUTOMATION_CROSS_COMPANY_MANAGE);
    assert_eq!(rows[0].amount, "Effective");
    assert_eq!(rows[1].amount, "Available");
    assert_eq!(rows[2].sub, "holding");
    assert_eq!(rows[3].sub, "enterprise");
    assert_eq!(rows[3].amount, "Enterprise");
    let rows = automation_boundary_rows(&Access::none());
    assert_eq!(rows[0].amount, "Not effective");
    assert_eq!(rows[1].amount, "Unavailable");
    assert_eq!(rows[2].sub, "Not reported");
    assert_eq!(rows[3].sub, "Not reported");
    assert_eq!(rows[3].amount, "");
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
                    directory_apply: false,
                    directory_manage: false,
                    iam_roles_manage: false,
                    iam_review: false,
                    iam_self: false,
                    manage_erpx_access: false,
                    automation_cross_company_manage: false,
                    modules: Vec::new(),
                    scope_kind: None,
                    deployment_edition: None,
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

const POOL_CREATE_BODY: &str = r#"{"data":{"id":"pool-9","status":"active","version":1},"context":{}}"#;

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
fn http_pool_record_rejects_foreign_company_response() {
    let mismatch =
        AdminError::Unavailable("company mismatch in agent governance workspace".into());
    let foreign_pool = POOL_JSON.replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    assert_ne!(foreign_pool, POOL_JSON);
    let body = gov_body(&[foreign_pool.as_str()], &[], &[]);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone()).with_context(ctx());
    assert_eq!(
        run(port.get_pool("pool-1")).expect_err("foreign pool must fail"),
        mismatch
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let port = http(Rec::new(200, &body)).with_context(ctx());
    assert_eq!(
        run(port.get_record(RecordKind::AgentPool, "pool-1"))
            .expect_err("foreign pool record must fail"),
        mismatch
    );
    let body = gov_body(&[POOL_JSON], &[], &[]);
    let port = http(Rec::new(200, &body)).with_context(ctx());
    assert_eq!(
        run(port.get_record(RecordKind::AgentPool, "pool-1")).expect("local pool"),
        Some(RecordDetail::Pool(sample_pool()))
    );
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
    let err = run(Mock.create_pool(
        "Support agents",
        &["u1".to_owned(), "u2".to_owned()],
        "pool-key-1",
    ))
    .expect_err("mock pool create must fail closed");
    assert_eq!(
        err,
        AdminError::Unavailable("pool create is not available in this workspace.".into())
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
fn http_create_pool_posts_entity_pool_and_parses_active() {
    let rec = Rec::posting(200, POOL_CREATE_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let members = vec!["  u1  ".to_owned(), "u2".to_owned()];
    let got = run(port.create_pool("  Support agents  ", &members, "pool-key-1"))
        .expect("pool create");
    assert_eq!(
        got,
        PoolChange {
            id: "pool-9".into(),
            status: "active".into(),
            version: 1,
        }
    );
    let got_again =
        run(port.create_pool("Support agents", &["u1".to_owned(), "u2".to_owned()], "pool-key-1"))
            .expect("pool create replay");
    assert_eq!(got_again, got);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""entity":"pool""#), "{sent}");
    assert!(sent.contains(r#""name":"Support agents""#), "{sent}");
    assert!(sent.contains(r#""userIds":["u1","u2"]"#), "{sent}");
    assert!(!sent.contains(r#""id":""#), "{sent}");
    assert!(!sent.contains("expectedVersion"), "{sent}");
    assert!(
        calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == "pool-key-1")
    );
    assert!(
        calls[0]
            .2
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "co1")
    );
}

#[test]
fn http_create_pool_validation_and_mismatches_fail_closed() {
    let one = vec!["u1".to_owned()];
    let many: Vec<String> = (1..=101).map(|n| format!("u{n}")).collect();
    let long_name = "n".repeat(121);
    let cases: Vec<(&str, Vec<String>, &str, AdminError)> = vec![
        (
            "x",
            one.clone(),
            "pool-key-1",
            AdminError::Invalid("Use an Agent pool name of 2 to 120 characters.".into()),
        ),
        (
            &long_name,
            one.clone(),
            "pool-key-1",
            AdminError::Invalid("Use an Agent pool name of 2 to 120 characters.".into()),
        ),
        (
            "Support agents",
            Vec::new(),
            "pool-key-1",
            AdminError::Invalid("Choose 1 to 100 eligible pool members.".into()),
        ),
        (
            "Support agents",
            many,
            "pool-key-1",
            AdminError::Invalid("Choose 1 to 100 eligible pool members.".into()),
        ),
        (
            "Support agents",
            vec!["u1".to_owned(), " u1 ".to_owned()],
            "pool-key-1",
            AdminError::Invalid("Choose an eligible pool member.".into()),
        ),
        (
            "Support agents",
            vec!["  ".to_owned()],
            "pool-key-1",
            AdminError::Invalid("Choose an eligible pool member.".into()),
        ),
        (
            "Support agents",
            vec!["x".repeat(201)],
            "pool-key-1",
            AdminError::Invalid("Choose an eligible pool member.".into()),
        ),
        (
            "Support agents",
            one.clone(),
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (name, members, key, want) in cases {
        let rec = Rec::posting(200, POOL_CREATE_BODY);
        let port = http(rec.clone());
        let err = run(port.create_pool(name, &members, key)).expect_err("invalid create must fail");
        assert_eq!(err, want);
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, POOL_CREATE_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.create_pool("Support agents", &one, "pool-key-1"))
            .expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(port.create_pool("Support agents", &one, "pool-key-1")).expect_err("denied must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::posting(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Pool name is taken."}}"#,
    ));
    assert_eq!(
        run(port.create_pool("Support agents", &one, "pool-key-1")).expect_err("conflict must fail"),
        AdminError::Conflict("Pool name is taken.".into())
    );
    for (body, want) in [
        (
            r#"{"data":{"id":"pool-9","status":"draft","version":1}}"#,
            AdminError::Unavailable("pool change status mismatch".into()),
        ),
        (
            r#"{"data":{"id":"pool-9","status":"active","version":2}}"#,
            AdminError::Unavailable("pool change version mismatch".into()),
        ),
        (
            r#"{"data":{"status":"active","version":1}}"#,
            AdminError::Unavailable("malformed pool change row".into()),
        ),
    ] {
        let port = http(Rec::posting(200, body));
        assert_eq!(
            run(port.create_pool("Support agents", &one, "pool-key-1"))
                .expect_err("mismatch must fail"),
            want
        );
    }
}

#[test]
fn pool_create_ready_key_and_note() {
    assert!(pool_create_ready("Support agents", "u1, u2"));
    assert!(pool_create_ready("  Support agents  ", "  u1  "));
    assert!(!pool_create_ready("x", "u1"));
    assert!(!pool_create_ready("Support agents", ""));
    assert!(!pool_create_ready("Support agents", "u1,u1"));
    assert!(pool_create_ready(&"n".repeat(120), "u1"));
    assert!(!pool_create_ready(&"n".repeat(121), "u1"));
    assert!(pool_create_ready("😀", "u1"));
    let members = vec!["u1".to_owned(), "u2".to_owned()];
    let key = pool_create_key("Support agents", &members);
    assert_eq!(key.len(), 72);
    assert!(erpx_client::wire::valid_command_key(&key));
    assert_eq!(key, pool_create_key("  Support agents  ", &members));
    assert_ne!(
        key,
        pool_create_key("Support agents", &["u1".to_owned()])
    );
    assert_ne!(
        key,
        pool_create_key("Other agents", &members)
    );
    assert_eq!(pool_create_note(&manage_access()), None);
    assert_eq!(
        pool_create_note(&Access::none()),
        Some(
            "Your role can view agent pools but cannot create them. Pool creation needs the ai.manage permission."
                .to_owned()
        )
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
        "{{\"data\":{{\"assignments\":[{IAM_ASSIGNMENT_ROW},{IAM_REVOKED_ROW}],\"roles\":[{IAM_ROLE_ROW}],\"companyId\":\"co1\",\"groups\":[{{\"connection_id\":\"conn-1\",\"external_id\":\"ext-9\",\"name\":\"Operations\"}}],\"evaluatedAt\":1730002000000,\"currentAssignmentId\":\"asg-admin\",\"currentUserId\":\"admin-1\",\"scopeKind\":\"holding\",\"scopeNodeId\":null}},\"context\":{{\"permissions\":[\"iam.read\",\"iam.manage\",\"iam.roles.manage\",\"iam.review\"],\"role\":\"it_admin\"}}}}"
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

fn sample_iam_group() -> IamGroup {
    IamGroup {
        id: "conn-1:ext-9".into(),
        connection_id: "conn-1".into(),
        external_id: "ext-9".into(),
        name: "Operations".into(),
        company_id: "co1".into(),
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
        groups: vec![sample_iam_group()],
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
    let port = http(rec.clone())
        .with_context(ctx_admin())
        .with_context_user("admin-1");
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
            directory_apply: false,
            directory_manage: false,
            iam_roles_manage: true,
            iam_review: true,
            iam_self: false,
            manage_erpx_access: false,
            automation_cross_company_manage: false,
            modules: Vec::new(),
            scope_kind: None,
            deployment_edition: None,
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
    let rec = Rec::new(200, &body);
    let port = http(rec)
        .with_context(ctx_admin())
        .with_context_user("admin-1");
    assert_eq!(
        run(port.get_iam_group("conn-1:ext-9")).expect("iam group read"),
        Some(sample_iam_group())
    );
    assert_eq!(
        run(port.get_record(RecordKind::IamGroup, "conn-1:ext-9")).expect("group record read"),
        Some(RecordDetail::IamGroup(sample_iam_group()))
    );
    assert_eq!(
        run(port.get_iam_group("conn-1:gone")).expect("missing group"),
        None
    );
}

#[test]
fn http_iam_assignment_record_rejects_foreign_company() {
    let mismatch = AdminError::Unavailable("company mismatch in iam assignment workspace".into());
    let body = iam_workspace_body();
    let rec = Rec::new(200, &body);
    let port = http(rec.clone())
        .with_context(ctx_admin())
        .with_context_user("admin-1");
    assert_eq!(
        run(port.get_iam_assignment("iam-asg-1")).expect("local iam assignment"),
        Some(sample_iam_assignment())
    );
    assert_eq!(
        run(port.get_iam_assignment("iam-missing")).expect("missing iam assignment"),
        None
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| {
        call.0 == "GET"
            && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    }));
    let foreign_row = IAM_ASSIGNMENT_ROW.replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    assert_ne!(foreign_row, IAM_ASSIGNMENT_ROW);
    let foreign = body.replace(IAM_ASSIGNMENT_ROW, &foreign_row);
    assert_ne!(foreign, body);
    let rec = Rec::new(200, &foreign);
    let port = http(rec.clone())
        .with_context(ctx_admin())
        .with_context_user("admin-1");
    assert_eq!(
        run(port.get_iam_assignment("iam-asg-1")).expect_err("foreign iam assignment must fail"),
        mismatch
    );
    assert_eq!(
        run(port.get_record(RecordKind::IamAssignment, "iam-asg-1"))
            .expect_err("foreign iam record must fail"),
        mismatch
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| {
        call.0 == "GET"
            && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    }));
}

#[test]
fn http_iam_workspace_role_rejects_foreign_company_under_context() {
    let mismatch = AdminError::Unavailable("company mismatch in iam assignment workspace".into());
    let body = iam_workspace_body();
    let port = http(Rec::new(200, &body))
        .with_context(ctx_admin())
        .with_context_user("admin-1");
    let got = run(port.get_iam_workspace()).expect("local iam roles");
    assert_eq!(got.roles.len(), 1);
    assert_eq!(got.roles[0].id, "employee");
    let wildcard_row = IAM_ROLE_ROW.replace(r#""companyId":"co1""#, r#""companyId":"*""#);
    assert_ne!(wildcard_row, IAM_ROLE_ROW);
    let wildcard = body.replace(IAM_ROLE_ROW, &wildcard_row);
    assert_ne!(wildcard, body);
    let port = http(Rec::new(200, &wildcard))
        .with_context(ctx_admin())
        .with_context_user("admin-1");
    let got = run(port.get_iam_workspace()).expect("wildcard iam role");
    assert_eq!(got.roles.len(), 1);
    assert_eq!(got.roles[0].id, "employee");
    let foreign_row = IAM_ROLE_ROW.replace(r#""companyId":"co1""#, r#""companyId":"co2""#);
    assert_ne!(foreign_row, IAM_ROLE_ROW);
    let foreign = body.replace(IAM_ROLE_ROW, &foreign_row);
    assert_ne!(foreign, body);
    let rec = Rec::new(200, &foreign);
    let port = http(rec.clone())
        .with_context(ctx_admin())
        .with_context_user("admin-1");
    assert_eq!(
        run(port.get_iam_workspace()).expect_err("foreign iam role must fail"),
        mismatch
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
    let roles_only_foreign = foreign.replace(
        &format!("\"assignments\":[{IAM_ASSIGNMENT_ROW},{IAM_REVOKED_ROW}]"),
        "\"assignments\":[]",
    );
    assert_ne!(roles_only_foreign, foreign);
    let port = http(Rec::new(200, &roles_only_foreign))
        .with_context(ctx_admin())
        .with_context_user("admin-1");
    assert_eq!(
        run(port.get_iam_workspace()).expect_err("foreign iam role without assignments must fail"),
        mismatch
    );
}

#[test]
fn http_iam_workspace_empty_lists_are_ready() {
    let body = r#"{"data":{"assignments":[],"roles":[],"evaluatedAt":1730002000000,"currentAssignmentId":"asg-admin","currentUserId":"admin-1","scopeKind":"holding","scopeNodeId":null},"context":{"permissions":["iam.read"],"role":"viewer"}}"#;
    let port = http(Rec::new(200, body));
    let got = run(port.get_iam_workspace()).expect("empty iam workspace");
    assert!(got.assignments.is_empty());
    assert!(got.roles.is_empty());
    assert!(got.groups.is_empty());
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
                directory_apply: false,
                directory_manage: false,
                iam_roles_manage: false,
                iam_review: false,
                iam_self: false,
                manage_erpx_access: false,
                automation_cross_company_manage: false,
                modules: Vec::new(),
                scope_kind: None,
                deployment_edition: None,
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
        groups: Vec::new(),
        evaluated_at: 0,
        current_assignment_id: "asg-admin".into(),
        current_user_id: "admin-1".into(),
        scope_kind: "holding".into(),
        scope_node_id: None,
    };
    let (assignments, roles) = iam_rows(&empty);
    assert!(assignments.is_empty());
    assert!(roles.is_empty());
    assert!(empty.groups.is_empty());
    let mut scoped = manage_access();
    scoped.manage_erpx_access = true;
    let workspace = sample_iam_workspace();
    let record = iam_record(&workspace, &scoped, Some("groups")).expect("group iam record");
    assert_eq!(record.group_ids, vec!["conn-1:ext-9".to_owned()]);
    assert_eq!(record.scope_kind, "holding");
    let mut directory = manage_access();
    directory.iam_manage = false;
    assert!(
        iam_group_record(
            &workspace.groups,
            &directory,
            "holding",
            None,
            "conn-1:ext-9",
            "overview",
        )
        .is_ok()
    );
    assert_eq!(
        iam_group_record(
            &workspace.groups,
            &directory,
            "branch",
            Some("branch-9"),
            "conn-1:ext-9",
            "overview",
        ),
        Err(AdminError::Forbidden)
    );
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

#[test]
fn http_get_billing_cost_allows_record_and_rejects_wrong_id() {
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let port = http(rec.clone());
    let cost = run(port.get_billing_cost("bc-1")).expect("allowed billing cost");
    assert_eq!(cost, Some(sample_billing_cost()));
    let missing = run(port.get_billing_cost("gone")).expect("wrong billing cost id");
    assert_eq!(missing, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| {
        call.0 == "GET"
            && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    }));
    let err = run(port.get_billing_cost("")).expect_err("empty billing cost id must fail");
    assert_eq!(err, AdminError::Invalid("record id is required".into()));
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_billing_statement_allows_record_and_rejects_wrong_id() {
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let port = http(rec.clone());
    let expected = sample_billing_workspace().invoices[0].clone();
    let statement =
        run(port.get_billing_statement("inv-1")).expect("allowed billing statement");
    assert_eq!(statement, Some(expected));
    let missing = run(port.get_billing_statement("gone")).expect("wrong billing statement id");
    assert_eq!(missing, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| {
        call.0 == "GET"
            && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    }));
    let err = run(port.get_billing_statement("")).expect_err("empty billing statement id must fail");
    assert_eq!(err, AdminError::Invalid("record id is required".into()));
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_get_billing_line_reads_invoice_lines_json_by_index() {
    let good = billing_workspace_body(BILLING_ADMIN_CONTEXT);
    let body = good.replace(
        r#""lines_json":"[{\"label\":\"support\"},{\"label\":\"hosting\"}]""#,
        r#""lines_json":"[{\"description\":\"November hosting\",\"amount\":12500,\"start\":1730000000000,\"end\":1731000000000,\"costId\":\"bc-1\"},{\"description\":\"Support\",\"amount\":9900,\"start\":1730000000000,\"end\":1733000000000,\"simulated\":true}]""#,
    );
    assert_ne!(body, good);
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let first = run(port.get_billing_line("inv-1:0")).expect("first billing line");
    assert_eq!(
        first,
        Some(BillingLine {
            id: "inv-1:0".into(),
            invoice_id: "inv-1".into(),
            description: "November hosting".into(),
            amount_satang: 12500,
            service_start: 1730000000000,
            service_end: 1731000000000,
            cost_id: Some("bc-1".into()),
            simulated: false,
        })
    );
    let second = run(port.get_record(RecordKind::BillingLine, "inv-1:1"))
        .expect("second billing line");
    assert_eq!(
        second,
        Some(RecordDetail::BillingLine(BillingLine {
            id: "inv-1:1".into(),
            invoice_id: "inv-1".into(),
            description: "Support".into(),
            amount_satang: 9900,
            service_start: 1730000000000,
            service_end: 1733000000000,
            cost_id: None,
            simulated: true,
        }))
    );
    for id in ["inv-1:9", "inv-2:0"] {
        assert_eq!(
            run(port.get_billing_line(id)).expect("mismatched billing line id"),
            None,
            "{id}"
        );
    }
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert!(calls.iter().all(|call| {
        call.0 == "GET"
            && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    }));
    let port = http(Rec::new(200, &good));
    assert_eq!(
        run(port.get_billing_line("inv-1:0")).expect_err("label-only lines must fail"),
        AdminError::Unavailable("malformed billing line row".into())
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_billing_line("")).expect_err("empty billing line id must fail"),
        AdminError::Invalid("record id is required".into())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(403, DENIED_BODY));
    assert_eq!(
        run(port.get_billing_line("inv-1:0")).expect_err("denied billing line read must fail"),
        AdminError::Forbidden
    );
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
    let port = http(Rec::new(200, &foreign)).with_context(ctx_admin());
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

const TECH_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

const TECH_APPLICATION_ROW: &str = r#"{"id":"app-1","company_id":"co1","person_id":"person-1","engagement_id":"eng-1","position_id":"pos-1","package_id":"pkg-standard","package_revision":2,"definition":{"name":"Standard access"},"source_kind":"position","scope":{"branchId":null},"case_id":null,"operation_id":"op-0","authorizing_assignment_id":"asg-admin","valid_from":1730000000000,"valid_until":1733000000000,"ended_at":null,"created_at":1730000000000,"active":true}"#;

const TECH_OPERATION_ROW: &str = r#"{"id":"op-1","status":"retry","version":2,"last_error":"FRESH_MFA_REQUIRED","steps":[{"id":"step-1","status":"queued"}],"created_at":1730001000000,"reviewsPending":1}"#;

const TECH_OPERATION_DONE_ROW: &str = r#"{"id":"op-2","status":"completed","version":3,"last_error":null,"steps":[],"created_at":1730000500000,"reviewsPending":0}"#;

fn tech_workspace_body() -> String {
    format!(
        "{{\"data\":{{\"applications\":[{TECH_APPLICATION_ROW}],\"operations\":[{TECH_OPERATION_ROW},{TECH_OPERATION_DONE_ROW}]}},\"context\":{{\"permissions\":[\"iam.read\",\"iam.directory.apply\"],\"role\":\"it_admin\"}}}}"
    )
}

fn sample_technology_application() -> TechnologyApplication {
    TechnologyApplication {
        id: "app-1".into(),
        company_id: "co1".into(),
        person_id: "person-1".into(),
        engagement_id: "eng-1".into(),
        position_id: Some("pos-1".into()),
        package_id: "pkg-standard".into(),
        package_revision: 2,
        source_kind: "position".into(),
        valid_from: 1730000000000,
        valid_until: 1733000000000,
        ended_at: None,
        created_at: 1730000000000,
        active: true,
    }
}

fn sample_technology_operation() -> TechnologyOperation {
    TechnologyOperation {
        id: "op-1".into(),
        status: "retry".into(),
        version: 2,
        last_error: Some("FRESH_MFA_REQUIRED".into()),
        created_at: 1730001000000,
        reviews_pending: 1,
    }
}

fn sample_technology_done() -> TechnologyOperation {
    TechnologyOperation {
        id: "op-2".into(),
        status: "completed".into(),
        version: 3,
        last_error: None,
        created_at: 1730000500000,
        reviews_pending: 0,
    }
}

fn sample_technology_workspace() -> TechnologyWorkspace {
    TechnologyWorkspace {
        applications: vec![sample_technology_application()],
        operations: vec![sample_technology_operation(), sample_technology_done()],
    }
}

#[test]
fn http_get_technology_workspace_reads_applications_and_operations() {
    let body = tech_workspace_body();
    let rec = Rec::new(200, &body);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.get_technology_workspace()).expect("technology workspace read");
    assert_eq!(got, sample_technology_workspace());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/technology"
    );
    assert_eq!(
        run(port.access()).expect("access"),
        Access {
            ai_read: false,
            iam_read: true,
            ai_manage: false,
            iam_manage: false,
            directory_apply: true,
            directory_manage: false,
            iam_roles_manage: false,
            iam_review: false,
            iam_self: false,
            manage_erpx_access: false,
            automation_cross_company_manage: false,
            modules: Vec::new(),
            scope_kind: None,
            deployment_edition: None,
            role: Some("it_admin".to_owned()),
        }
    );
}

#[test]
fn http_technology_workspace_empty_lists_are_ready() {
    let body = r#"{"data":{"applications":[],"operations":[]},"context":{"permissions":["iam.read"],"role":"viewer"}}"#;
    let port = http(Rec::new(200, body)).with_context(ctx());
    let got = run(port.get_technology_workspace()).expect("empty technology workspace");
    assert!(got.applications.is_empty());
    assert!(got.operations.is_empty());
}

#[test]
fn http_technology_workspace_rejects_bad_shapes_without_fabricating_rows() {
    let body = tech_workspace_body();
    let app_err = AdminError::Unavailable("malformed technology application row".into());
    let op_err = AdminError::Unavailable("malformed technology operation row".into());
    let cases: Vec<(String, AdminError)> = vec![
        (
            body.replace(r#""source_kind":"position""#, r#""source_kind":"other""#),
            app_err.clone(),
        ),
        (
            body.replace(r#""valid_until":1733000000000"#, r#""valid_until":1730000000000"#),
            app_err.clone(),
        ),
        (
            body.replace(r#""status":"retry""#, r#""status":"mystery""#),
            op_err.clone(),
        ),
        (
            body.replace(r#""steps":[{"id":"step-1","status":"queued"}],"#, ""),
            op_err.clone(),
        ),
        (
            body.replace(r#""reviewsPending":1"#, r#""reviewsPending":-1"#),
            op_err.clone(),
        ),
    ];
    for (text, want) in cases {
        let port = http(Rec::new(200, &text)).with_context(ctx());
        assert_eq!(
            run(port.get_technology_workspace()).expect_err("bad technology workspace must fail"),
            want
        );
    }
    let foreign = body.replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    let port = http(Rec::new(200, &foreign)).with_context(ctx());
    assert_eq!(
        run(port.get_technology_workspace()).expect_err("foreign technology company must fail"),
        AdminError::Unavailable("company mismatch in technology workspace".into())
    );
    let dup = body.replace(
        TECH_OPERATION_DONE_ROW,
        TECH_OPERATION_ROW,
    );
    let port = http(Rec::new(200, &dup)).with_context(ctx());
    assert_eq!(
        run(port.get_technology_workspace()).expect_err("duplicate operations must fail"),
        AdminError::Unavailable("malformed technology workspace".into())
    );
}

#[test]
fn http_technology_workspace_rejects_mixed_company_and_renders_stale_application_inactive() {
    let stale = TECH_APPLICATION_ROW
        .replace(r#""id":"app-1""#, r#""id":"app-2""#)
        .replace(r#""person_id":"person-1""#, r#""person_id":"person-2""#)
        .replace(r#""package_revision":2"#, r#""package_revision":3"#)
        .replace(r#""source_kind":"position""#, r#""source_kind":"supplemental""#)
        .replace(r#""ended_at":null"#, r#""ended_at":1731000000000"#)
        .replace(r#""active":true"#, r#""active":false"#);
    assert_ne!(stale, TECH_APPLICATION_ROW);
    let body = tech_workspace_body();
    let foreign_stale = stale.replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    assert_ne!(foreign_stale, stale);
    let mixed_apps = format!("{TECH_APPLICATION_ROW},{foreign_stale}");
    let mixed = body.replace(TECH_APPLICATION_ROW, &mixed_apps);
    assert_ne!(mixed, body);
    let port = http(Rec::new(200, &mixed)).with_context(ctx());
    assert_eq!(
        run(port.get_technology_workspace())
            .expect_err("mixed technology companies must fail"),
        AdminError::Unavailable("company mismatch in technology workspace".into())
    );
    let valid_apps = format!("{TECH_APPLICATION_ROW},{stale}");
    let valid = body.replace(TECH_APPLICATION_ROW, &valid_apps);
    assert_ne!(valid, body);
    let port = http(Rec::new(200, &valid)).with_context(ctx());
    let got = run(port.get_technology_workspace()).expect("technology workspace read");
    assert_eq!(
        got,
        TechnologyWorkspace {
            applications: vec![
                sample_technology_application(),
                TechnologyApplication {
                    id: "app-2".into(),
                    company_id: "co1".into(),
                    person_id: "person-2".into(),
                    engagement_id: "eng-1".into(),
                    position_id: Some("pos-1".into()),
                    package_id: "pkg-standard".into(),
                    package_revision: 3,
                    source_kind: "supplemental".into(),
                    valid_from: 1730000000000,
                    valid_until: 1733000000000,
                    ended_at: Some(1731000000000),
                    created_at: 1730000000000,
                    active: false,
                },
            ],
            operations: vec![sample_technology_operation(), sample_technology_done()],
        }
    );
    let (applications, _) = tech_workspace_rows(&got);
    assert_eq!(applications.len(), 2);
    assert_eq!(applications[1].id, "app-2");
    assert_eq!(
        applications[1].sub,
        "inactive · supplemental · rev 3 · person-2"
    );
}

#[test]
fn http_technology_workspace_errors_are_not_an_empty_workspace() {
    let port = http(Rec::new(403, DENIED_BODY)).with_context(ctx());
    assert_eq!(
        run(port.get_technology_workspace()).expect_err("forbidden technology must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::down("connection refused")).with_context(ctx());
    assert_eq!(
        run(port.get_technology_workspace()).expect_err("down technology must fail"),
        AdminError::Unavailable("connection refused".into())
    );
}

fn sample_tech_draft() -> ProvisioningDraft {
    ProvisioningDraft {
        engagement_ids: vec!["eng-1".into(), "eng-2".into()],
        source_kind: "position".into(),
        package_id: None,
        revision: None,
        exclude: vec!["res-old".into()],
        valid_until: 1733000000000,
        restore_access: false,
        revoke_only: false,
        revoke_application_ids: Vec::new(),
        reason: "Provision reviewed access".into(),
    }
}

const TECH_PREVIEW_BODY: &str = r#"{"data":{"token":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","employees":[{"id":"eng-1","name":"Ada Lovelace","packageName":"Standard access","revision":2,"added":["ERPX role (independent review): role-1","ERPX group: group-1"],"removed":["Legacy access · applied revision 1"],"retained":["Other · supplemental"],"reviews":1},{"id":"eng-2","name":"Grace Hopper","packageName":"Standard access","revision":2,"added":[],"removed":[],"retained":[],"reviews":0}],"warnings":["Only the selected employees receive this revision. ERPX roles require an independent reviewer."]}}"#;

const TECH_APPLY_BODY: &str =
    r#"{"data":{"id":"op-9","status":"queued","reviews":["rev-1","rev-2"]}}"#;

const TECH_RETRY_BODY: &str = r#"{"data":{"id":"op-1","status":"queued"}}"#;

fn sample_tech_preview() -> ProvisioningPreview {
    ProvisioningPreview {
        token: TECH_TOKEN.into(),
        employees: vec![
            PreviewEmployee {
                id: "eng-1".into(),
                name: "Ada Lovelace".into(),
                package_name: "Standard access".into(),
                revision: 2,
                added: vec![
                    "ERPX role (independent review): role-1".into(),
                    "ERPX group: group-1".into(),
                ],
                removed: vec!["Legacy access · applied revision 1".into()],
                retained: vec!["Other · supplemental".into()],
                reviews: 1,
            },
            PreviewEmployee {
                id: "eng-2".into(),
                name: "Grace Hopper".into(),
                package_name: "Standard access".into(),
                revision: 2,
                added: Vec::new(),
                removed: Vec::new(),
                retained: Vec::new(),
                reviews: 0,
            },
        ],
        warnings: vec![
            "Only the selected employees receive this revision. ERPX roles require an independent reviewer."
                .into(),
        ],
    }
}

#[test]
fn http_preview_provisioning_posts_and_parses() {
    let rec = Rec::posting(200, TECH_PREVIEW_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let mut draft = sample_tech_draft();
    draft.reason = "  Provision reviewed access  ".into();
    let got = run(port.preview_provisioning(&draft, "tech-preview-key-1"))
        .expect("provisioning preview");
    assert_eq!(got, sample_tech_preview());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/technology/provisioning/preview"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""engagementIds":["eng-1","eng-2"]"#), "{sent}");
    assert!(sent.contains(r#""sourceKind":"position""#), "{sent}");
    assert!(sent.contains(r#""packageId":null"#), "{sent}");
    assert!(sent.contains(r#""revision":null"#), "{sent}");
    assert!(sent.contains(r#""exclude":["res-old"]"#), "{sent}");
    assert!(sent.contains(r#""validUntil":1733000000000"#), "{sent}");
    assert!(sent.contains(r#""restoreAccess":false"#), "{sent}");
    assert!(sent.contains(r#""revokeOnly":false"#), "{sent}");
    assert!(sent.contains(r#""revokeApplicationIds":[]"#), "{sent}");
    assert!(sent.contains(r#""reason":"Provision reviewed access""#), "{sent}");
    assert!(!sent.contains("previewToken"), "{sent}");
    let headers = &calls[0].2;
    assert!(headers
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == "tech-preview-key-1"));
    assert!(headers
        .iter()
        .any(|(name, value)| name == "content-type" && value == "application/json"));
    assert!(headers
        .iter()
        .any(|(name, value)| name == "x-erpx-context-company" && value == "co1"));
}

#[test]
fn http_apply_provisioning_posts_token_and_parses() {
    let rec = Rec::posting(200, TECH_APPLY_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.apply_provisioning(
        &sample_tech_draft(),
        TECH_TOKEN,
        "tech-apply-key-1",
    ))
    .expect("provisioning apply");
    assert_eq!(
        got,
        ProvisioningChange {
            id: "op-9".into(),
            status: "queued".into(),
            reviews: vec!["rev-1".into(), "rev-2".into()],
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/technology/provisioning/apply"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(&format!(r#""previewToken":"{TECH_TOKEN}""#)), "{sent}");
    assert!(sent.contains(r#""engagementIds":["eng-1","eng-2"]"#), "{sent}");
}

#[test]
fn http_provisioning_replay_returns_same_receipt() {
    let rec = Rec::posting(200, TECH_APPLY_BODY);
    let port = http(rec.clone());
    let first = run(port.apply_provisioning(
        &sample_tech_draft(),
        TECH_TOKEN,
        "tech-apply-key-1",
    ))
    .expect("first apply");
    let replay = run(port.apply_provisioning(
        &sample_tech_draft(),
        TECH_TOKEN,
        "tech-apply-key-1",
    ))
    .expect("replayed apply");
    assert_eq!(first, replay);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}

#[test]
fn http_retry_provisioning_posts_and_parses() {
    let rec = Rec::posting(200, TECH_RETRY_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.retry_provisioning("op-1", 2, "tech-retry-key-1"))
        .expect("provisioning retry");
    assert_eq!(
        got,
        ProvisioningChange {
            id: "op-1".into(),
            status: "queued".into(),
            reviews: Vec::new(),
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/technology/provisioning/retry"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""id":"op-1""#), "{sent}");
    assert!(sent.contains(r#""expectedVersion":2"#), "{sent}");
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    on: Vec<String>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

impl El {
    fn blank(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            text: String::new(),
            attrs: Vec::new(),
            on: Vec::new(),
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
            on: src.on.clone(),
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
                    let at = self
                        .els[self.els[anchor].parent.expect("insert anchor parent")]
                        .kids
                        .iter()
                        .position(|kid| *kid == anchor)
                        .expect("insert anchor")
                        + 1;
                    let parent = self.els[anchor].parent.expect("insert anchor parent");
                    self.insert(parent, at, &items);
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
                Mutation::NewEventListener { name } => {
                    let node = self.top();
                    if !self.els[node].on.contains(&name) {
                        self.els[node].on.push(name);
                    }
                }
                Mutation::RemoveEventListener { name } => {
                    let node = self.top();
                    self.els[node].on.retain(|on| *on != name);
                }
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

    fn id_of(&self, idx: usize) -> Option<ElementId> {
        self.by_id
            .iter()
            .find(|(_, node)| **node == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
    }
}

fn live_idx(tree: &Tree) -> Vec<usize> {
    fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
        out.push(idx);
        for kid in tree.els[idx].kids.clone() {
            walk(tree, kid, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, 0, &mut out);
    out
}

fn btn_idx(tree: &Tree, needle: &str) -> usize {
    live_idx(tree)
        .into_iter()
        .find(|idx| tree.els[*idx].tag == "button" && tree.text_of(*idx).contains(needle))
        .expect("button not found")
}

struct Click;

impl dioxus::html::InteractionLocation for Click {
    fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
        dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
    }
    fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
        dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
    }
    fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
        dioxus::html::geometry::PagePoint::new(0.0, 0.0)
    }
}

impl dioxus::html::InteractionElementOffset for Click {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for Click {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for Click {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }
    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for Click {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl dioxus::html::HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData { panic!("unsupported") }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<Click>().expect("click events carry click data");
        dioxus::html::MouseData::new(Click)
    }
    fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
    fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
    fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
    fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
    fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
    fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
    fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
    fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
    fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
}

fn install_conv() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

#[derive(Clone, PartialEq, Props)]
struct TechRetryProps {
    port: SectionPort,
    holding_slug: String,
}

fn tech_retry_root(props: TechRetryProps) -> Element {
    TechnologyWorkspaceScreen(props.port.0, props.holding_slug)
}

struct TechLive {
    dom: VirtualDom,
    tree: Tree,
}

impl TechLive {
    fn start(port: Arc<dyn AdminPort>) -> Self {
        install_conv();
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                tech_retry_root,
                TechRetryProps {
                    port: SectionPort(port),
                    holding_slug: "acme".to_owned(),
                },
            ),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn click_btn(&mut self, needle: &str) {
        let idx = btn_idx(&self.tree, needle);
        let id = self.tree.id_of(idx).expect("button element id");
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn disabled(&self, needle: &str) -> bool {
        let idx = btn_idx(&self.tree, needle);
        self.tree.els[idx]
            .attrs
            .iter()
            .any(|(key, value)| key == "disabled" && value != "false")
    }
}

struct TechRetryFake {
    page: TechnologyWorkspace,
    grant: Access,
    calls: Arc<Mutex<Vec<(String, i64, String)>>>,
}

impl AdminPort for TechRetryFake {
    fn get_record<'a>(&'a self, kind: RecordKind, _id: &'a str) -> Fut<'a, Option<RecordDetail>> {
        Box::pin(async move {
            Err(AdminError::Unavailable(format!(
                "{} record read is not available in this workspace.",
                kind.as_str()
            )))
        })
    }

    fn get_technology_workspace<'a>(&'a self) -> Fut<'a, TechnologyWorkspace> {
        Box::pin(async move { Ok(self.page.clone()) })
    }

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async move { Ok(self.grant.clone()) })
    }

    fn retry_provisioning<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, ProvisioningChange> {
        Box::pin(async move {
            let mut calls = self.calls.lock().expect("retry calls lock");
            calls.push((id.to_owned(), expected_version, key.to_owned()));
            if calls.len() == 1 {
                Err(AdminError::Unavailable("connection refused".into()))
            } else {
                Ok(ProvisioningChange {
                    id: id.to_owned(),
                    status: "queued".into(),
                    reviews: Vec::new(),
                })
            }
        })
    }
}

#[test]
fn tech_retry_after_failure_reuses_key_and_keeps_selection_across_permission_change() {
    let row = sample_technology_operation();
    let manage = manage_access();
    let denied = Access::none();
    let retry_perm = "Your role can view Technology provisioning but cannot resume operations. Resuming an operation needs the iam.directory.apply permission.";
    let key = tech_retry_key(&row.id, row.version);
    let kept = (row.id.clone(), row.version);
    assert_eq!(tech_retry_note(&manage, &row), None);
    assert_eq!(tech_retry_note(&denied, &row).as_deref(), Some(retry_perm));
    assert_eq!(tech_operation_row(&row).id, kept.0);
    let calls: Arc<Mutex<Vec<(String, i64, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let denied_fake = TechRetryFake {
        page: sample_technology_workspace(),
        grant: Access::none(),
        calls: Arc::clone(&calls),
    };
    let mut live = TechLive::start(Arc::new(denied_fake));
    assert!(live.showing(retry_perm), "denied note must render");
    assert!(live.disabled("Retry operation"), "denied retry must be disabled");
    live.click_btn("Retry operation");
    assert!(
        calls.lock().expect("retry calls lock").is_empty(),
        "denied click must submit nothing"
    );
    assert!(live.showing(&kept.0), "selected operation must stay listed");
    let page = sample_technology_workspace();
    let held = page
        .operations
        .iter()
        .find(|op| (op.id.as_str(), op.version) == (kept.0.as_str(), kept.1))
        .expect("selected operation after reload");
    assert_eq!(held, &row);
    assert_eq!(tech_retry_key(&held.id, held.version), key);
    let manage_fake = TechRetryFake {
        page,
        grant: manage_access(),
        calls: Arc::clone(&calls),
    };
    let mut live = TechLive::start(Arc::new(manage_fake));
    assert!(!live.disabled("Retry operation"), "allowed retry must enable");
    assert!(!live.showing(retry_perm), "allowed retry must drop the note");
    live.click_btn("Retry operation");
    {
        let sent = calls.lock().expect("retry calls lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0], (kept.0.clone(), kept.1, key.clone()));
    }
    assert!(live.showing("connection refused"), "first failure must render");
    live.click_btn("Retry operation");
    {
        let sent = calls.lock().expect("retry calls lock");
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0], sent[1]);
    }
    assert!(live.showing("saved"), "retry receipt must render");
    let seq = SeqPost::new(vec![
        Err("connection refused".to_owned()),
        Ok((200, TECH_RETRY_BODY.to_owned())),
    ]);
    let port = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        seq.clone(),
    )
    .with_context(ctx());
    let err = run(port.retry_provisioning(&row.id, row.version, &key))
        .expect_err("first retry must fail");
    assert_eq!(err, AdminError::Unavailable("connection refused".into()));
    assert!(retryable(&err));
    assert_eq!(seq.calls().len(), 1);
    let got = run(port.retry_provisioning(&row.id, row.version, &key))
        .expect("retry after failure");
    assert_eq!(
        got,
        ProvisioningChange {
            id: "op-1".into(),
            status: "queued".into(),
            reviews: Vec::new(),
        }
    );
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/technology/provisioning/retry"
    );
    for (_, _, headers) in &calls {
        assert!(headers
            .iter()
            .any(|(name, value)| name == "idempotency-key" && value == &key));
    }
}

#[test]
fn http_provisioning_validation_fails_without_transport() {
    let mut cases: Vec<(ProvisioningDraft, AdminError)> = Vec::new();
    let mut draft = sample_tech_draft();
    draft.engagement_ids = Vec::new();
    cases.push((
        draft.clone(),
        AdminError::Invalid("choose between 1 and 100 engagement ids".into()),
    ));
    draft = sample_tech_draft();
    draft.engagement_ids = vec!["eng-1".into(), "eng-1".into()];
    cases.push((
        draft.clone(),
        AdminError::Invalid("engagement ids must be unique".into()),
    ));
    draft = sample_tech_draft();
    draft.source_kind = "other".into();
    cases.push((
        draft.clone(),
        AdminError::Invalid("source kind must be position or supplemental".into()),
    ));
    draft = sample_tech_draft();
    draft.source_kind = "supplemental".into();
    cases.push((
        draft.clone(),
        AdminError::Invalid("supplemental provisioning needs a package and revision".into()),
    ));
    draft = sample_tech_draft();
    draft.source_kind = "supplemental".into();
    draft.package_id = Some("pkg-standard".into());
    cases.push((
        draft.clone(),
        AdminError::Invalid("supplemental provisioning needs a package and revision".into()),
    ));
    draft = sample_tech_draft();
    draft.revision = Some(0);
    cases.push((
        draft.clone(),
        AdminError::Invalid("package revision must be positive".into()),
    ));
    draft = sample_tech_draft();
    draft.package_id = Some("p".repeat(181));
    cases.push((
        draft.clone(),
        AdminError::Invalid("package id is invalid".into()),
    ));
    draft = sample_tech_draft();
    draft.exclude = vec!["x".repeat(501)];
    cases.push((
        draft.clone(),
        AdminError::Invalid("excluded resources are invalid".into()),
    ));
    draft = sample_tech_draft();
    draft.valid_until = 0;
    cases.push((
        draft.clone(),
        AdminError::Invalid("provisioning expiry must be positive".into()),
    ));
    draft = sample_tech_draft();
    draft.revoke_only = true;
    cases.push((
        draft.clone(),
        AdminError::Invalid("revoke-only provisioning needs at least one application".into()),
    ));
    draft = sample_tech_draft();
    draft.reason = "ab".into();
    cases.push((
        draft.clone(),
        AdminError::Invalid("Provide a provisioning reason.".into()),
    ));
    draft = sample_tech_draft();
    draft.reason = "r".repeat(1001);
    cases.push((
        draft.clone(),
        AdminError::Invalid("Provide a provisioning reason.".into()),
    ));
    for (draft, want) in cases {
        let rec = Rec::posting(200, TECH_PREVIEW_BODY);
        let port = http(rec.clone());
        assert_eq!(
            run(port.preview_provisioning(&draft, "tech-preview-key-1"))
                .expect_err("invalid preview must fail"),
            want
        );
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, TECH_PREVIEW_BODY);
    let port = http(rec.clone());
    assert_eq!(
        run(port.preview_provisioning(&sample_tech_draft(), "bad key 1234"))
            .expect_err("bad preview key must fail"),
        AdminError::Invalid("valid command key is required".into())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(200, TECH_APPLY_BODY);
    let port = http(rec.clone());
    assert_eq!(
        run(port.apply_provisioning(&sample_tech_draft(), "short-token", "tech-apply-key-1"))
            .expect_err("bad preview token must fail"),
        AdminError::Invalid("valid preview token is required".into())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(200, TECH_RETRY_BODY);
    let port = http(rec.clone());
    assert_eq!(
        run(port.retry_provisioning("", 2, "tech-retry-key-1"))
            .expect_err("empty retry id must fail"),
        AdminError::Invalid("provisioning operation id is required".into())
    );
    assert_eq!(
        run(port.retry_provisioning("op-1", 0, "tech-retry-key-1"))
            .expect_err("zero retry version must fail"),
        AdminError::Invalid("provisioning operation version must be positive".into())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(200, TECH_PREVIEW_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.preview_provisioning(&sample_tech_draft(), "tech-preview-key-1"))
            .expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_provisioning_errors_and_mismatches_fail_closed() {
    let port = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(port.preview_provisioning(&sample_tech_draft(), "tech-preview-key-1"))
            .expect_err("forbidden preview must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::posting(409, CONFLICT_BODY));
    assert_eq!(
        run(port.apply_provisioning(&sample_tech_draft(), TECH_TOKEN, "tech-apply-key-1"))
            .expect_err("stale apply must fail"),
        AdminError::Conflict("Use the current session version.".into())
    );
    let bad_token = TECH_PREVIEW_BODY.replace(TECH_TOKEN, "not-a-sha256-token");
    let port = http(Rec::posting(200, &bad_token));
    assert_eq!(
        run(port.preview_provisioning(&sample_tech_draft(), "tech-preview-key-1"))
            .expect_err("bad preview token must fail"),
        AdminError::Unavailable("malformed provisioning preview".into())
    );
    let missing_added =
        TECH_PREVIEW_BODY.replace(r#""added":["ERPX role (independent review): role-1","ERPX group: group-1"],"#, "");
    let port = http(Rec::posting(200, &missing_added));
    assert_eq!(
        run(port.preview_provisioning(&sample_tech_draft(), "tech-preview-key-1"))
            .expect_err("employee without added must fail"),
        AdminError::Unavailable("malformed provisioning employee".into())
    );
    let wrong_status = r#"{"data":{"id":"op-9","status":"completed","reviews":[]}}"#;
    let port = http(Rec::posting(200, wrong_status));
    assert_eq!(
        run(port.apply_provisioning(&sample_tech_draft(), TECH_TOKEN, "tech-apply-key-1"))
            .expect_err("apply status mismatch must fail"),
        AdminError::Unavailable("provisioning apply status mismatch".into())
    );
    let no_reviews = r#"{"data":{"id":"op-9","status":"queued"}}"#;
    let port = http(Rec::posting(200, no_reviews));
    assert_eq!(
        run(port.apply_provisioning(&sample_tech_draft(), TECH_TOKEN, "tech-apply-key-1"))
            .expect_err("apply without reviews must fail"),
        AdminError::Unavailable("malformed provisioning apply row".into())
    );
    let retry_wrong_id = r#"{"data":{"id":"op-9","status":"queued"}}"#;
    let port = http(Rec::posting(200, retry_wrong_id));
    assert_eq!(
        run(port.retry_provisioning("op-1", 2, "tech-retry-key-1"))
            .expect_err("retry id mismatch must fail"),
        AdminError::Unavailable("provisioning retry id mismatch".into())
    );
    let retry_wrong_status = r#"{"data":{"id":"op-1","status":"running"}}"#;
    let port = http(Rec::posting(200, retry_wrong_status));
    assert_eq!(
        run(port.retry_provisioning("op-1", 2, "tech-retry-key-1"))
            .expect_err("retry status mismatch must fail"),
        AdminError::Unavailable("provisioning retry status mismatch".into())
    );
    let port = http(Rec::post_down("connection refused"));
    assert_eq!(
        run(port.retry_provisioning("op-1", 2, "tech-retry-key-1"))
            .expect_err("down retry must fail"),
        AdminError::Unavailable("connection refused".into())
    );
}

#[test]
fn mock_technology_reads_and_commands_fail_closed() {
    let port = Mock;
    assert_eq!(
        run(port.get_technology_workspace()).expect_err("mock technology read must fail"),
        AdminError::Unavailable(
            "technology workspace read is not available in this workspace.".into()
        )
    );
    assert_eq!(
        run(port.preview_provisioning(&sample_tech_draft(), "tech-preview-key-1"))
            .expect_err("mock preview must fail"),
        AdminError::Unavailable(
            "provisioning preview is not available in this workspace.".into()
        )
    );
    assert_eq!(
        run(port.apply_provisioning(&sample_tech_draft(), TECH_TOKEN, "tech-apply-key-1"))
            .expect_err("mock apply must fail"),
        AdminError::Unavailable(
            "provisioning apply is not available in this workspace.".into()
        )
    );
    assert_eq!(
        run(port.retry_provisioning("op-1", 2, "tech-retry-key-1"))
            .expect_err("mock retry must fail"),
        AdminError::Unavailable(
            "provisioning retry is not available in this workspace.".into()
        )
    );
}

#[test]
fn tech_helpers_gate_by_role_and_state_and_key_is_deterministic() {
    let provision_perm = "Your role can view Technology provisioning but cannot preview or apply changes. Provisioning needs the iam.directory.apply permission.";
    let retry_perm = "Your role can view Technology provisioning but cannot resume operations. Resuming an operation needs the iam.directory.apply permission.";
    let manage = manage_access();
    let resumable = sample_technology_operation();
    let done = sample_technology_done();
    assert!(resumable.resumable());
    assert!(!done.resumable());
    assert_eq!(tech_provision_note(&manage), None);
    assert_eq!(
        tech_provision_note(&Access::none()).as_deref(),
        Some(provision_perm)
    );
    assert_eq!(
        tech_provision_note(&Access {
            ai_read: false,
            iam_read: true,
            ai_manage: false,
            iam_manage: true,
            directory_apply: false,
            directory_manage: true,
            iam_roles_manage: false,
            iam_review: false,
            iam_self: false,
            manage_erpx_access: false,
            automation_cross_company_manage: false,
            modules: Vec::new(),
            scope_kind: None,
            deployment_edition: None,
            role: Some("it_admin".to_owned()),
        })
        .as_deref(),
        Some(provision_perm)
    );
    assert_eq!(tech_retry_note(&manage, &resumable), None);
    assert_eq!(
        tech_retry_note(&manage, &done).as_deref(),
        Some("This operation cannot be resumed.")
    );
    assert_eq!(
        tech_retry_note(&Access::none(), &resumable).as_deref(),
        Some(retry_perm)
    );
    assert_eq!(
        tech_id_list(" eng-1 , eng-2 ", 1, 100, 180),
        Some(vec!["eng-1".to_owned(), "eng-2".to_owned()])
    );
    assert_eq!(tech_id_list("eng-1,eng-1", 1, 100, 180), None);
    assert_eq!(tech_id_list("", 1, 100, 180), None);
    assert_eq!(tech_id_list("  ", 0, 100, 500), Some(Vec::new()));
    assert_eq!(tech_id_list("a,,b", 0, 100, 500), None);
    assert!(tech_reason_ready("abc"));
    assert!(!tech_reason_ready("ab"));
    assert!(tech_reason_ready(&"r".repeat(1000)));
    assert!(!tech_reason_ready(&"r".repeat(1001)));
    let draft = tech_draft(
        "eng-1, eng-2",
        "position",
        "",
        "",
        "res-old",
        "1733000000000",
        false,
        false,
        "",
        "  Provision reviewed access  ",
    )
    .expect("position draft");
    assert_eq!(draft, sample_tech_draft());
    assert!(tech_draft_ready(
        "eng-1",
        "position",
        "",
        "",
        "",
        "1733000000000",
        false,
        false,
        "",
        "Provision reviewed access",
    ));
    assert!(tech_draft_ready(
        "eng-1",
        "supplemental",
        "pkg-standard",
        "2",
        "",
        "1733000000000",
        true,
        false,
        "",
        "Provision reviewed access",
    ));
    assert!(!tech_draft_ready(
        "eng-1",
        "supplemental",
        "pkg-standard",
        "",
        "",
        "1733000000000",
        false,
        false,
        "",
        "Provision reviewed access",
    ));
    assert!(!tech_draft_ready(
        "eng-1",
        "position",
        "",
        "",
        "",
        "1733000000000",
        false,
        true,
        "",
        "Provision reviewed access",
    ));
    assert!(!tech_draft_ready(
        "eng-1",
        "position",
        "",
        "",
        "",
        "0",
        false,
        false,
        "",
        "Provision reviewed access",
    ));
    assert!(!tech_draft_ready(
        "",
        "position",
        "",
        "",
        "",
        "1733000000000",
        false,
        false,
        "",
        "Provision reviewed access",
    ));
    let preview_key = tech_preview_key(&draft);
    assert!(erpx_client::wire::valid_command_key(&preview_key));
    assert_eq!(preview_key, tech_preview_key(&draft));
    let apply_key = tech_apply_key(&draft, TECH_TOKEN);
    assert!(erpx_client::wire::valid_command_key(&apply_key));
    assert_ne!(preview_key, apply_key);
    assert_ne!(apply_key, tech_apply_key(&draft, "another-token-value-123456789"));
    let mut changed = draft.clone();
    changed.reason = "Different provisioning reason".into();
    assert_ne!(preview_key, tech_preview_key(&changed));
    assert_ne!(apply_key, tech_apply_key(&changed, TECH_TOKEN));
    let retry_key = tech_retry_key("op-1", 2);
    assert!(erpx_client::wire::valid_command_key(&retry_key));
    assert_eq!(retry_key, tech_retry_key("op-1", 2));
    assert_ne!(retry_key, tech_retry_key("op-1", 3));
    assert_ne!(retry_key, tech_retry_key("op-2", 2));
    let app_row = tech_application_row(&sample_technology_application());
    assert_eq!(app_row.title, "pkg-standard");
    assert_eq!(app_row.sub, "active · position · rev 2 · person-1");
    let op_row = tech_operation_row(&resumable);
    assert_eq!(op_row.title, "retry");
    assert_eq!(op_row.sub, "v2 · FRESH_MFA_REQUIRED · op-1");
    let (applications, operations) = tech_workspace_rows(&sample_technology_workspace());
    assert_eq!(applications.len(), 1);
    assert_eq!(operations.len(), 2);
    assert_eq!(operations[1].sub, "v3 · op-2");
    let empty = TechnologyWorkspace {
        applications: Vec::new(),
        operations: Vec::new(),
    };
    let (applications, operations) = tech_workspace_rows(&empty);
    assert!(applications.is_empty());
    assert!(operations.is_empty());
    let employee = tech_employee_row(&sample_tech_preview().employees[0]);
    assert_eq!(employee.title, "Ada Lovelace");
    assert_eq!(employee.sub, "Standard access · rev 2 · 1 reviews");
    let unnamed = PreviewEmployee {
        id: "eng-9".into(),
        name: String::new(),
        package_name: String::new(),
        revision: 0,
        added: Vec::new(),
        removed: Vec::new(),
        retained: Vec::new(),
        reviews: 0,
    };
    let employee = tech_employee_row(&unnamed);
    assert_eq!(employee.title, "eng-9");
}

const IAM_USER_SUSPEND_BODY: &str = r#"{"data":{"suspended":true}}"#;
const IAM_USER_RESTORE_KEY: &str = "iam-user-restore-key-1";
const IAM_USER_RESTORE_BODY: &str = r#"{"data":{"id":"iam-review-iam-user-restore-key-1","status":"pending","message":"Submitted for independent review."}}"#;
const IAM_USER_SESSIONS_BODY: &str = r#"{"data":{"revoked":3,"message":"Company sessions revoked. The user must sign in again."}}"#;

#[test]
fn http_suspend_iam_user_posts_platform_route_and_parses() {
    let rec = Rec::posting(200, IAM_USER_SUSPEND_BODY);
    let port = http(rec.clone()).with_context(ctx());
    let got = run(port.suspend_iam_user(
        "u-target",
        4,
        "  Suspend this account  ",
        "iam-user-suspend-key-1",
    ))
    .expect("iam user suspend");
    assert_eq!(
        got,
        IamUserChange::Suspended {
            user_id: "u-target".into()
        }
    );
    assert_eq!(got.action(), IamUserAction::Suspend);
    assert_eq!(got.user_id(), "u-target");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/platform/iam/users/u-target/suspend"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""expectedVersion":4"#), "{sent}");
    assert!(sent.contains(r#""reason":"Suspend this account""#), "{sent}");
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == "iam-user-suspend-key-1"));
    let replay = run(port.suspend_iam_user(
        "u-target",
        4,
        "Suspend this account",
        "iam-user-suspend-key-1",
    ))
    .expect("replayed suspend");
    assert_eq!(replay, got);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}

#[test]
fn http_restore_iam_user_posts_and_parses_review() {
    let rec = Rec::posting(200, IAM_USER_RESTORE_BODY);
    let port = http(rec.clone());
    let got = run(port.restore_iam_user(
        "u-target",
        7,
        "Restore this account",
        IAM_USER_RESTORE_KEY,
    ))
    .expect("iam user restore");
    assert_eq!(
        got,
        IamUserChange::RestoreProposed {
            user_id: "u-target".into(),
            review_id: "iam-review-iam-user-restore-key-1".into(),
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/platform/iam/users/u-target/restore"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""expectedVersion":7"#), "{sent}");
    assert!(sent.contains(r#""reason":"Restore this account""#), "{sent}");
}

#[test]
fn http_revoke_iam_user_sessions_posts_empty_object_and_parses() {
    let rec = Rec::posting(200, IAM_USER_SESSIONS_BODY);
    let port = http(rec.clone());
    let got = run(port.revoke_iam_user_sessions("u-target", "iam-user-sessions-key-1"))
        .expect("iam user sessions");
    assert_eq!(
        got,
        IamUserChange::SessionsRevoked {
            user_id: "u-target".into(),
            revoked: 3,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/platform/iam/users/u-target/sessions"
    );
    assert_eq!(calls[0].0, "POST {}");
}

const IAM_ROLE_SAVE_BODY: &str = r#"{"data":{"id":"iam-review-iam-role-save-key-1","status":"pending","message":"Submitted for independent review.","roleId":"custom_fields","revision":1,"affected":["u-1","u-2"]}}"#;
const IAM_REVIEW_APPROVE_BODY: &str = r#"{"data":{"id":"iam-review-role-1","status":"approved"}}"#;
const IAM_REVIEW_REJECT_BODY: &str = r#"{"data":{"id":"iam-review-role-1","status":"rejected"}}"#;

fn sample_iam_role_draft() -> IamRoleDraft {
    IamRoleDraft {
        id: None,
        name: " Field coordinators ".into(),
        expected_version: 0,
        permissions: vec![" people.read ".into(), "people.read".into()],
        grantable_permissions: vec!["people.read".into()],
        scopes: vec!["holding".into()],
        reason: "  Field coordinators need people reads  ".into(),
    }
}

#[test]
fn http_save_iam_role_posts_and_parses() {
    let rec = Rec::posting(200, IAM_ROLE_SAVE_BODY);
    let port = http(rec.clone());
    let got = run(port.save_iam_role(&sample_iam_role_draft(), "iam-role-save-key-1"))
        .expect("iam role save");
    assert_eq!(
        got,
        IamRoleSaveReceipt {
            review_id: "iam-review-iam-role-save-key-1".into(),
            role_id: "custom_fields".into(),
            revision: 1,
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/roles"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""name":"Field coordinators""#), "{sent}");
    assert!(sent.contains(r#""expectedVersion":0"#), "{sent}");
    assert!(sent.contains(r#""permissions":["people.read"]"#), "{sent}");
    assert!(sent.contains(r#""grantablePermissions":["people.read"]"#), "{sent}");
    assert!(sent.contains(r#""scopes":["holding"]"#), "{sent}");
    assert!(sent.contains(r#""reason":"Field coordinators need people reads""#), "{sent}");
    assert!(!sent.contains(r#""id":"#), "{sent}");
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == "iam-role-save-key-1"));
    let replay = run(port.save_iam_role(&sample_iam_role_draft(), "iam-role-save-key-1"))
        .expect("replayed role save");
    assert_eq!(replay, got);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}

#[test]
fn http_save_iam_role_edit_posts_id_and_expected_version() {
    let draft = IamRoleDraft {
        id: Some("custom_fields".into()),
        expected_version: 2,
        permissions: vec!["people.read".into(), "people.write".into()],
        ..sample_iam_role_draft()
    };
    let body = r#"{"data":{"id":"iam-review-iam-role-save-key-2","status":"pending","message":"Submitted for independent review.","roleId":"custom_fields","revision":3,"affected":[]}}"#;
    let rec = Rec::posting(200, body);
    let port = http(rec.clone());
    let got = run(port.save_iam_role(&draft, "iam-role-save-key-2")).expect("iam role edit");
    assert_eq!(got.role_id, "custom_fields");
    assert_eq!(got.revision, 3);
    assert_eq!(got.review_id, "iam-review-iam-role-save-key-2");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""id":"custom_fields""#), "{sent}");
    assert!(sent.contains(r#""expectedVersion":2"#), "{sent}");
}

#[test]
fn http_decide_iam_review_posts_and_parses() {
    let rec = Rec::posting(200, IAM_REVIEW_APPROVE_BODY);
    let port = http(rec.clone());
    let draft = IamReviewDraft {
        expected_version: 1,
        decision: IamReviewDecision::Approve,
        reason: "  Independently reviewed and approved  ".into(),
    };
    let got = run(port.decide_iam_review("iam-review-role-1", &draft, "iam-review-key-1"))
        .expect("iam review approve");
    assert_eq!(
        got,
        IamReviewReceipt {
            id: "iam-review-role-1".into(),
            status: "approved".into(),
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/reviews/iam-review-role-1/decide"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""expectedVersion":1"#), "{sent}");
    assert!(sent.contains(r#""decision":"approve""#), "{sent}");
    assert!(sent.contains(r#""reason":"Independently reviewed and approved""#), "{sent}");
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == "iam-review-key-1"));
    let replay = run(port.decide_iam_review("iam-review-role-1", &draft, "iam-review-key-1"))
        .expect("replayed approve");
    assert_eq!(replay, got);
    assert_eq!(rec.calls().len(), 2);
}

#[test]
fn http_decide_iam_review_reject_serializes_decision() {
    let rec = Rec::posting(200, IAM_REVIEW_REJECT_BODY);
    let port = http(rec.clone());
    let draft = IamReviewDraft {
        expected_version: 1,
        decision: IamReviewDecision::Reject,
        reason: "Independently reviewed and rejected".into(),
    };
    let got = run(port.decide_iam_review("iam-review-role-1", &draft, "iam-review-key-2"))
        .expect("iam review reject");
    assert_eq!(got.status, "rejected");
    let calls = rec.calls();
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""decision":"reject""#), "{sent}");
}

#[test]
fn http_iam_role_validation_fails_without_transport() {
    let save_cases: Vec<IamRoleDraft> = vec![
        IamRoleDraft {
            name: " x ".into(),
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            name: "n".repeat(101),
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            expected_version: 3,
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            expected_version: -1,
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            id: Some("employee".into()),
            expected_version: 1,
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            id: Some("custom_fields".into()),
            expected_version: 0,
            permissions: Vec::new(),
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            scopes: vec!["platform".into()],
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            scopes: Vec::new(),
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            reason: "no".into(),
            ..sample_iam_role_draft()
        },
        IamRoleDraft {
            permissions: vec!["bad\u{0007}perm".into()],
            ..sample_iam_role_draft()
        },
    ];
    for draft in save_cases {
        let rec = Rec::posting(200, IAM_ROLE_SAVE_BODY);
        let port = http(rec.clone());
        assert_eq!(
            run(port.save_iam_role(&draft, "iam-role-save-key-1"))
                .expect_err("invalid role save must fail"),
            AdminError::Invalid("iam role save is invalid".into())
        );
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, IAM_ROLE_SAVE_BODY);
    let port = http(rec.clone());
    assert_eq!(
        run(port.save_iam_role(&sample_iam_role_draft(), "bad key 1234"))
            .expect_err("invalid key must fail"),
        AdminError::Invalid("valid command key is required".into())
    );
    assert!(rec.calls().is_empty());
    let review_cases: Vec<(&str, IamReviewDraft, AdminError)> = vec![
        (
            "",
            IamReviewDraft {
                expected_version: 1,
                decision: IamReviewDecision::Approve,
                reason: "Independently reviewed and approved".into(),
            },
            AdminError::Invalid("user id is required".into()),
        ),
        (
            "iam-review-role-1",
            IamReviewDraft {
                expected_version: 0,
                decision: IamReviewDecision::Approve,
                reason: "Independently reviewed and approved".into(),
            },
            AdminError::Invalid("review version must be positive".into()),
        ),
        (
            "iam-review-role-1",
            IamReviewDraft {
                expected_version: 1,
                decision: IamReviewDecision::Reject,
                reason: "no".into(),
            },
            AdminError::Invalid("Provide an IAM review reason.".into()),
        ),
    ];
    for (review_id, draft, want) in review_cases {
        let rec = Rec::posting(200, IAM_REVIEW_APPROVE_BODY);
        let port = http(rec.clone());
        assert_eq!(
            run(port.decide_iam_review(review_id, &draft, "iam-review-key-1"))
                .expect_err("invalid review decide must fail"),
            want
        );
        assert!(rec.calls().is_empty());
    }
}

#[test]
fn http_iam_role_receipt_mismatches_fail_closed() {
    let draft = sample_iam_role_draft();
    let save_bodies = [
        r#"{"data":{"id":"iam-review-iam-role-save-key-1","status":"approved","message":"Submitted for independent review.","roleId":"custom_fields","revision":1,"affected":[]}}"#,
        r#"{"data":{"id":"iam-review-iam-role-save-key-1","status":"pending","message":"Different message.","roleId":"custom_fields","revision":1,"affected":[]}}"#,
        r#"{"data":{"id":"iam-review-iam-role-save-key-1","status":"pending","message":"Submitted for independent review.","roleId":"employee","revision":1,"affected":[]}}"#,
        r#"{"data":{"id":"iam-review-iam-role-save-key-1","status":"pending","message":"Submitted for independent review.","roleId":"custom_fields","revision":0,"affected":[]}}"#,
        r#"{"data":{"id":"iam-review-iam-role-save-key-1","status":"pending","message":"Submitted for independent review.","roleId":"custom_fields","revision":1}}"#,
    ];
    for body in save_bodies {
        let rec = Rec::posting(200, body);
        let port = http(rec);
        assert!(matches!(
            run(port.save_iam_role(&draft, "iam-role-save-key-1"))
                .expect_err("mismatched role save receipt must fail"),
            AdminError::Unavailable(_)
        ));
    }
    let wrong_review = r#"{"data":{"id":"iam-review-role-1","status":"pending","message":"Submitted for independent review.","roleId":"custom_fields","revision":1,"affected":[]}}"#;
    let port = http(Rec::posting(200, wrong_review));
    assert_eq!(
        run(port.save_iam_role(&draft, "iam-role-save-key-1"))
            .expect_err("wrong review id must fail"),
        AdminError::Unavailable("iam role save review mismatch".into())
    );
    let review = IamReviewDraft {
        expected_version: 1,
        decision: IamReviewDecision::Approve,
        reason: "Independently reviewed and approved".into(),
    };
    let review_bodies = [
        r#"{"data":{"id":"iam-review-other","status":"approved"}}"#,
        r#"{"data":{"id":"iam-review-role-1","status":"rejected"}}"#,
        r#"{"data":{"id":"iam-review-role-1","status":"pending"}}"#,
    ];
    for body in review_bodies {
        let rec = Rec::posting(200, body);
        let port = http(rec);
        assert!(matches!(
            run(port.decide_iam_review("iam-review-role-1", &review, "iam-review-key-1"))
                .expect_err("mismatched review receipt must fail"),
            AdminError::Unavailable(_)
        ));
    }
    let rec = Rec::posting(403, DENIED_BODY);
    let port = http(rec);
    assert_eq!(
        run(port.save_iam_role(&draft, "iam-role-save-key-1"))
            .expect_err("denied role save must fail"),
        AdminError::Forbidden
    );
    let rec = Rec::posting(403, DENIED_BODY);
    let port = http(rec);
    assert_eq!(
        run(port.decide_iam_review("iam-review-role-1", &review, "iam-review-key-1"))
            .expect_err("denied review decide must fail"),
        AdminError::Forbidden
    );
}

#[test]
fn iam_role_helpers_gate_by_permission_scope_and_state() {
    let denied = Access {
        iam_roles_manage: false,
        iam_review: false,
        ..Access::none()
    };
    let note = iam_role_save_note(&denied, "holding").expect("save permission note");
    assert!(note.contains("iam.roles.manage"), "{note}");
    let review_note = iam_review_note(&denied).expect("review permission note");
    assert!(review_note.contains("iam.review"), "{review_note}");
    let allowed = Access {
        iam_roles_manage: true,
        iam_review: true,
        ..Access::none()
    };
    assert!(iam_role_save_note(&allowed, "branch").is_some());
    assert_eq!(iam_role_save_note(&allowed, "holding"), None);
    assert_eq!(iam_review_note(&allowed), None);
    assert_eq!(
        iam_role_list(" people.read, people.write , people.read ", false),
        Some(vec![
            "people.read".to_owned(),
            "people.write".to_owned()
        ])
    );
    assert_eq!(iam_role_list("", true), Some(Vec::new()));
    assert_eq!(iam_role_list("", false), None);
    assert_eq!(iam_role_list("people.read,,people.write", false), None);
    assert!(iam_role_save_ready(
        "",
        "Field coordinators",
        "0",
        "people.read",
        "",
        "holding",
        "Field coordinators need people reads",
    ));
    assert!(!iam_role_save_ready(
        "",
        "Field coordinators",
        "2",
        "people.read",
        "",
        "holding",
        "Field coordinators need people reads",
    ));
    assert!(!iam_role_save_ready(
        "employee",
        "Field coordinators",
        "1",
        "people.read",
        "",
        "holding",
        "Field coordinators need people reads",
    ));
    assert!(!iam_role_save_ready(
        "",
        "Field coordinators",
        "0",
        "people.read",
        "",
        "platform",
        "Field coordinators need people reads",
    ));
    assert!(!iam_role_save_ready(
        "",
        "Field coordinators",
        "0",
        "people.read",
        "",
        "holding",
        "no",
    ));
    let draft = iam_role_save_draft(
        " custom_fields ",
        " Field coordinators ",
        " 2 ",
        "people.read",
        "people.read",
        "holding",
        "  Field coordinators need people reads  ",
    )
    .expect("role draft");
    assert_eq!(draft.id.as_deref(), Some("custom_fields"));
    assert_eq!(draft.name, "Field coordinators");
    assert_eq!(draft.reason, "Field coordinators need people reads");
    assert_eq!(iam_role_save_key(&draft), iam_role_save_key(&draft));
    let other = IamRoleDraft {
        reason: "A different reviewed reason".into(),
        ..draft.clone()
    };
    assert_ne!(iam_role_save_key(&draft), iam_role_save_key(&other));
    assert!(iam_review_ready(
        "iam-review-role-1",
        "1",
        "Independently reviewed and approved",
    ));
    assert!(!iam_review_ready("iam-review-role-1", "0", "Independently reviewed"));
    assert!(!iam_review_ready("", "1", "Independently reviewed and approved"));
    assert!(!iam_review_ready("iam-review-role-1", "1", "no"));
    let review = IamReviewDraft {
        expected_version: 1,
        decision: IamReviewDecision::Approve,
        reason: "Independently reviewed and approved".into(),
    };
    assert_eq!(iam_review_key("iam-review-role-1", &review), iam_review_key("iam-review-role-1", &review));
    let reject = IamReviewDraft {
        decision: IamReviewDecision::Reject,
        ..review.clone()
    };
    assert_ne!(
        iam_review_key("iam-review-role-1", &review),
        iam_review_key("iam-review-role-1", &reject)
    );
    assert_eq!(IamReviewDecision::parse(" approve "), Some(IamReviewDecision::Approve));
    assert_eq!(IamReviewDecision::parse("sideways"), None);
    let save_line = iam_role_save_line(&IamRoleSaveReceipt {
        review_id: "iam-review-role-1".into(),
        role_id: "custom_fields".into(),
        revision: 1,
    });
    assert!(save_line.contains("custom_fields"), "{save_line}");
    assert!(save_line.contains("iam-review-role-1"), "{save_line}");
    assert!(save_line.contains("pending independent review"), "{save_line}");
    assert_eq!(
        iam_review_line(&IamReviewReceipt {
            id: "iam-review-role-1".into(),
            status: "approved".into(),
        }),
        "Review iam-review-role-1 approved."
    );
}

#[test]
fn mock_iam_role_commands_fail_closed() {
    let draft = sample_iam_role_draft();
    assert!(matches!(
        run(Mock.save_iam_role(&draft, "iam-role-save-key-1"))
            .expect_err("mock role save must fail closed"),
        AdminError::Unavailable(_)
    ));
    let review = IamReviewDraft {
        expected_version: 1,
        decision: IamReviewDecision::Approve,
        reason: "Independently reviewed and approved".into(),
    };
    assert!(matches!(
        run(Mock.decide_iam_review("iam-review-role-1", &review, "iam-review-key-1"))
            .expect_err("mock review decide must fail closed"),
        AdminError::Unavailable(_)
    ));
}

#[test]
fn http_iam_user_validation_fails_without_transport() {
    let long_reason = "r".repeat(1001);
    let version_cases: Vec<(&str, i64, &str, &str, AdminError)> = vec![
        (
            "",
            4,
            "Suspend this account",
            "iam-user-suspend-key-1",
            AdminError::Invalid("user id is required".into()),
        ),
        (
            "bad user",
            4,
            "Suspend this account",
            "iam-user-suspend-key-1",
            AdminError::Invalid("user id is invalid".into()),
        ),
        (
            "u-target",
            0,
            "Suspend this account",
            "iam-user-suspend-key-1",
            AdminError::Invalid("member version must be positive".into()),
        ),
        (
            "u-target",
            1_000_000_001,
            "Suspend this account",
            "iam-user-suspend-key-1",
            AdminError::Invalid("member version must be positive".into()),
        ),
        (
            "u-target",
            4,
            "ab",
            "iam-user-suspend-key-1",
            AdminError::Invalid("Provide an IAM user access reason.".into()),
        ),
        (
            "u-target",
            4,
            &long_reason,
            "iam-user-suspend-key-1",
            AdminError::Invalid("Provide an IAM user access reason.".into()),
        ),
        (
            "u-target",
            4,
            "bad\u{0007}reason",
            "iam-user-suspend-key-1",
            AdminError::Invalid("Provide an IAM user access reason.".into()),
        ),
        (
            "u-target",
            4,
            "Suspend this account",
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (user, version, reason, key, want) in version_cases {
        let rec = Rec::posting(200, IAM_USER_SUSPEND_BODY);
        let port = http(rec.clone());
        assert_eq!(
            run(port.suspend_iam_user(user, version, reason, key))
                .expect_err("invalid suspend must fail"),
            want
        );
        assert_eq!(
            run(port.restore_iam_user(user, version, reason, key))
                .expect_err("invalid restore must fail"),
            want
        );
        assert!(rec.calls().is_empty());
    }
    let rec = Rec::posting(200, IAM_USER_SESSIONS_BODY);
    let port = http(rec.clone());
    assert_eq!(
        run(port.revoke_iam_user_sessions("", "iam-user-sessions-key-1"))
            .expect_err("empty user sessions must fail"),
        AdminError::Invalid("user id is required".into())
    );
    assert_eq!(
        run(port.revoke_iam_user_sessions("u-target", "bad key 1234"))
            .expect_err("bad key sessions must fail"),
        AdminError::Invalid("valid command key is required".into())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::posting(200, IAM_USER_SUSPEND_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.suspend_iam_user(
            "u-target",
            4,
            "Suspend this account",
            "iam-user-suspend-key-1",
        ))
        .expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_iam_user_errors_and_mismatches_fail_closed() {
    let port = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(port.suspend_iam_user(
            "u-target",
            4,
            "Suspend this account",
            "iam-user-suspend-key-1",
        ))
        .expect_err("forbidden suspend must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::posting(409, CONFLICT_BODY));
    assert_eq!(
        run(port.restore_iam_user(
            "u-target",
            7,
            "Restore this account",
            IAM_USER_RESTORE_KEY,
        ))
        .expect_err("conflicting restore must fail"),
        AdminError::Conflict("Use the current session version.".into())
    );
    let cases: Vec<(&str, AdminError)> = vec![
        (
            r#"{"data":{"suspended":false}}"#,
            AdminError::Unavailable("iam user suspend receipt mismatch".into()),
        ),
        (
            r#"{"data":{}}"#,
            AdminError::Unavailable("iam user suspend receipt mismatch".into()),
        ),
    ];
    for (body, want) in cases {
        let port = http(Rec::posting(200, body));
        assert_eq!(
            run(port.suspend_iam_user(
                "u-target",
                4,
                "Suspend this account",
                "iam-user-suspend-key-1",
            ))
            .expect_err("bad suspend receipt must fail"),
            want
        );
    }
    let restore_cases: Vec<(&str, AdminError)> = vec![
        (
            r#"{"data":{"id":"iam-review-other-key","status":"pending","message":"Submitted for independent review."}}"#,
            AdminError::Unavailable("iam user restore review mismatch".into()),
        ),
        (
            r#"{"data":{"id":"iam-review-iam-user-restore-key-1","status":"approved","message":"Submitted for independent review."}}"#,
            AdminError::Unavailable("iam user restore status mismatch".into()),
        ),
        (
            r#"{"data":{"id":"iam-review-iam-user-restore-key-1","status":"pending","message":"Done."}}"#,
            AdminError::Unavailable("iam user restore message mismatch".into()),
        ),
        (
            r#"{"data":{"id":"iam-review-iam-user-restore-key-1"}}"#,
            AdminError::Unavailable("malformed iam user access change row".into()),
        ),
    ];
    for (body, want) in restore_cases {
        let port = http(Rec::posting(200, body));
        assert_eq!(
            run(port.restore_iam_user(
                "u-target",
                7,
                "Restore this account",
                IAM_USER_RESTORE_KEY,
            ))
            .expect_err("bad restore receipt must fail"),
            want
        );
    }
    let sessions_cases: Vec<(&str, AdminError)> = vec![
        (
            r#"{"data":{"revoked":4097,"message":"Company sessions revoked. The user must sign in again."}}"#,
            AdminError::Unavailable("iam user sessions receipt mismatch".into()),
        ),
        (
            r#"{"data":{"revoked":3,"message":"Done."}}"#,
            AdminError::Unavailable("iam user sessions message mismatch".into()),
        ),
        (
            r#"{"data":{"revoked":3}}"#,
            AdminError::Unavailable("malformed iam user access change row".into()),
        ),
    ];
    for (body, want) in sessions_cases {
        let port = http(Rec::posting(200, body));
        assert_eq!(
            run(port.revoke_iam_user_sessions("u-target", "iam-user-sessions-key-1"))
                .expect_err("bad sessions receipt must fail"),
            want
        );
    }
}

#[test]
fn iam_user_helpers_gate_by_platform_admin_and_keys_are_deterministic() {
    let note = "Your role can view IAM assignments but cannot change user access. Suspending a user, proposing a restore and revoking company sessions need the platform_admin role.";
    for role in [None, Some("viewer"), Some("platform_auditor"), Some("holding_owner"), Some("admin")] {
        let access = Access {
            role: role.map(ToOwned::to_owned),
            ..Access::none()
        };
        assert!(!access.can_platform_iam_manage(), "{role:?}");
        assert_eq!(iam_user_note(&access).as_deref(), Some(note), "{role:?}");
    }
    let manage = Access {
        role: Some("platform_admin".to_owned()),
        ..Access::none()
    };
    assert!(manage.can_platform_iam_manage());
    assert_eq!(iam_user_note(&manage), None);
    assert!(iam_user_id_ready("u-target"));
    assert!(iam_user_id_ready(" user-1:x.y_z "));
    assert!(!iam_user_id_ready(""));
    assert!(!iam_user_id_ready("bad user"));
    assert_eq!(iam_user_version(" 4 "), Some(4));
    assert_eq!(iam_user_version("0"), None);
    assert_eq!(iam_user_version("1000000001"), None);
    assert_eq!(iam_user_version("four"), None);
    assert_eq!(iam_user_version(""), None);
    let rows = iam_user_rows(&sample_iam_workspace());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "u-target");
    assert_eq!(rows[0].title, "u-target");
    assert_eq!(rows[0].sub, "1 assignment");
    assert_eq!(rows[1].id, "u-old");
    let suspend_key = iam_user_suspend_key("u-target", 4, "Suspend this account");
    assert!(erpx_client::wire::valid_command_key(&suspend_key));
    assert_eq!(suspend_key, iam_user_suspend_key("u-target", 4, "  Suspend this account  "));
    assert_ne!(suspend_key, iam_user_restore_key("u-target", 4, "Suspend this account"));
    assert_ne!(suspend_key, iam_user_suspend_key("u-target", 5, "Suspend this account"));
    assert_ne!(suspend_key, iam_user_suspend_key("u-other", 4, "Suspend this account"));
    assert_ne!(suspend_key, iam_user_suspend_key("u-target", 4, "Different reason here"));
    let restore_key = iam_user_restore_key("u-target", 7, "Restore this account");
    assert!(erpx_client::wire::valid_command_key(&restore_key));
    assert_ne!(restore_key, iam_user_restore_key("u-target", 8, "Restore this account"));
    let sessions_key = iam_user_sessions_key("u-target");
    assert!(erpx_client::wire::valid_command_key(&sessions_key));
    assert_eq!(sessions_key, iam_user_sessions_key(" u-target "));
    assert_ne!(sessions_key, iam_user_sessions_key("u-other"));
    assert_ne!(sessions_key, suspend_key);
    assert_eq!(
        iam_user_change_line(&IamUserChange::Suspended {
            user_id: "u-target".into()
        }),
        "User u-target suspended."
    );
    assert_eq!(
        iam_user_change_line(&IamUserChange::RestoreProposed {
            user_id: "u-target".into(),
            review_id: "iam-review-k1".into(),
        }),
        "Restore proposed — review iam-review-k1 is pending independent review."
    );
    assert_eq!(
        iam_user_change_line(&IamUserChange::SessionsRevoked {
            user_id: "u-target".into(),
            revoked: 3,
        }),
        "Revoked 3 company sessions. The user must sign in again."
    );
    assert_eq!(
        run(Mock.suspend_iam_user(
            "u-target",
            4,
            "Suspend this account",
            "iam-user-suspend-key-1",
        ))
        .expect_err("mock suspend must fail closed"),
        AdminError::Unavailable("iam user suspend is not available in this workspace.".into())
    );
    assert_eq!(
        run(Mock.restore_iam_user(
            "u-target",
            7,
            "Restore this account",
            IAM_USER_RESTORE_KEY,
        ))
        .expect_err("mock restore must fail closed"),
        AdminError::Unavailable("iam user restore is not available in this workspace.".into())
    );
    assert_eq!(
        run(Mock.revoke_iam_user_sessions("u-target", "iam-user-sessions-key-1"))
            .expect_err("mock sessions must fail closed"),
        AdminError::Unavailable(
            "iam user sessions revoke is not available in this workspace.".into()
        )
    );
}

const READINESS_KEY: &str = "readiness-cmd-key-0001";
const READINESS_REASON: &str = "Submit the legal release for independent review";

fn readiness_gates_json(all_passed: bool) -> String {
    let mut parts = Vec::new();
    for (id, permission) in ReadinessScope::Legal.criteria() {
        if all_passed {
            parts.push(format!(
                r#"{{"id":"{id}","label":"{id} label","owner":"Legal owner","permission":"{permission}","state":"passed","reviewerId":"reviewer-1","reason":"Independently reviewed and passed","reviewedAt":1730001000000}}"#
            ));
        } else {
            parts.push(format!(
                r#"{{"id":"{id}","label":"{id} label","owner":"Legal owner","permission":"{permission}","state":"pending","reviewerId":null,"reason":null,"reviewedAt":null}}"#
            ));
        }
    }
    parts.join(",")
}

fn readiness_evidence_json() -> String {
    let mut parts = Vec::new();
    for (id, _) in ReadinessScope::Legal.criteria() {
        parts.push(format!(
            r#"{{"criterionId":"{id}","summary":"Reviewed evidence for this criterion","files":[{{"reference":"files/{id}.pdf","sha256":"{DIGEST}"}}]}}"#
        ));
    }
    parts.join(",")
}

fn readiness_body(with_release: bool) -> String {
    let release = if with_release {
        format!(
            r#"{{"id":"rel-1","version":2,"requestedBy":"requester-1","reason":"{READINESS_REASON}","scopeVersion":"legal-th-operations-v1","softwareVersion":"rel-1","configurationRevision":3,"setupVersion":2,"evidenceSha256":"{DIGEST}","evidence":[{}],"revokedAt":null,"createdAt":1730000000000}}"#,
            readiness_evidence_json()
        )
    } else {
        "null".to_owned()
    };
    format!(
        r#"{{"data":{{"state":"pending","inputs":{{"scopeVersion":"legal-th-operations-v1","softwareVersion":"rel-1","configurationRevision":3,"setupVersion":2,"setupAccepted":true,"establishmentCount":1,"currencyCompatible":true}},"release":{release},"gates":[{}],"blockers":["No release has been submitted for independent review."]}},"context":{{"userId":"reviewer-1","role":"holding_owner","permissions":["organization.manage","legal.manage"]}}}}"#,
        readiness_gates_json(false)
    )
}

fn sample_readiness_workspace() -> ReadinessWorkspace {
    ReadinessWorkspace {
        state: "pending".into(),
        inputs: ReadinessInputs {
            scope_version: "legal-th-operations-v1".into(),
            software_version: "rel-1".into(),
            configuration_revision: 3,
            setup_version: 2,
            setup_accepted: true,
            establishment_count: 1,
            currency_compatible: true,
        },
        release: None,
        gates: ReadinessScope::Legal
            .criteria()
            .iter()
            .map(|(id, permission)| ReadinessGate {
                id: (*id).to_owned(),
                label: format!("{id} label"),
                owner: "Legal owner".into(),
                permission: (*permission).to_owned(),
                state: "pending".into(),
                reviewer_id: None,
                reason: None,
                reviewed_at: None,
            })
            .collect(),
        blockers: vec!["No release has been submitted for independent review.".into()],
        can_submit: true,
        permissions: vec!["organization.manage".into(), "legal.manage".into()],
        current_user_id: Some("reviewer-1".into()),
    }
}

fn sample_readiness_submit() -> ReadinessSubmitDraft {
    ReadinessSubmitDraft {
        scope: ReadinessScope::Legal,
        software_version: "rel-1".into(),
        expected_configuration_revision: 3,
        expected_setup_version: 2,
        reason: READINESS_REASON.into(),
        evidence: ReadinessScope::Legal
            .criteria()
            .iter()
            .map(|(id, _)| ReadinessEvidenceEntry {
                criterion_id: (*id).to_owned(),
                summary: "Reviewed evidence for this criterion".into(),
                files: vec![ReadinessEvidenceFile {
                    reference: format!("files/{id}.pdf"),
                    sha256: DIGEST.into(),
                }],
            })
            .collect(),
    }
}

#[test]
fn http_get_readiness_workspace_reads_pending_without_release() {
    let rec = Rec::new(200, &readiness_body(false));
    let port = http(rec.clone());
    let page = run(port.get_readiness_workspace()).expect("readiness workspace");
    assert_eq!(page.state, "pending");
    assert!(page.release.is_none());
    assert_eq!(page.gates.len(), 7);
    assert_eq!(page.gates[0].id, "legal_workflows");
    assert_eq!(page.gates[0].permission, "legal.manage");
    assert_eq!(page.blockers.len(), 1);
    assert!(page.can_submit);
    assert_eq!(page.current_user_id.as_deref(), Some("reviewer-1"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness/releases"
    );
}

#[test]
fn http_get_readiness_workspace_reads_release_evidence_and_passed_gate() {
    let mut body = readiness_body(true);
    body = body.replace(
        &readiness_gates_json(false),
        &readiness_gates_json(true),
    );
    let rec = Rec::new(200, &body);
    let port = http(rec);
    let page = run(port.get_readiness_workspace()).expect("readiness with release");
    let release = page.release.expect("release row");
    assert_eq!(release.id, "rel-1");
    assert_eq!(release.version, 2);
    assert_eq!(release.requested_by, "requester-1");
    assert_eq!(release.evidence.len(), 7);
    assert_eq!(release.evidence[0].criterion_id, "legal_workflows");
    assert_eq!(release.evidence[0].files[0].sha256, DIGEST);
    assert_eq!(page.gates[0].state, "passed");
    assert_eq!(page.gates[0].reviewer_id.as_deref(), Some("reviewer-1"));
    assert_eq!(page.gates[0].reviewed_at, Some(1730001000000));
}

#[test]
fn http_readiness_workspace_rejects_bad_shapes_without_fabricating_rows() {
    let unknown_scope = readiness_body(false).replace("legal-th-operations-v1", "other-scope");
    let wrong_permission =
        readiness_body(false).replace(r#""permission":"legal.manage""#, r#""permission":"pms.approve""#);
    let missing_context = readiness_body(false).replace(
        r#""context":{"userId":"reviewer-1","role":"holding_owner","permissions":["organization.manage","legal.manage"]}"#,
        r#""context":{}"#,
    );
    let mut short_evidence = readiness_body(true);
    short_evidence = short_evidence.replace(&readiness_evidence_json(), "[]");
    for body in [unknown_scope, wrong_permission, missing_context, short_evidence] {
        let rec = Rec::new(200, &body);
        let port = http(rec);
        let error = run(port.get_readiness_workspace()).expect_err("malformed readiness");
        assert!(
            matches!(error, AdminError::Unavailable(_)),
            "expected unavailable, got {error:?} for {body}"
        );
    }
    let denied = Rec::new(403, &DENIED_BODY.replace("PERMISSION_REQUIRED", "REVIEW_ASSIGNMENT_REQUIRED"));
    let error = run(http(denied).get_readiness_workspace()).expect_err("denied readiness");
    assert_eq!(error, AdminError::Forbidden);
}

#[test]
fn http_submit_readiness_posts_and_parses() {
    let rec = Rec::posting(200, r#"{"data":{"id":"rel-9","version":1,"state":"pending"}}"#);
    let port = http(rec.clone());
    let draft = sample_readiness_submit();
    let receipt = run(port.submit_readiness_release(&draft, READINESS_KEY)).expect("submit");
    assert_eq!(receipt.id, "rel-9");
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.state, "pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains("\"scopeVersion\":\"legal-th-operations-v1\""));
    assert!(calls[0].0.contains("\"softwareVersion\":\"rel-1\""));
    assert!(calls[0].0.contains("\"expectedConfigurationRevision\":3"));
    assert!(calls[0].0.contains("\"expectedSetupVersion\":2"));
    assert!(calls[0].0.contains("\"criterionId\":\"legal_ai\""));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness/releases"
    );
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == READINESS_KEY));
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "content-type" && value == "application/json"));
}

#[test]
fn http_submit_readiness_replay_posts_identical_body_and_key() {
    let rec = Rec::posting(200, r#"{"data":{"id":"rel-9","version":1,"state":"pending"}}"#);
    let port = http(rec.clone());
    let draft = sample_readiness_submit();
    let first = run(port.submit_readiness_release(&draft, READINESS_KEY)).expect("first");
    let second = run(port.submit_readiness_release(&draft, READINESS_KEY)).expect("replay");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(readiness_submit_key(&draft), readiness_submit_key(&draft));
}

#[test]
fn http_review_readiness_posts_and_parses() {
    let rec = Rec::posting(
        200,
        r#"{"data":{"id":"rel-1","version":3,"criterionId":"legal_ai","state":"passed"}}"#,
    );
    let port = http(rec.clone());
    let draft = ReadinessReviewDraft {
        expected_version: 2,
        criterion_id: "legal_ai".into(),
        state: ReadinessReviewState::Passed,
        reason: "Independently reviewed and passed".into(),
    };
    let receipt = run(port.review_readiness_release("rel-1", &draft, READINESS_KEY)).expect("review");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.criterion_id, "legal_ai");
    assert_eq!(receipt.state, "passed");
    assert_eq!(readiness_review_key("rel-1", &draft), readiness_review_key("rel-1", &draft));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains("\"expectedVersion\":2"));
    assert!(calls[0].0.contains("\"criterionId\":\"legal_ai\""));
    assert!(calls[0].0.contains("\"state\":\"passed\""));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness/releases/rel-1/review"
    );
}

#[test]
fn http_revoke_readiness_posts_and_parses() {
    let rec = Rec::posting(200, r#"{"data":{"id":"rel-1","version":3,"state":"pending"}}"#);
    let port = http(rec.clone());
    let draft = ReadinessRevokeDraft {
        expected_version: 2,
        reason: "Release withdrawn after a configuration change".into(),
    };
    let receipt = run(port.revoke_readiness_release("rel-1", &draft, READINESS_KEY)).expect("revoke");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.state, "pending");
    assert_eq!(readiness_revoke_key("rel-1", &draft), readiness_revoke_key("rel-1", &draft));
    let calls = rec.calls();
    assert!(calls[0].0.contains("\"expectedVersion\":2"));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness/releases/rel-1/revoke"
    );
}

#[test]
fn http_readiness_validation_fails_without_transport() {
    let rec = Rec::posting(200, r#"{"data":{"id":"rel-1","version":1,"state":"pending"}}"#);
    let port = http(rec.clone());
    let mut missing = sample_readiness_submit();
    missing.evidence.pop();
    let mut bad_sha = sample_readiness_submit();
    bad_sha.evidence[0].files[0].sha256 = "not-a-sha".into();
    let mut short_reason = sample_readiness_submit();
    short_reason.reason = "no".into();
    let bad_review = ReadinessReviewDraft {
        expected_version: 2,
        criterion_id: "unknown_criterion".into(),
        state: ReadinessReviewState::Passed,
        reason: "Independently reviewed and passed".into(),
    };
    let stale_review = ReadinessReviewDraft {
        expected_version: 0,
        criterion_id: "legal_ai".into(),
        state: ReadinessReviewState::Passed,
        reason: "Independently reviewed and passed".into(),
    };
    for error in [
        run(port.submit_readiness_release(&missing, READINESS_KEY)).expect_err("missing evidence"),
        run(port.submit_readiness_release(&bad_sha, READINESS_KEY)).expect_err("bad sha"),
        run(port.submit_readiness_release(&short_reason, READINESS_KEY)).expect_err("short reason"),
        run(port.review_readiness_release("rel-1", &bad_review, READINESS_KEY)).expect_err("bad criterion"),
        run(port.review_readiness_release("rel-1", &stale_review, READINESS_KEY)).expect_err("stale"),
        run(port.revoke_readiness_release("rel-1", &ReadinessRevokeDraft { expected_version: 2, reason: "no".into() }, READINESS_KEY)).expect_err("revoke reason"),
        run(port.submit_readiness_release(&sample_readiness_submit(), "bad key")).expect_err("bad key"),
    ] {
        assert!(matches!(error, AdminError::Invalid(_)), "expected invalid, got {error:?}");
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn http_readiness_errors_and_mismatches_are_typed() {
    let conflict = Rec::posting(409, r#"{"error":{"code":"IDEMPOTENCY_CONFLICT","message":"conflicting command"}}"#);
    let draft = ReadinessRevokeDraft {
        expected_version: 2,
        reason: "Release withdrawn after a configuration change".into(),
    };
    let error = run(http(conflict).revoke_readiness_release("rel-1", &draft, READINESS_KEY))
        .expect_err("conflict");
    assert!(matches!(error, AdminError::Conflict(_)), "got {error:?}");
    let mismatch = Rec::posting(200, r#"{"data":{"id":"rel-1","version":9,"state":"pending"}}"#);
    let error = run(http(mismatch).revoke_readiness_release("rel-1", &draft, READINESS_KEY))
        .expect_err("mismatch");
    assert!(matches!(error, AdminError::Unavailable(_)), "got {error:?}");
    let forbidden = Rec::posting(403, DENIED_BODY);
    let error = run(http(forbidden).submit_readiness_release(&sample_readiness_submit(), READINESS_KEY))
        .expect_err("forbidden");
    assert_eq!(error, AdminError::Forbidden);
}

#[test]
fn mock_readiness_reads_and_commands_fail_closed() {
    assert_eq!(
        run(Mock.get_readiness_workspace()).expect_err("mock readiness"),
        AdminError::Unavailable("business readiness is not available in this workspace.".into())
    );
    assert!(matches!(
        run(Mock.submit_readiness_release(&sample_readiness_submit(), READINESS_KEY)),
        Err(AdminError::Unavailable(_))
    ));
    assert!(matches!(
        run(Mock.review_readiness_release(
            "rel-1",
            &ReadinessReviewDraft {
                expected_version: 1,
                criterion_id: "legal_ai".into(),
                state: ReadinessReviewState::Passed,
                reason: READINESS_REASON.into(),
            },
            READINESS_KEY,
        )),
        Err(AdminError::Unavailable(_))
    ));
    assert!(matches!(
        run(Mock.revoke_readiness_release(
            "rel-1",
            &ReadinessRevokeDraft {
                expected_version: 1,
                reason: READINESS_REASON.into(),
            },
            READINESS_KEY,
        )),
        Err(AdminError::Unavailable(_))
    ));
}

#[test]
fn readiness_helpers_gate_by_role_and_state() {
    let mut workspace = sample_readiness_workspace();
    workspace.release = Some(ReadinessRelease {
        id: "rel-1".into(),
        version: 2,
        requested_by: "requester-1".into(),
        reason: READINESS_REASON.into(),
        scope_version: "legal-th-operations-v1".into(),
        software_version: "rel-1".into(),
        configuration_revision: 3,
        setup_version: 2,
        evidence_sha256: DIGEST.into(),
        evidence: Vec::new(),
        revoked_at: None,
        created_at: 1730000000000,
    });
    assert_eq!(readiness_review_note(&workspace, &workspace.gates[4]), None);
    workspace.permissions = vec!["organization.manage".into()];
    let note = readiness_review_note(&workspace, &workspace.gates[4]).expect("gate permission");
    assert!(note.contains("legal.manage"), "{note}");
    workspace.permissions = vec!["legal.manage".into()];
    workspace.current_user_id = Some("requester-1".into());
    let note = readiness_review_note(&workspace, &workspace.gates[4]).expect("independent");
    assert!(note.contains("independent"), "{note}");
    assert_eq!(readiness_submit_note(true), None);
    assert!(readiness_submit_note(false).is_some());
    assert!(readiness_revoke_note(true, workspace.release.as_ref()).is_none());
    assert!(readiness_revoke_note(true, None).is_some());
}

fn sample_invitation() -> AccountInvitation {
    AccountInvitation {
        id: "invite-1".into(),
        person_id: "person-1".into(),
        email: "person1@example.test".into(),
        status: "pending".into(),
        expires_at: 1730600000000,
        delivery_state: Some("failed".into()),
        attempts: Some(2),
        error: Some("SMTP_DOWN".into()),
        sent_at: Some(1730001000000),
    }
}

const INVITATIONS_BODY: &str = r#"{"invitations":[{"id":"invite-1","person_id":"person-1","email":"person1@example.test","status":"pending","expires_at":1730600000000,"delivery_state":"failed","attempts":2,"error":"SMTP_DOWN","sent_at":1730001000000},{"id":"invite-2","person_id":"person-2","email":"person2@example.test","status":"accepted","expires_at":1730600000000,"delivery_state":null,"attempts":null,"error":null,"sent_at":null}]}"#;

#[test]
fn http_get_account_invitations_reads_list() {
    let rec = Rec::new(200, INVITATIONS_BODY);
    let port = http(rec.clone());
    let got = run(port.get_account_invitations()).expect("account invitations");
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], sample_invitation());
    assert_eq!(got[1].status, "accepted");
    assert_eq!(got[1].delivery_state, None);
    assert_eq!(got[1].attempts, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/account/invitations"
    );
}

#[test]
fn http_account_invitations_empty_list_is_ready() {
    let port = http(Rec::new(200, r#"{"invitations":[]}"#));
    let got = run(port.get_account_invitations()).expect("empty invitations");
    assert!(got.is_empty());
}

#[test]
fn http_account_invitations_rejects_bad_shapes_without_fabricating_rows() {
    for body in [
        "{}",
        r#"{"invitations":{}}"#,
        r#"{"invitations":[{"id":"invite-1"}]}"#,
        r#"{"invitations":[{"id":"invite-1","person_id":"person-1","email":"a@example.test","status":"pending","expires_at":"soon","delivery_state":null,"attempts":null,"error":null,"sent_at":null}]}"#,
        r#"{"invitations":[{"id":"invite-1","person_id":"person-1","email":"a@example.test","status":"pending","expires_at":1730600000000,"delivery_state":null,"attempts":-1,"error":null,"sent_at":null}]}"#,
        "not json",
    ] {
        let port = http(Rec::new(200, body));
        let err = run(port.get_account_invitations()).expect_err("bad invitation list must fail");
        assert!(
            matches!(err, AdminError::Unavailable(_)),
            "{body}: {err:?}"
        );
    }
    let row = r#"{"id":"invite-1","person_id":"person-1","email":"a@example.test","status":"pending","expires_at":1730600000000,"delivery_state":null,"attempts":null,"error":null,"sent_at":null}"#;
    let mut many = String::from(r#"{"invitations":["#);
    for index in 0..101 {
        if index > 0 {
            many.push(',');
        }
        many.push_str(row);
    }
    many.push_str("]}");
    let port = http(Rec::new(200, &many));
    let err = run(port.get_account_invitations()).expect_err("oversized list must fail");
    assert!(matches!(err, AdminError::Unavailable(_)), "{err:?}");
}

#[test]
fn http_account_invitations_errors_are_typed() {
    let port = http(Rec::new(403, DENIED_BODY));
    assert_eq!(
        run(port.get_account_invitations()).expect_err("denied must fail"),
        AdminError::Forbidden
    );
    let port = http(Rec::new(404, GENERIC_404_BODY));
    assert_eq!(
        run(port.get_account_invitations()).expect_err("missing must fail"),
        AdminError::NotFound
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_account_invitations()).expect_err("down must fail"),
        AdminError::Unavailable("connection refused".into())
    );
    let rec = Rec::new(200, INVITATIONS_BODY);
    let port = HttpAdminPort::new("http://127.0.0.1:4100", "", Vec::new(), rec.clone());
    assert_eq!(
        run(port.get_account_invitations()).expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
}

fn sample_invite_draft() -> InviteDraft {
    InviteDraft {
        role: " employee ".into(),
        scope: " branch ".into(),
        expires_at: " 2027-01-31 ".into(),
    }
}

const INVITE_BODY: &str = r#"{"data":{"id":"invite-9","token":"secret-token-value","reviewId":"review-9","deliveryState":"awaiting_approval","message":"Invitation prepared. Independent approval is required before email delivery.","expiresAt":1730600000000}}"#;

#[test]
fn http_invite_person_posts_grant_and_parses_receipt() {
    let rec = Rec::posting(200, INVITE_BODY);
    let port = http(rec.clone());
    let got = run(port.invite_person("person-1", &sample_invite_draft(), "invite-key-1"))
        .expect("invite person");
    assert_eq!(
        got,
        InviteReceipt {
            invitation_id: "invite-9".into(),
            review_id: "review-9".into(),
            expires_at: 1730600000000,
        }
    );
    assert!(!format!("{got:?}").contains("secret-token-value"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/directory/person-1/invite"
    );
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains(r#""role":"employee""#), "{sent}");
    assert!(sent.contains(r#""scope":"branch""#), "{sent}");
    assert!(sent.contains(r#""expiresAt":"2027-01-31""#), "{sent}");
    assert!(!sent.contains("token"), "{sent}");
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "idempotency-key" && value == "invite-key-1"));
    let replay = run(port.invite_person(
        " person-1 ",
        &InviteDraft {
            role: "employee".into(),
            scope: "branch".into(),
            expires_at: "2027-01-31".into(),
        },
        "invite-key-1",
    ))
    .expect("replayed invite");
    assert_eq!(replay, got);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}

#[test]
fn http_invite_person_validation_fails_without_transport() {
    let rec = Rec::posting(200, INVITE_BODY);
    let port = http(rec.clone());
    let cases: Vec<(&str, InviteDraft, &str, AdminError)> = vec![
        (
            "",
            sample_invite_draft(),
            "invite-key-1",
            AdminError::Invalid("id is required".into()),
        ),
        (
            "bad person!",
            sample_invite_draft(),
            "invite-key-1",
            AdminError::Invalid("id is invalid".into()),
        ),
        (
            "person-1",
            InviteDraft {
                role: "superuser".into(),
                scope: "branch".into(),
                expires_at: "2027-01-31".into(),
            },
            "invite-key-1",
            AdminError::Invalid("invite role is invalid".into()),
        ),
        (
            "person-1",
            InviteDraft {
                role: "employee".into(),
                scope: "company".into(),
                expires_at: "2027-01-31".into(),
            },
            "invite-key-1",
            AdminError::Invalid("invite scope is invalid".into()),
        ),
        (
            "person-1",
            InviteDraft {
                role: "employee".into(),
                scope: "branch".into(),
                expires_at: "2027-02-29".into(),
            },
            "invite-key-1",
            AdminError::Invalid("invite expiry must be a YYYY-MM-DD date".into()),
        ),
        (
            "person-1",
            InviteDraft {
                role: "it_admin".into(),
                scope: "branch".into(),
                expires_at: "2027-01-31".into(),
            },
            "invite-key-1",
            AdminError::Invalid("IT administrators require company scope.".into()),
        ),
        (
            "person-1",
            sample_invite_draft(),
            "bad key 1234",
            AdminError::Invalid("valid command key is required".into()),
        ),
    ];
    for (person, draft, key, want) in cases {
        let err = run(port.invite_person(person, &draft, key)).expect_err("invalid invite");
        assert_eq!(err, want, "{person} {draft:?} {key}");
    }
    let empty_slug = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "",
        Vec::new(),
        Rec::posting(200, INVITE_BODY),
    );
    assert_eq!(
        run(empty_slug.invite_person("person-1", &sample_invite_draft(), "invite-key-1"))
            .expect_err("empty slug must fail"),
        AdminError::Invalid("holding slug is required".into())
    );
    assert!(rec.calls().is_empty());
}

const INVITATION_RETRY_BODY: &str = r#"{"data":{"id":"invite-1","status":"queued"}}"#;
const INVITATION_REVOKE_BODY: &str = r#"{"data":{"id":"invite-1","status":"revoked"}}"#;

#[test]
fn http_retry_invitation_posts_empty_object_and_parses() {
    let rec = Rec::posting(200, INVITATION_RETRY_BODY);
    let port = http(rec.clone());
    let got = run(port.retry_invitation("person-1", "invite-1", "invitation-retry-key-1"))
        .expect("retry invitation");
    assert_eq!(
        got,
        InvitationReceipt {
            invitation_id: "invite-1".into(),
            status: "queued".into(),
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/directory/person-1/invitations/invite-1/retry"
    );
    assert_eq!(calls[0].0, "POST {}");
    assert!(calls[0].2.iter().any(|(name, value)| name == "idempotency-key"
        && value == "invitation-retry-key-1"));
    let replay = run(port.retry_invitation("person-1", "invite-1", "invitation-retry-key-1"))
        .expect("replayed retry");
    assert_eq!(replay, got);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}

#[test]
fn http_revoke_invitation_posts_empty_object_and_parses() {
    let rec = Rec::posting(200, INVITATION_REVOKE_BODY);
    let port = http(rec.clone());
    let got = run(port.revoke_invitation("person-1", "invite-1", "invitation-revoke-key-1"))
        .expect("revoke invitation");
    assert_eq!(
        got,
        InvitationReceipt {
            invitation_id: "invite-1".into(),
            status: "revoked".into(),
        }
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/directory/person-1/invitations/invite-1/revoke"
    );
    assert_eq!(calls[0].0, "POST {}");
    let replay = run(port.revoke_invitation("person-1", "invite-1", "invitation-revoke-key-1"))
        .expect("replayed revoke");
    assert_eq!(replay, got);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
}

#[test]
fn http_invitation_validation_and_mismatches_fail_closed() {
    let rec = Rec::posting(200, INVITATION_RETRY_BODY);
    let port = http(rec.clone());
    for (person, invitation, key) in [
        ("", "invite-1", "invitation-retry-key-1"),
        ("person-1", "", "invitation-retry-key-1"),
        ("person-1", "bad invite!", "invitation-retry-key-1"),
        ("person-1", "invite-1", "bad key 1234"),
    ] {
        let err = run(port.retry_invitation(person, invitation, key))
            .expect_err("invalid retry must fail");
        assert!(matches!(err, AdminError::Invalid(_)), "{err:?}");
        let err = run(port.revoke_invitation(person, invitation, key))
            .expect_err("invalid revoke must fail");
        assert!(matches!(err, AdminError::Invalid(_)), "{err:?}");
    }
    assert!(rec.calls().is_empty());
    let wrong_id = http(Rec::posting(
        200,
        r#"{"data":{"id":"invite-2","status":"queued"}}"#,
    ));
    assert_eq!(
        run(wrong_id.retry_invitation("person-1", "invite-1", "invitation-retry-key-1"))
            .expect_err("id mismatch must fail"),
        AdminError::Unavailable("invitation receipt id mismatch".into())
    );
    let wrong_status = http(Rec::posting(
        200,
        r#"{"data":{"id":"invite-1","status":"revoked"}}"#,
    ));
    assert_eq!(
        run(wrong_status.retry_invitation("person-1", "invite-1", "invitation-retry-key-1"))
            .expect_err("status mismatch must fail"),
        AdminError::Unavailable("invitation receipt status mismatch".into())
    );
    let bad_delivery = http(Rec::posting(
        200,
        r#"{"data":{"id":"invite-9","token":"t","reviewId":"review-9","deliveryState":"sent","message":"m","expiresAt":1730600000000}}"#,
    ));
    assert_eq!(
        run(bad_delivery.invite_person("person-1", &sample_invite_draft(), "invite-key-1"))
            .expect_err("delivery mismatch must fail"),
        AdminError::Unavailable("account invitation receipt mismatch".into())
    );
    let malformed = http(Rec::posting(
        200,
        r#"{"data":{"id":"invite-9","deliveryState":"awaiting_approval","expiresAt":1730600000000}}"#,
    ));
    assert_eq!(
        run(malformed.invite_person("person-1", &sample_invite_draft(), "invite-key-1"))
            .expect_err("malformed receipt must fail"),
        AdminError::Unavailable("malformed account invitation receipt".into())
    );
    let denied = http(Rec::posting(403, DENIED_BODY));
    assert_eq!(
        run(denied.retry_invitation("person-1", "invite-1", "invitation-retry-key-1"))
            .expect_err("denied retry must fail"),
        AdminError::Forbidden
    );
    let conflict = http(Rec::posting(
        409,
        r#"{"error":{"code":"INVITATION_DELIVERY_NOT_RETRYABLE","message":"Only a failed, current invitation can be retried."}}"#,
    ));
    assert_eq!(
        run(conflict.retry_invitation("person-1", "invite-1", "invitation-retry-key-1"))
            .expect_err("conflict retry must fail"),
        AdminError::Conflict(
            "Only a failed, current invitation can be retried.".into()
        )
    );
}

#[test]
fn mock_invitation_reads_and_commands_fail_closed() {
    let list = run(Mock.get_account_invitations()).expect_err("mock list must fail closed");
    assert!(matches!(list, AdminError::Unavailable(_)), "{list:?}");
    let sent = run(Mock.invite_person("person-1", &sample_invite_draft(), "invite-key-1"))
        .expect_err("mock invite must fail closed");
    assert!(matches!(sent, AdminError::Unavailable(_)), "{sent:?}");
    let retried = run(Mock.retry_invitation("person-1", "invite-1", "invitation-retry-key-1"))
        .expect_err("mock retry must fail closed");
    assert!(matches!(retried, AdminError::Unavailable(_)), "{retried:?}");
    let revoked =
        run(Mock.revoke_invitation("person-1", "invite-1", "invitation-revoke-key-1"))
            .expect_err("mock revoke must fail closed");
    assert!(matches!(revoked, AdminError::Unavailable(_)), "{revoked:?}");
}

#[test]
fn invitation_helpers_gate_by_owner_manage_and_state() {
    let viewer = Access {
        iam_manage: true,
        role: Some("viewer".into()),
        ..Access::none()
    };
    let view_note = invitation_note(&viewer).expect("viewer must be gated");
    assert!(view_note.contains("holding owner"), "{view_note}");
    let owner = Access {
        role: Some("holding_owner".into()),
        ..Access::none()
    };
    assert_eq!(invitation_note(&owner), None);
    let manage_note = invitation_manage_note(&owner).expect("owner without manage must be gated");
    assert!(manage_note.contains("iam.manage"), "{manage_note}");
    let mut failed_pending = sample_invitation();
    assert_eq!(
        invitation_retry_note(&owner, &failed_pending),
        Some(manage_note.clone())
    );
    assert_eq!(
        invitation_revoke_note(&owner, &failed_pending),
        Some(manage_note)
    );
    let manager = Access {
        iam_manage: true,
        role: Some("holding_owner".into()),
        ..Access::none()
    };
    assert_eq!(invitation_manage_note(&manager), None);
    assert_eq!(invitation_retry_note(&manager, &failed_pending), None);
    assert_eq!(invitation_revoke_note(&manager, &failed_pending), None);
    failed_pending.delivery_state = Some("queued".into());
    let retry_note = invitation_retry_note(&manager, &failed_pending).expect("queued delivery");
    assert!(retry_note.contains("failed"), "{retry_note}");
    assert_eq!(invitation_revoke_note(&manager, &failed_pending), None);
    let accepted = AccountInvitation {
        status: "accepted".into(),
        delivery_state: None,
        attempts: None,
        ..sample_invitation()
    };
    let retry_note = invitation_retry_note(&manager, &accepted).expect("accepted retry");
    assert!(retry_note.contains("pending"), "{retry_note}");
    let revoke_note = invitation_revoke_note(&manager, &accepted).expect("accepted revoke");
    assert!(revoke_note.contains("pending"), "{revoke_note}");
    let row = invitation_row(&sample_invitation());
    assert_eq!(row.title, "person1@example.test");
    assert_eq!(row.sub, "pending · failed");
    assert_eq!(row.amount, "2 attempts");
    let rows = invitation_rows(&[sample_invitation(), accepted]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].sub, "accepted");
    assert!(invite_ready("person-1", "employee", "branch", "2027-01-31"));
    assert!(invite_ready("person-1", "employee", "branch", "2028-02-29"));
    assert!(!invite_ready("person-1", "employee", "branch", "2026-02-29"));
    assert!(!invite_ready("person-1", "it_admin", "branch", "2027-01-31"));
    assert!(invite_ready("person-1", "it_admin", "holding", "2027-01-31"));
    assert!(!invite_ready("bad person!", "employee", "branch", "2027-01-31"));
    let draft = invite_draft(" employee ", " branch ", " 2027-01-31 ").expect("invite draft");
    assert_eq!(draft.role, "employee");
    let key = invite_key("person-1", &draft);
    assert_eq!(key, invite_key(" person-1 ", &draft));
    assert_ne!(
        key,
        invite_key(
            "person-1",
            &invite_draft("employee", "department", "2027-01-31").expect("department draft")
        )
    );
    assert_eq!(
        invitation_retry_key("person-1", "invite-1"),
        invitation_retry_key(" person-1 ", " invite-1 ")
    );
    assert_ne!(
        invitation_retry_key("person-1", "invite-1"),
        invitation_revoke_key("person-1", "invite-1")
    );
    let receipt = InviteReceipt {
        invitation_id: "invite-9".into(),
        review_id: "review-9".into(),
        expires_at: 1730600000000,
    };
    assert_eq!(
        invite_line(&receipt),
        "Invitation invite-9 prepared — review review-9 is pending independent review."
    );
    let change = InvitationReceipt {
        invitation_id: "invite-1".into(),
        status: "queued".into(),
    };
    assert_eq!(invitation_change_line(&change), "Invitation invite-1 queued.");
}

#[test]
fn record_link_kind_identity_survives_parse_and_section_detail() {
    for kind in KINDS {
        let parsed = RecordKind::parse(kind.as_str()).expect("kind link segment must parse");
        assert_eq!(parsed, kind);
        let detail = section_detail(Some(parsed), Some("rec-1".to_owned()));
        assert_eq!(detail, Some((kind, "rec-1".to_owned())));
        assert_eq!(
            evidence_detail(parsed, "rec-1").is_some(),
            kind.evidence_kind().is_some()
        );
        if kind.evidence_kind().is_some() {
            assert_eq!(evidence_detail(parsed, "rec-1"), detail);
        }
    }
}

#[test]
fn record_link_foreign_and_incomplete_links_fail_closed() {
    for raw in [
        "",
        "agent",
        "agent_catalog",
        "invocation",
        "session",
        "AgentSession",
        "AGENT_SESSION",
        "agent_session ",
        " agent_session",
        "agent-session",
        "agent_session/extra",
        "bogus",
    ] {
        assert_eq!(RecordKind::parse(raw), None, "{raw}");
    }
    assert_eq!(section_detail(Some(RecordKind::AgentSession), None), None);
    assert_eq!(section_detail(None, Some("s-1".to_owned())), None);
    assert_eq!(section_detail(None, None), None);
    assert_eq!(
        section_detail(Some(RecordKind::AgentSession), Some(String::new())),
        None
    );
    assert_eq!(
        section_detail(Some(RecordKind::AgentSession), Some("  ".to_owned())),
        None
    );
}

#[derive(Clone)]
struct SectionPort(Arc<dyn AdminPort>);

impl PartialEq for SectionPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct SectionProps {
    port: SectionPort,
    holding_slug: String,
    id: String,
    section: String,
}

fn assignment_section_root(props: SectionProps) -> Element {
    AssignmentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn collect_texts(mutations: &Mutations, texts: &mut Vec<String>) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                texts.push(value.clone());
            }
            _ => {}
        }
    }
}

fn section_texts(port: Arc<dyn AdminPort>, section: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        assignment_section_root,
        SectionProps {
            port: SectionPort(port),
            holding_slug: "acme".to_owned(),
            id: "asg-1".to_owned(),
            section: section.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_texts(&dom.rebuild_to_vec(), &mut texts);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(&mutations, &mut texts);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn assignment_record_section_invalid_denies_before_fetching() {
    for section in ["history", "documents", "tasks", "Overview", " overview", "overview "] {
        let rec = Rec::new(200, "{}");
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let texts = section_texts(port, section);
        assert!(
            texts.iter().any(|text| text.contains("Agent assignment not found")),
            "{section}: {texts:?}"
        );
        assert!(rec.calls().is_empty(), "{section}");
    }
    for section in ["", "overview"] {
        let rec = Rec::down("connection refused");
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let _ = section_texts(port, section);
        assert!(!rec.calls().is_empty(), "{section}");
    }
}

#[derive(Clone, PartialEq, Props)]
struct SessionProps {
    port: SectionPort,
    holding_slug: String,
    id: String,
}

fn session_record_root(props: SessionProps) -> Element {
    SessionRecord(props.port.0, props.holding_slug, props.id)
}

fn session_texts(port: Arc<dyn AdminPort>, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        session_record_root,
        SessionProps {
            port: SectionPort(port),
            holding_slug: "acme".to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_texts(&dom.rebuild_to_vec(), &mut texts);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(&mutations, &mut texts);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn session_record_renders_local_and_rejects_foreign_and_wrong_id() {
    let rec = Rec::new(200, SESSION_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = session_texts(port, "s-1");
    assert!(texts.iter().any(|text| text == "conv-1"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "asg1"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/session/s-1"
    );
    let foreign = SESSION_BODY.replace(r#""company_id":"co1""#, r#""company_id":"co2""#);
    assert_ne!(foreign, SESSION_BODY);
    let rec = Rec::new(200, &foreign);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = session_texts(port, "s-1");
    assert!(
        texts
            .iter()
            .any(|text| text.contains("company mismatch in Agent evidence response")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "conv-1"), "{texts:?}");
    assert_eq!(rec.calls().len(), 1);
    let mismatched = SESSION_BODY.replace(r#""id":"s-1""#, r#""id":"s-9""#);
    assert_ne!(mismatched, SESSION_BODY);
    let rec = Rec::new(200, &mismatched);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = session_texts(port, "s-1");
    assert!(
        texts.iter().any(|text| text.contains("session id mismatch")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "conv-1"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/session/s-1"
    );
}

#[derive(Clone, PartialEq, Props)]
struct BillingCostProps {
    port: SectionPort,
    holding_slug: String,
    id: String,
}

fn billing_cost_record_root(props: BillingCostProps) -> Element {
    BillingCostRecord(props.port.0, props.holding_slug, props.id)
}

fn billing_cost_texts(port: Arc<dyn AdminPort>, slug: &str, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        billing_cost_record_root,
        BillingCostProps {
            port: SectionPort(port),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_texts(&dom.rebuild_to_vec(), &mut texts);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(&mutations, &mut texts);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn billing_cost_record_renders_allowed_and_rejects_wrong_id_and_tenant() {
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = billing_cost_texts(port, "acme", "bc-1");
    assert!(texts.iter().any(|text| text == "November hosting"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "125.00"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Remove this cost"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    );
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = billing_cost_texts(port, "acme", "gone");
    assert!(
        texts.iter().any(|text| text == "Billing cost not found"),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "November hosting"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Remove this cost"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    );
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let tenantless = HttpAdminPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let port: Arc<dyn AdminPort> = Arc::new(tenantless);
    let texts = billing_cost_texts(port, "acme", "bc-1");
    assert!(
        texts
            .iter()
            .any(|text| text.contains("holding slug is required")),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "November hosting"), "{texts:?}");
    assert!(rec.calls().is_empty());
}

#[derive(Clone, PartialEq, Props)]
struct PlatformProvisionProps {
    port: SectionPort,
    holding_slug: String,
    id: String,
}

fn platform_provision_root(props: PlatformProvisionProps) -> Element {
    AdminEntry(
        props.port.0,
        props.holding_slug,
        Some("platform_provision".to_owned()),
        Some(props.id),
    )
}

fn platform_provision_texts(port: Arc<dyn AdminPort>, slug: &str, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        platform_provision_root,
        PlatformProvisionProps {
            port: SectionPort(port),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_texts(&dom.rebuild_to_vec(), &mut texts);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(&mutations, &mut texts);
        if done {
            break;
        }
    }
    texts
}

struct WrongProvisionId;

impl AdminPort for WrongProvisionId {
    fn get_record<'a>(&'a self, _kind: RecordKind, _id: &'a str) -> Fut<'a, Option<RecordDetail>> {
        Box::pin(async move {
            Ok(Some(RecordDetail::PlatformProvision(PlatformProvisionRow {
                id: "prov-2".into(),
                holding_id: "h004".into(),
                slug: "northstar".into(),
                display_name: "Northstar".into(),
                status: "active".into(),
                version: 2,
                error: None,
            })))
        })
    }
}

struct WrongProvisionKind;

impl AdminPort for WrongProvisionKind {
    fn get_record<'a>(&'a self, _kind: RecordKind, _id: &'a str) -> Fut<'a, Option<RecordDetail>> {
        Box::pin(async move { Ok(Some(RecordDetail::Session(sample_session()))) })
    }
}

#[test]
fn platform_provision_record_route_renders_allowed_and_fails_closed() {
    let body = r#"{"data":{"provisioning":{"rows":[{"id":"prov-1","holdingId":"h004","slug":"northstar","displayName":"Northstar","status":"active","version":2,"error":null}],"availableSlots":[]},"operations":{"generatedAt":10,"actorRole":"platform_admin","controlHealth":[],"holdings":[{"id":"h004","slug":"northstar","displayName":"Northstar","status":"attention","pendingEvents":2,"deadLetterEvents":1,"claimedEvents":0,"oldestPendingAt":null,"jobHeartbeatAt":null,"error":null,"deadLetters":[],"migrations":{"track":"holding-write","applied":7,"pending":[],"latestApplied":"0006_y","error":null}}],"totals":{"holdings":1,"pendingEvents":2,"deadLetterEvents":1,"claimedEvents":0}}}}"#;
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    let workspace = run(port.get_operations_workspace()).expect("platform operations");
    assert_eq!(workspace.provision_rows.len(), 1);
    assert_eq!(
        workspace.provision_rows[0],
        PlatformProvisionRow {
            id: "prov-1".into(),
            holding_id: "h004".into(),
            slug: "northstar".into(),
            display_name: "Northstar".into(),
            status: "active".into(),
            version: 2,
            error: None,
        }
    );
    assert!(
        workspace
            .provision_rows
            .iter()
            .find(|row| row.id == "prov-9")
            .is_none()
    );
    let rows = ops_provision_rows(&workspace);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "prov-1");
    assert_eq!(rows[0].title, "Northstar");
    assert!(
        rows[0].sub.contains("northstar")
            && rows[0].sub.contains("active")
            && rows[0].sub.contains("h004"),
        "{}",
        rows[0].sub
    );
    assert_eq!(rows[0].amount, "v2");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/platform/operations"
    );
    let provision = PlatformProvisionRow {
        id: "prov-1".into(),
        holding_id: "h004".into(),
        slug: "northstar".into(),
        display_name: "Northstar".into(),
        status: "active".into(),
        version: 2,
        error: None,
    };
    let port = http(Rec::new(200, body));
    assert_eq!(
        run(port.get_platform_provision("prov-1")).expect("provision detail"),
        Some(provision.clone())
    );
    let port = http(Rec::new(200, body));
    assert_eq!(
        run(port.get_record(RecordKind::PlatformProvision, "prov-1")).expect("provision record"),
        Some(RecordDetail::PlatformProvision(provision))
    );
    let port = http(Rec::new(200, body));
    assert_eq!(
        run(port.get_platform_provision("prov-9")).expect("missing provision"),
        None
    );
    let port = http(Rec::new(403, DENIED_BODY));
    assert_eq!(
        run(port.get_platform_provision("prov-1")).expect_err("denied provision must fail"),
        AdminError::Forbidden
    );
    assert_eq!(
        run(WrongProvisionId.get_platform_provision("prov-1"))
            .expect_err("mismatched provision id must fail"),
        AdminError::Unavailable("platform provision id mismatch".into())
    );
    assert_eq!(
        run(WrongProvisionKind.get_platform_provision("prov-1"))
            .expect_err("mismatched provision kind must fail"),
        AdminError::Unavailable("record kind mismatch in Platform operations response".into())
    );
    for slug in ["acme", "northstar"] {
        let rec = Rec::new(200, body);
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let texts = platform_provision_texts(port, slug, "prov-1");
        assert!(
            texts.iter().any(|text| text.contains("Northstar")),
            "{slug} prov-1 allowed: {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("not found")),
            "{slug} prov-1 allowed: {texts:?}"
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "{slug} prov-1 allowed");
        assert_eq!(calls[0].0, "GET", "{slug} prov-1 allowed");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/platform/operations",
            "{slug} prov-1 allowed"
        );
    }
    let rec = Rec::new(200, body);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = platform_provision_texts(port, "acme", "prov-9");
    assert!(
        texts.iter().any(|text| text.contains("not found")),
        "prov-9 missing: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("Northstar")),
        "prov-9 missing: {texts:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1, "prov-9 missing");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/platform/operations",
        "prov-9 missing"
    );
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = platform_provision_texts(port, "acme", "prov-1");
    assert!(
        texts
            .iter()
            .any(|text| text.contains("permission") || text.contains("not available")),
        "prov-1 denied: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("Northstar")),
        "prov-1 denied: {texts:?}"
    );
    assert_eq!(rec.calls().len(), 1, "prov-1 denied");
    let rec = Rec::new(200, body);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = platform_provision_texts(port, "acme", "");
    assert!(
        texts.iter().any(|text| text.contains("not found")),
        "empty id: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("Northstar")),
        "empty id: {texts:?}"
    );
    assert!(rec.calls().is_empty(), "empty id");
    let port: Arc<dyn AdminPort> = Arc::new(WrongProvisionId);
    let texts = platform_provision_texts(port, "acme", "prov-1");
    assert!(
        !texts.iter().any(|text| text.contains("Northstar")),
        "prov-1 mismatched: {texts:?}"
    );
    assert!(
        texts.iter().any(|text| {
            text.contains("mismatch") || text.contains("not available") || text.contains("not found")
        }),
        "prov-1 mismatched: {texts:?}"
    );
}

fn company_org_body() -> String {
    r#"{"data":{"positions":[{"id":"pos-1","company_id":"co1","branch_id":null,"department_id":null,"title":"Clerk","level_id":"lvl-6","level_number":6,"reports_to_position_id":null,"is_ceo":0,"roster_required":1,"active":1,"version":3}],"people":[{"person_id":"person-1","user_id":"u-1","legal_name":"Ada Lovelace","email":null,"engagement_id":"eng-1","engagement_version":1,"person_version":2,"company_id":"co1","branch_id":null,"department_id":null,"position_id":"pos-1","manager_person_id":null,"level_id":"lvl-6","level_number":6,"level_name":"Staff","status":"active","person_status":"active","start_date":"2026-01-05","end_date":null,"job_title":"Clerk","issues":[]}],"nodes":[{"id":"co1","kind":"company","slug":"acme-co","display_name":"Acme Co","branch_id":null,"status":"active","hierarchy_revision":1},{"id":"co2","kind":"company","slug":"foreign-co","display_name":"Foreign Co","branch_id":null,"status":"active","hierarchy_revision":1}],"levels":[{"id":"lvl-6","name":"Staff","level_number":6}],"canManage":true,"canMovePeople":false,"actorId":"u-1"},"context":{"permissions":["iam.read"]}}"#.to_owned()
}

#[derive(Clone, PartialEq, Props)]
struct CompanyProps {
    port: SectionPort,
    holding_slug: String,
    kind: Option<RecordKind>,
    id: Option<String>,
}

fn company_admin_root(props: CompanyProps) -> Element {
    AdminSection(props.port.0, props.holding_slug, props.kind, props.id)
}

fn company_admin_texts(port: Arc<dyn AdminPort>, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        company_admin_root,
        CompanyProps {
            port: SectionPort(port),
            holding_slug: "acme".to_owned(),
            kind: Some(RecordKind::Company),
            id: Some(id.to_owned()),
        },
    );
    let mut texts = Vec::new();
    collect_texts(&dom.rebuild_to_vec(), &mut texts);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(&mutations, &mut texts);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn company_record_route_renders_exact_scoped_company_and_refuses_cross_tenant() {
    let rec = Rec::new(200, &company_org_body());
    let port: Arc<dyn AdminPort> = Arc::new(
        http(rec.clone())
            .with_context(ctx())
            .with_context_user("u-1"),
    );
    let texts = company_admin_texts(port, "co1");
    assert!(texts.iter().any(|text| text == "Acme Co"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "acme-co"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Foreign Co" || text == "foreign-co"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("not found")),
        "{texts:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access"
    );
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "x-erpx-context-company" && value == "co1"));
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "x-erpx-context-user" && value == "u-1"));
    let rec = Rec::new(200, &company_org_body());
    let port: Arc<dyn AdminPort> = Arc::new(
        http(rec.clone())
            .with_context(ctx())
            .with_context_user("u-1"),
    );
    let texts = company_admin_texts(port, "co2");
    assert!(
        texts.iter().any(|text| text.contains("not found")),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "Acme Co" || text == "Foreign Co"),
        "{texts:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access"
    );
    let rec = Rec::new(200, &company_org_body());
    let port = http(rec.clone())
        .with_context(ctx())
        .with_context_user("u-1");
    let workspace = run(port.get_technology_organization()).expect("technology organization");
    let read = Access {
        iam_read: true,
        ..Access::none()
    };
    let got = company_record(&workspace, &read, "co1", None).expect("default section");
    assert_eq!(got.id, "co1");
    assert_eq!(got.section, CompanySection::Policies);
    assert_eq!(got.section.screen_section(), "policies");
    let got = company_record(&workspace, &read, "co1", Some("delivery"))
        .expect("delivery section");
    assert_eq!(got.id, "co1");
    assert_eq!(got.display_name, "Acme Co");
    assert_eq!(got.slug, "acme-co");
    assert_eq!(got.section, CompanySection::Delivery);
    assert_eq!(got.section.as_str(), "delivery");
    assert_eq!(got.section.screen_section(), "operations");
    for section in ["unknown", "", "Policies", " overview", "delivery "] {
        assert_eq!(
            company_record(&workspace, &read, "co1", Some(section))
                .expect_err("malformed section must fail"),
            AdminError::NotFound,
            "{section}"
        );
    }
    assert_eq!(
        company_record(&workspace, &read, "co2", None)
            .expect_err("foreign company must fail"),
        AdminError::NotFound
    );
    assert_eq!(rec.calls().len(), 1);
}

#[derive(Clone, PartialEq, Props)]
struct EntryProps {
    port: SectionPort,
    holding_slug: String,
    kind: String,
    id: String,
}

fn entry_root(props: EntryProps) -> Element {
    AdminEntry(
        props.port.0,
        props.holding_slug,
        Some(props.kind),
        Some(props.id),
    )
}

fn entry_texts(port: Arc<dyn AdminPort>, kind: &str, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        entry_root,
        EntryProps {
            port: SectionPort(port),
            holding_slug: "acme".to_owned(),
            kind: kind.to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_texts(&dom.rebuild_to_vec(), &mut texts);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(&mutations, &mut texts);
        if done {
            break;
        }
    }
    texts
}

#[derive(Clone, PartialEq, Props)]
struct RecordSectionProps {
    port: SectionPort,
    holding_slug: String,
    kind: String,
    id: String,
    section: String,
}

fn record_section_root(props: RecordSectionProps) -> Element {
    match props.kind.as_str() {
        "agent_pool" => {
            PoolRecordSection(props.port.0, props.holding_slug, props.id, props.section)
        }
        "agent_version" => {
            VersionRecordSection(props.port.0, props.holding_slug, props.id, props.section)
        }
        "agent_invocation" => InvocationRecordSection(
            props.port.0,
            props.holding_slug,
            props.id,
            props.section,
        ),
        "brand_draft" => {
            BrandDraftRecordSection(props.port.0, props.holding_slug, props.id, props.section)
        }
        "brand_version" => {
            BrandVersionRecordSection(props.port.0, props.holding_slug, props.id, props.section)
        }
        "iam_group" => {
            IamGroupRecordSection(props.port.0, props.holding_slug, props.id, props.section)
        }
        "billing_source" => BillingSourceRecordSection(
            props.port.0,
            props.holding_slug,
            props.id,
            props.section,
        ),
        "billing_statement" => BillingStatementRecordSection(
            props.port.0,
            props.holding_slug,
            props.id,
            props.section,
        ),
        "billing_line" => BillingLineRecordSection(
            props.port.0,
            props.holding_slug,
            props.id,
            props.section,
        ),
        _ => AssignmentRecordSection(props.port.0, props.holding_slug, props.id, props.section),
    }
}

fn record_section_texts(
    port: Arc<dyn AdminPort>,
    kind: &str,
    id: &str,
    section: &str,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        record_section_root,
        RecordSectionProps {
            port: SectionPort(port),
            holding_slug: "acme".to_owned(),
            kind: kind.to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_texts(&dom.rebuild_to_vec(), &mut texts);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_texts(&mutations, &mut texts);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn record_alias_entry_renders_exact_record_for_each_kind() {
    let rec = Rec::new(200, INVOCATION_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_invocation", "ai-1");
    assert!(texts.iter().any(|text| text == "succeeded"), "{texts:?}");
    assert!(texts.iter().any(|text| text == DIGEST), "{texts:?}");
    assert!(texts.iter().any(|text| text == "t-1"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/ai-1"
    );
    let rec = Rec::new(200, SESSION_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = entry_texts(port, "agent_session", "s-1");
    assert!(texts.iter().any(|text| text == "conv-1"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "asg1"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/session/s-1"
    );
    let rec = Rec::new(200, &gov_body(&[POOL_JSON], &[], &[]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_pool", "pool-1");
    assert!(texts.iter().any(|text| text == "Support agents"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let rec = Rec::new(200, &gov_body(&[], &[ASSIGNMENT_JSON], &[]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_assignment", "asg-1");
    assert!(texts.iter().any(|text| text == "Desk assistant"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "/finance/invoices"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let rec = Rec::new(200, &gov_body(&[], &[], &[VERSION_JSON]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_version", "ver-1");
    assert!(texts.iter().any(|text| text == "approved"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "v3"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Desk assistant"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    );
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "brand_draft", "bd-1");
    assert!(texts.iter().any(|text| text == "Acme New"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Draft tagline"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls.iter().all(|call| {
        call.0 == "GET" && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/brand"
    }));
}

#[test]
fn record_alias_wrong_id_and_navigation_never_show_previous_record() {
    let ws = ws_body(
        1730002000000,
        &[ws_invocation("ai-1")],
        &[ws_session("s-1")],
    );
    let rec = Routed::new(move |url| {
        if url.ends_with("/evidence/invocation/gone") {
            (404, NOT_FOUND_BODY.to_owned())
        } else {
            (200, ws.clone())
        }
    });
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = entry_texts(port, "agent_invocation", "gone");
    assert!(texts.iter().any(|text| text == "Agent evidence"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Invocations"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "ai-1"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Agent invocation not found"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == DIGEST), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "succeeded"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/gone"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence"
    );
    let rec = Rec::new(404, NOT_FOUND_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = entry_texts(port, "agent_session", "gone");
    assert!(!texts.iter().any(|text| text == "conv-1"), "{texts:?}");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/session/gone"
    );
    let rec = Rec::new(200, &gov_body(&[], &[ASSIGNMENT_JSON], &[]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_pool", "pool-1");
    assert!(texts.iter().any(|text| text == "Desk assistant"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Support agents"), "{texts:?}");
    let rec = Rec::new(200, &gov_body(&[POOL_JSON], &[ASSIGNMENT_JSON], &[]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_version", "ver-1");
    assert!(texts.iter().any(|text| text == "Agent governance"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Agent versions"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Support agents"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Desk assistant"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Agent version not found"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "approved"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "v3"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "hidden prompt text"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Approve version"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls.iter().all(|call| {
        call.0 == "GET" && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    }));
    let rec = Rec::new(200, &gov_body(&[POOL_JSON], &[], &[VERSION_JSON]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_assignment", "asg-1");
    assert!(texts.iter().any(|text| text == "Agent governance"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Support agents"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Agent assignment not found"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "/finance/invoices"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Revoke assignment"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls.iter().all(|call| {
        call.0 == "GET" && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    }));
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "brand_draft", "gone");
    assert!(!texts.iter().any(|text| text == "Draft tagline"), "{texts:?}");
    let rec = Rec::new(200, &gov_body(&[POOL_JSON], &[], &[VERSION_JSON]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_pool", "pool-1");
    assert!(texts.iter().any(|text| text == "Support agents"), "{texts:?}");
    let rec = Rec::new(200, &gov_body(&[POOL_JSON], &[], &[VERSION_JSON]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_version", "ver-1");
    assert!(texts.iter().any(|text| text == "approved"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Support agents"), "{texts:?}");
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "brand_draft", "bd-1");
    assert!(texts.iter().any(|text| text == "Acme New"), "{texts:?}");
    let rec = Rec::new(200, INVOCATION_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_invocation", "ai-1");
    assert!(texts.iter().any(|text| text == "succeeded"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Acme New"), "{texts:?}");
}

#[test]
fn record_alias_forbidden_fallback_never_leaks_record() {
    let cases: [(&str, &str, &str, &str); 6] = [
        ("agent_invocation", "ai-1", "succeeded", ""),
        ("agent_session", "s-1", "conv-1", ""),
        ("agent_pool", "pool-1", "Support agents", ""),
        ("agent_assignment", "asg-1", "Desk assistant", "/finance/invoices"),
        ("agent_version", "ver-1", "approved", ""),
        ("brand_draft", "bd-1", "Acme New", "Draft tagline"),
    ];
    for (kind, id, leak, leak_second) in cases {
        let rec = Rec::new(403, DENIED_BODY);
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let texts = entry_texts(port, kind, id);
        assert!(
            texts.iter().any(|text| text == "No permission"),
            "{kind}: {texts:?}"
        );
        assert!(!texts.iter().any(|text| text == leak), "{kind}: {texts:?}");
        if !leak_second.is_empty() {
            assert!(
                !texts.iter().any(|text| text == leak_second),
                "{kind}: {texts:?}"
            );
        }
        assert!(!rec.calls().is_empty(), "{kind}");
    }
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "agent_invocation", "ai-1");
    assert!(!texts.iter().any(|text| text == DIGEST), "{texts:?}");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/ai-1"
    );
}

#[test]
fn record_alias_overview_section_visible_and_unknown_section_denied_before_fetch() {
    let cases: [(&str, &str, &str, &str); 4] = [
        ("agent_pool", "pool-1", "Support agents", "Agent pool not found"),
        (
            "agent_version",
            "ver-1",
            "approved",
            "Agent version not found",
        ),
        (
            "agent_invocation",
            "ai-1",
            "succeeded",
            "Agent invocation not found",
        ),
        ("brand_draft", "bd-1", "Acme New", "Brand draft not found"),
    ];
    for (kind, id, marker, missing_title) in cases {
        let (status, body) = match kind {
            "agent_pool" => (200, gov_body(&[POOL_JSON], &[], &[])),
            "agent_version" => (200, gov_body(&[], &[], &[VERSION_JSON])),
            "brand_draft" => (200, brand_body()),
            _ => (200, INVOCATION_BODY.to_owned()),
        };
        let rec = Rec::new(status, &body);
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let texts = record_section_texts(port, kind, id, "overview");
        assert!(texts.iter().any(|text| text == marker), "{kind}: {texts:?}");
        assert!(!rec.calls().is_empty(), "{kind}");
        for section in ["history", "", "Overview", " overview", "overview "] {
            let rec = Rec::new(200, "{}");
            let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
            let texts = record_section_texts(port, kind, id, section);
            assert!(
                texts.iter().any(|text| text == missing_title),
                "{kind} {section}: {texts:?}"
            );
            assert!(rec.calls().is_empty(), "{kind} {section}");
        }
    }
}

#[test]
fn brand_version_record_alias_renders_exact_version_and_falls_back_safely() {
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "brand_version", "bv-1");
    assert!(texts.iter().any(|text| text == "Acme"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Approved goods"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "bd-0"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "1720000000000"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Acme Two"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/brand"
    );
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "brand_version", "bv-2");
    assert!(texts.iter().any(|text| text == "Acme Two"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "1730002000000"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Acme"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "1720000000000"), "{texts:?}");
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "brand_version", "gone");
    assert!(
        texts.iter().any(|text| text == "Published versions"),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "bd-0"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Approved goods"), "{texts:?}");
    assert!(
        rec.calls()
            .iter()
            .all(|call| call.0 == "GET"
                && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/brand"),
        "{:?}",
        rec.calls()
    );
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "brand_version", "bv-1");
    assert!(texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "bd-0"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Approved goods"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "1720000000000"), "{texts:?}");
    assert!(!rec.calls().is_empty());
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = entry_texts(port, "brand_draft", "bd-1");
    assert!(texts.iter().any(|text| text == "Acme New"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Approved goods"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "1720000000000"), "{texts:?}");
}

#[test]
fn brand_version_record_section_overview_visible_and_unknown_denied_before_fetch() {
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "brand_version", "bv-1", "overview");
    assert!(texts.iter().any(|text| text == "Acme"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Approved goods"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "bd-0"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "1720000000000"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/brand"
    );
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "brand_version", "gone", "overview");
    assert!(
        texts.iter().any(|text| text == "Published versions"),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "bd-0"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Approved goods"), "{texts:?}");
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "brand_version", "bv-1", "overview");
    assert!(texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "bd-0"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Approved goods"), "{texts:?}");
    assert!(!rec.calls().is_empty());
    for section in ["history", "", "Overview", " overview", "overview "] {
        let rec = Rec::new(200, "{}");
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let texts = record_section_texts(port, "brand_version", "bv-1", section);
        assert!(
            texts.iter().any(|text| text == "Brand version not found"),
            "{section}: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == "That record was not found."),
            "{section}: {texts:?}"
        );
        assert!(rec.calls().is_empty(), "{section}");
    }
}

#[test]
fn assignment_record_section_overview_and_empty_render_exact_assignment() {
    for section in ["overview", ""] {
        let rec = Rec::new(200, &gov_body(&[], &[ASSIGNMENT_JSON], &[]));
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let texts = section_texts(port, section);
        assert!(
            texts.iter().any(|text| text == "Desk assistant"),
            "{section}: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == "/finance/invoices"),
            "{section}: {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text == "Agent assignment not found"),
            "{section}: {texts:?}"
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "{section}");
        assert_eq!(calls[0].0, "GET", "{section}");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agents",
            "{section}"
        );
    }
}

#[test]
fn record_alias_missing_section_and_session_fallbacks() {
    let rec = Rec::new(200, &gov_body(&[], &[], &[VERSION_JSON]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "agent_version", "ver-1", "overview");
    assert!(texts.iter().any(|text| text == "approved"), "{texts:?}");
    let rec = Rec::new(200, &gov_body(&[], &[], &[VERSION_JSON]));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "agent_version", "gone", "overview");
    assert!(texts.iter().any(|text| text == "Agent governance"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Agent versions"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Desk assistant"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Agent version not found"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "approved"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "v3"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls.iter().all(|call| {
        call.0 == "GET" && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    }));
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "agent_version", "ver-1", "overview");
    assert!(texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "approved"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "v3"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Desk assistant"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls.iter().all(|call| {
        call.0 == "GET" && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/agents"
    }));
    let rec = Rec::new(200, SESSION_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = session_texts(port, "s-1");
    assert!(texts.iter().any(|text| text == "conv-1"), "{texts:?}");
    let ws = ws_body(
        1730002000000,
        &[ws_invocation("ai-1")],
        &[ws_session("s-1")],
    );
    let rec = Routed::new(move |url| {
        if url.ends_with("/evidence/session/gone") {
            (404, NOT_FOUND_BODY.to_owned())
        } else {
            (200, ws.clone())
        }
    });
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()).with_context(ctx()));
    let texts = session_texts(port, "gone");
    assert!(texts.iter().any(|text| text == "Agent evidence"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Sessions"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "s-1"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "conv-1"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "asg1"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/session/gone"
    );
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence"
    );
    let ws = ws_body(
        1730002000000,
        &[ws_invocation("ai-1")],
        &[ws_session("s-1")],
    );
    let rec = Routed::new(move |url| {
        if url.ends_with("/evidence/session/s-1") {
            (403, DENIED_BODY.to_owned())
        } else {
            (200, ws.clone())
        }
    });
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = session_texts(port, "s-1");
    assert!(texts.iter().any(|text| text == "Agent evidence"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Sessions"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "s-1"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "conv-1"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "asg1"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/session/s-1"
    );
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence"
    );
    let rec = Rec::new(200, &brand_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "brand_draft", "gone", "overview");
    assert!(texts.iter().any(|text| text == "Drafts"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Acme New"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Brand draft not found"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "Draft tagline"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert!(calls.iter().all(|call| {
        call.0 == "GET" && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/brand"
    }));
    let brand_calls = Arc::new(Mutex::new(0));
    let body = brand_body();
    let rec = Routed::new(move |_url| {
        let mut calls = brand_calls.lock().expect("brand calls lock");
        *calls += 1;
        if *calls == 1 {
            (403, DENIED_BODY.to_owned())
        } else {
            (200, body.clone())
        }
    });
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = record_section_texts(port, "brand_draft", "bd-1", "overview");
    assert!(texts.iter().any(|text| text == "Drafts"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Acme New"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Brand draft not found"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "Draft tagline"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert!(calls.iter().all(|call| {
        call.0 == "GET" && call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/brand"
    }));
}

#[test]
fn position_record_entry_renders_exact_position_and_refuses_miss_and_denied() {
    let rec = Rec::new(200, &company_org_body());
    let port: Arc<dyn AdminPort> = Arc::new(
        http(rec.clone())
            .with_context(ctx())
            .with_context_user("u-1"),
    );
    let texts = entry_texts(port, "position", "pos-1");
    assert!(texts.iter().any(|text| text == "Clerk"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Staff"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Acme Co"), "{texts:?}");
    assert!(
        texts.iter().any(|text| text == "People in this position"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/people/access"
    );
    assert!(calls[0]
        .2
        .iter()
        .any(|(name, value)| name == "x-erpx-context-company" && value == "co1"));
    let rec = Rec::new(200, &company_org_body());
    let port: Arc<dyn AdminPort> = Arc::new(
        http(rec.clone())
            .with_context(ctx())
            .with_context_user("u-1"),
    );
    let texts = entry_texts(port, "position", "gone");
    assert!(texts.iter().any(|text| text == "Position"), "{texts:?}");
    assert!(
        texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "Clerk"), "{texts:?}");
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(
        http(rec.clone())
            .with_context(ctx())
            .with_context_user("u-1"),
    );
    let texts = entry_texts(port, "position", "pos-1");
    assert!(texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Clerk"), "{texts:?}");
    assert!(!rec.calls().is_empty());
}

fn iam_group_body(company_id: &str, permissions: &str) -> String {
    format!(
        "{{\"data\":{{\"companyId\":\"{company_id}\",\"groups\":[{{\"connection_id\":\"conn-1\",\"external_id\":\"ext-9\",\"name\":\"Ops\"}},{{\"connection_id\":\"conn-1\",\"external_id\":\"ext-2\",\"name\":\"Field\"}}]}},\"context\":{{\"permissions\":{permissions}}}}}"
    )
}

#[test]
fn iam_group_record_section_overview_permission_note_and_company_mismatch() {
    let rec = Rec::new(200, &iam_group_body("co1", r#"["iam.read","iam.manage"]"#));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = record_section_texts(port, "iam_group", "conn-1:ext-9", "overview");
    assert!(texts.iter().any(|text| text == "Ops"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "conn-1"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "ext-9"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Field"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "IAM group not found"),
        "{texts:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
    let rec = Rec::new(200, &iam_group_body("co1", r#"["iam.read"]"#));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = record_section_texts(port, "iam_group", "conn-1:ext-9", "overview");
    assert!(
        texts.iter().any(|text| text
            == "Your role cannot view IAM groups. Viewing IAM groups needs the iam.manage or iam.directory.manage permission."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "Ops"), "{texts:?}");
    let rec = Rec::new(200, &iam_group_body("co2", r#"["iam.read","iam.manage"]"#));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = record_section_texts(port, "iam_group", "conn-1:ext-9", "overview");
    assert!(
        texts
            .iter()
            .any(|text| text == "company mismatch in iam group workspace"),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "Ops"), "{texts:?}");
    for (id, section) in [("conn-1:ext-9", "history"), ("gone", "overview")] {
        let rec = Rec::new(200, &iam_group_body("co1", r#"["iam.manage"]"#));
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
        let texts = record_section_texts(port, "iam_group", id, section);
        assert!(
            texts.iter().any(|text| text == "IAM group not found"),
            "{id} {section}: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == "That record was not found."),
            "{id} {section}: {texts:?}"
        );
        assert!(!texts.iter().any(|text| text == "Ops"), "{id} {section}: {texts:?}");
        assert!(rec.calls().is_empty(), "{id} {section}");
    }
}

const BILLING_TARGET_BODY: &str = r#"{"data":{"holdingId":"h001","measuredEvidence":{"ai":{"sources":[{"sourceKey":"ai-1","companyId":"co1","branchId":null,"provider":"provider-x","fundingSource":"erpx","requestStatus":"succeeded","gatewayStatus":"ok","providerUnits":null,"costStatus":"verified","verifiedProviderCostSatang":4200,"costEvidenceKey":null,"billableStatus":"billable"}]}},"sources":[{"kind":"seat","description":"Seat source pro-rated","amountSatang":9900,"sourceKey":"seat-1","measuredQuantity":"31","verifiedProviderCostSatang":null,"evidenceId":"ev-1","statementId":null,"reconciliationStatus":"not_required","provider":null,"fundingSource":null,"requestStatus":null,"providerUnits":null}]},"context":{}}"#;

fn billing_source_routed(billing: (u16, String)) -> Routed {
    let workspace = billing_workspace_body(BILLING_ADMIN_CONTEXT);
    let target = BILLING_TARGET_BODY.to_owned();
    Routed::new(move |url| {
        if url.contains("/billing/target") {
            (200, target.clone())
        } else if billing.0 == 200 {
            (200, workspace.clone())
        } else {
            billing.clone()
        }
    })
}

#[test]
fn billing_source_record_section_and_entry_render_exact_source_and_refuse_miss_and_denied() {
    let rec = billing_source_routed((200, String::new()));
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = record_section_texts(port, "billing_source", "seat-1", "overview");
    assert!(
        texts
            .iter()
            .any(|text| text == "Seat source pro-rated"),
        "{texts:?}"
    );
    assert!(texts.iter().any(|text| text == "seat"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "31"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "ev-1"), "{texts:?}");
    assert!(
        texts.iter().any(|text| text == "not_required"),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "provider-x"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    );
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/platform/billing/target?holdingId=h001"
    );
    let rec = billing_source_routed((200, String::new()));
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = entry_texts(port, "billing_source", "ai-1");
    assert!(texts.iter().any(|text| text == "provider-x"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "succeeded"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "erpx"), "{texts:?}");
    assert!(
        !texts
            .iter()
            .any(|text| text == "Seat source pro-rated"),
        "{texts:?}"
    );
    assert_eq!(rec.calls().len(), 2);
    let rec = billing_source_routed((200, String::new()));
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = record_section_texts(port, "billing_source", "gone", "overview");
    assert!(
        texts.iter().any(|text| text == "Billing source not found"),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "ev-1"), "{texts:?}");
    assert_eq!(rec.calls().len(), 2);
    let rec = billing_source_routed((403, DENIED_BODY.to_owned()));
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = record_section_texts(port, "billing_source", "ai-1", "overview");
    assert!(texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "provider-x"), "{texts:?}");
    assert_eq!(rec.calls().len(), 1);
    for section in ["history", "", "Overview"] {
        let rec = billing_source_routed((200, String::new()));
        let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
        let texts = record_section_texts(port, "billing_source", "ai-1", section);
        assert!(
            texts.iter().any(|text| text == "Billing source not found"),
            "{section}: {texts:?}"
        );
        assert!(rec.calls().is_empty(), "{section}");
    }
}

#[test]
fn invocation_record_section_miss_and_denied_never_leak_record() {
    let ws = ws_body(
        1730002000000,
        &[ws_invocation("ai-1")],
        &[ws_session("s-1")],
    );
    let rec = Routed::new(move |url| {
        if url.ends_with("/evidence/invocation/gone") {
            (404, NOT_FOUND_BODY.to_owned())
        } else {
            (200, ws.clone())
        }
    });
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = record_section_texts(port, "agent_invocation", "gone", "overview");
    assert!(texts.iter().any(|text| text == "Agent evidence"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Invocations"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "ai-1"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Agent invocation not found"),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == DIGEST), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "succeeded"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/gone"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence"
    );
    let ws = ws_body(
        1730002000000,
        &[ws_invocation("ai-1")],
        &[ws_session("s-1")],
    );
    let rec = Routed::new(move |url| {
        if url.ends_with("/evidence/invocation/ai-1") {
            (403, DENIED_BODY.to_owned())
        } else {
            (200, ws.clone())
        }
    });
    let port: Arc<dyn AdminPort> = Arc::new(http_routed(rec.clone()));
    let texts = record_section_texts(port, "agent_invocation", "ai-1", "overview");
    assert!(texts.iter().any(|text| text == "Agent evidence"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "Invocations"), "{texts:?}");
    assert!(texts.iter().any(|text| text == "ai-1"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == DIGEST), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "succeeded"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence/invocation/ai-1"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agents/evidence"
    );
}

#[test]
fn billing_statement_record_section_overview_miss_denied_and_unknown_section() {
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "billing_statement", "inv-1", "overview");
    for expected in ["main", "open", "per-1", "224.00", "in_1", "1734000000000"] {
        assert!(texts.iter().any(|text| text == expected), "{texts:?}");
    }
    assert!(
        !texts.iter().any(|text| text == "Billing statement not found"),
        "{texts:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    );
    let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "billing_statement", "gone", "overview");
    assert!(
        texts.iter().any(|text| text == "Billing statement not found"),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "in_1"), "{texts:?}");
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "billing_statement", "inv-1", "overview");
    assert!(texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "in_1"), "{texts:?}");
    assert_eq!(rec.calls().len(), 1);
    for section in ["history", "", "Overview", " overview"] {
        let rec = Rec::new(200, &billing_workspace_body(BILLING_ADMIN_CONTEXT));
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let texts = record_section_texts(port, "billing_statement", "inv-1", section);
        assert!(
            texts.iter().any(|text| text == "Billing statement not found"),
            "{section}: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == "That record was not found."),
            "{section}: {texts:?}"
        );
        assert!(!texts.iter().any(|text| text == "in_1"), "{section}: {texts:?}");
        assert!(rec.calls().is_empty(), "{section}");
    }
}

fn billing_line_body() -> String {
    let good = billing_workspace_body(BILLING_ADMIN_CONTEXT);
    let body = good.replace(
        r#""lines_json":"[{\"label\":\"support\"},{\"label\":\"hosting\"}]""#,
        r#""lines_json":"[{\"description\":\"November hosting\",\"amount\":12500,\"start\":1730000000000,\"end\":1731000000000,\"costId\":\"bc-1\"},{\"description\":\"Support\",\"amount\":9900,\"start\":1730000000000,\"end\":1733000000000,\"simulated\":true}]""#,
    );
    assert_ne!(body, good);
    body
}

#[test]
fn billing_line_record_section_overview_miss_denied_and_unknown_section() {
    let rec = Rec::new(200, &billing_line_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "billing_line", "inv-1:0", "overview");
    for expected in ["inv-1", "November hosting", "125.00", "bc-1", "1730000000000"] {
        assert!(texts.iter().any(|text| text == expected), "{texts:?}");
    }
    assert!(!texts.iter().any(|text| text == "Support"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text == "Billing line not found"),
        "{texts:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/billing"
    );
    let rec = Rec::new(200, &billing_line_body());
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "billing_line", "inv-1:9", "overview");
    assert!(
        texts.iter().any(|text| text == "Billing line not found"),
        "{texts:?}"
    );
    assert!(
        texts.iter().any(|text| text == "That record was not found."),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text == "November hosting"), "{texts:?}");
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
    let texts = record_section_texts(port, "billing_line", "inv-1:0", "overview");
    assert!(texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "November hosting"), "{texts:?}");
    assert_eq!(rec.calls().len(), 1);
    for section in ["history", "", "Overview", " overview"] {
        let rec = Rec::new(200, &billing_line_body());
        let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()));
        let texts = record_section_texts(port, "billing_line", "inv-1:0", section);
        assert!(
            texts.iter().any(|text| text == "Billing line not found"),
            "{section}: {texts:?}"
        );
        assert!(rec.calls().is_empty(), "{section}");
    }
}

#[test]
fn iam_group_record_section_denied_read_never_leaks_group() {
    let rec = Rec::new(403, DENIED_BODY);
    let port: Arc<dyn AdminPort> = Arc::new(http(rec.clone()).with_context(ctx()));
    let texts = record_section_texts(port, "iam_group", "conn-1:ext-9", "overview");
    assert!(texts.iter().any(|text| text == "No permission"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "Ops"), "{texts:?}");
    assert!(!texts.iter().any(|text| text == "ext-9"), "{texts:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/iam/assignments"
    );
}

#[test]
fn approvals_history_link_outcomes_require_holding_scope() {
    let holding = Access {
        scope_kind: Some("holding".to_owned()),
        ..Access::none()
    };
    assert_eq!(approvals_read_note(&holding), None);
    let rows = approvals_link_rows(&holding);
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        vec![
            "administration/approvals/templates",
            "administration/approvals/issues",
            "administration/approvals/history",
        ]
    );
    assert_eq!(
        rows.iter().map(|row| row.title.as_str()).collect::<Vec<_>>(),
        vec!["Routes", "Routing issues", "Routing history"]
    );
    for scope in [None, Some("branch".to_owned()), Some("company".to_owned())] {
        let denied = Access {
            scope_kind: scope,
            ..Access::none()
        };
        assert_eq!(
            approvals_read_note(&denied).as_deref(),
            Some(
                "Your role cannot view approval routing in this workspace. Approval routing needs the holding workspace."
            )
        );
        assert!(approvals_link_rows(&denied).is_empty());
    }
}
