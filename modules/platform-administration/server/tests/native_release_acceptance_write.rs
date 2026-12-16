//! Native release-acceptance writes: application orchestration parity with
//! the retained TypeScript `createReleaseAcceptanceApplication` write paths
//! (submit / review / revoke / evidence bind), plus the owner router's
//! target/origin/key/body/error mapping over a real socket.
#![allow(dead_code)]

use erpx_platform_administration_server::public::native_release_acceptance_read::{
    BranchesFact, CurrencyFact, ReleaseEvidenceRow, ReleaseInputFacts, ReleaseRow, RevisionFact,
    SetupFact,
};
use erpx_platform_administration_server::public::native_release_acceptance_write::*;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const NOW: i64 = 1_700_000_100_000;

fn actor(permissions: &[&str]) -> ReleaseAcceptanceActor {
    ReleaseAcceptanceActor {
        company_id: "company-001".into(),
        user_id: "reviewer-1".into(),
        assignment_id: "assignment-1".into(),
        company_scope: true,
        permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
        software_version: "release-built-1".into(),
    }
}

fn facts() -> ReleaseInputFacts {
    ReleaseInputFacts {
        revision: Some(RevisionFact { revision: 2 }),
        setup: Some(SetupFact { version: 3, status: "accepted".into() }),
        branches: Some(BranchesFact { count: 1 }),
        currency: Some(CurrencyFact { compatible: true }),
    }
}

fn release_row() -> ReleaseRow {
    ReleaseRow {
        id: "release-1".into(),
        company_id: "company-001".into(),
        scope_version: "thai-hotel-v1-crm-analytics".into(),
        software_version: "release-built-1".into(),
        configuration_revision: 2,
        setup_version: 3,
        evidence_sha256: "x".into(),
        evidence_json: "[]".into(),
        requested_by: "requester-9".into(),
        version: 4,
        revoked_at: None,
        reason: "Ready for independent review.".into(),
        created_at: NOW - 1_000,
        updated_at: NOW - 500,
    }
}

#[derive(Clone, Default)]
struct FakePorts {
    facts: Option<ReleaseInputFacts>,
    row: Option<ReleaseRow>,
    latest: Option<String>,
    evidence_row: Option<ReleaseEvidenceRow>,
    prior: Option<Value>,
    calls: Arc<Mutex<Vec<String>>>,
    submitted: Arc<Mutex<Vec<(String, String, String)>>>,
    reviewed: Arc<Mutex<Vec<(String, String, i64)>>>,
}

impl FakePorts {
    fn seeded() -> Self {
        Self {
            facts: Some(facts()),
            row: Some(release_row()),
            latest: Some("release-1".into()),
            evidence_row: Some(ReleaseEvidenceRow { version: 4, revoked_at: None }),
            ..Self::default()
        }
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl ReleaseAcceptanceWritePorts for FakePorts {
    fn authorize<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        permission: &'a str,
    ) -> ReleaseAcceptanceWriteFuture<'a, ()> {
        self.calls.lock().unwrap().push(format!("authorize:{permission}"));
        Box::pin(async move { authorize(actor, permission) })
    }
    fn replay<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _key: &'a str,
        operation: &str,
        record_id: &str,
        _input: &'a Value,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<Value>> {
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        let prior = self.prior.clone();
        self.calls.lock().unwrap().push(format!("replay:{operation}:{record_id}"));
        Box::pin(async move { Ok(prior) })
    }
    fn input_facts<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        scope: erpx_platform_administration_server::public::release_predicate::ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, ReleaseInputFacts> {
        let _ = scope;
        let facts = self.facts.clone();
        Box::pin(async move {
            facts.ok_or_else(|| BusinessError::new(FailureKind::Unavailable, "X", "x"))
        })
    }
    fn row<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _release_id: Option<&'a str>,
        _scope: erpx_platform_administration_server::public::release_predicate::ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<ReleaseRow>> {
        let row = self.row.clone();
        Box::pin(async move { Ok(row) })
    }
    fn latest<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _scope: erpx_platform_administration_server::public::release_predicate::ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<String>> {
        let latest = self.latest.clone();
        Box::pin(async move { Ok(latest) })
    }
    fn evidence_row<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _release_id: &'a str,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<ReleaseEvidenceRow>> {
        let row = self.evidence_row.clone();
        Box::pin(async move { Ok(row) })
    }
    #[allow(clippy::too_many_arguments)]
    fn submit_write<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _key: &'a str,
        _raw: &'a Value,
        _input: &'a SubmitInput,
        release_id: &'a str,
        evidence_json: &'a str,
        digest: &'a str,
        _now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        self.calls.lock().unwrap().push("submit".into());
        self.submitted.lock().unwrap().push((release_id.to_owned(), evidence_json.to_owned(), digest.to_owned()));
        let id = release_id.to_owned();
        Box::pin(async move { Ok(json!({"id": id, "version": 1, "state": "pending"})) })
    }
    #[allow(clippy::too_many_arguments)]
    fn review_write<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _key: &'a str,
        release_id: &'a str,
        _raw: &'a Value,
        input: &'a ReviewInput,
        permission: &'a str,
        version: i64,
        _now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        self.calls.lock().unwrap().push("review".into());
        self.reviewed.lock().unwrap().push((permission.to_owned(), input.criterion_id.clone(), version));
        let id = release_id.to_owned();
        let criterion = input.criterion_id.clone();
        Box::pin(async move { Ok(json!({"id": id, "version": version, "criterionId": criterion, "state": "passed"})) })
    }
    fn revoke_write<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _key: &'a str,
        release_id: &'a str,
        _raw: &'a Value,
        version: i64,
        _now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        self.calls.lock().unwrap().push("revoke".into());
        let id = release_id.to_owned();
        Box::pin(async move { Ok(json!({"id": id, "version": version, "state": "pending"})) })
    }
    fn prepare_evidence<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _key: &'a str,
        _release_id: &'a str,
        _input: &'a EvidenceBindInput,
        _version: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        self.calls.lock().unwrap().push("prepare".into());
        Box::pin(async move { Ok(json!([{"linkId": "link-1"}])) })
    }
    fn commit_evidence<'a>(
        &'a mut self,
        _actor: &'a ReleaseAcceptanceActor,
        _key: &'a str,
        release_id: &'a str,
        _raw: &'a Value,
        version: i64,
        manifest: Value,
        _now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        self.calls.lock().unwrap().push("commit".into());
        let id = release_id.to_owned();
        Box::pin(async move { Ok(json!({"id": id, "version": version, "manifest": manifest})) })
    }
}

fn submit_input() -> Value {
    let criteria = [
        "documentation", "hotel", "crm_analytics", "marketing_analytics", "restaurant",
        "procurement", "hr", "thai_payroll", "ai", "money_access", "release", "operations",
        "hotel_signoff", "payroll_signoff", "finance_signoff",
    ];
    json!({
        "scopeVersion": "thai-hotel-v1-crm-analytics",
        "softwareVersion": "release-built-1",
        "expectedConfigurationRevision": 2,
        "expectedSetupVersion": 3,
        "reason": "Ready for independent review.",
        "evidence": criteria.iter().map(|id| json!({
            "criterionId": id,
            "summary": "Evidence supplied for this criterion.",
            "files": [{"reference": "evidence/report.txt", "sha256": "a".repeat(64)}],
        })).collect::<Vec<_>>(),
    })
}

fn review_input() -> Value {
    json!({"expectedVersion": 4, "criterionId": "hotel", "state": "passed", "reason": "Hotel journey verified."})
}

#[tokio::test]
async fn submit_writes_once_and_replay_returns_prior() {
    let mut ports = FakePorts::seeded();
    let result = submit_release_acceptance(
        &mut ports, &actor(&["organization.manage"]), &submit_input(),
        "submit-key-1", "release-new-1", NOW,
    ).await.unwrap();
    assert_eq!(result, json!({"id": "release-new-1", "version": 1, "state": "pending"}));
    let submitted = ports.submitted.lock().unwrap().clone();
    assert_eq!(submitted.len(), 1);
    assert_eq!(submitted[0].0, "release-new-1");
    assert!(submitted[0].1.contains("\"criterionId\":\"documentation\""));
    assert_eq!(submitted[0].2.len(), 64);
    assert!(ports.calls().contains(&"authorize:organization.manage".to_owned()));

    // Replay: a stored receipt short-circuits before any write.
    let mut replay_ports = FakePorts::seeded();
    replay_ports.prior = Some(json!({"id": "release-earlier", "version": 1, "state": "pending"}));
    let prior = submit_release_acceptance(
        &mut replay_ports, &actor(&["organization.manage"]), &submit_input(),
        "submit-key-1", "release-new-1", NOW,
    ).await.unwrap();
    assert_eq!(prior["id"], "release-earlier");
    assert!(replay_ports.submitted.lock().unwrap().is_empty());
}

#[tokio::test]
async fn submit_fails_closed_on_authority_build_and_changed_inputs() {
    // No organization.manage: refused before replay or facts.
    let mut denied = FakePorts::seeded();
    let error = submit_release_acceptance(
        &mut denied, &actor(&["pms.approve"]), &submit_input(), "k1", "release-x", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "RELEASE_REVIEW_AUTHORITY_REQUIRED");
    assert_eq!(error.kind, FailureKind::Forbidden);

    // Unbuilt artifact.
    let mut unbuilt_actor = actor(&["organization.manage"]);
    unbuilt_actor.software_version = "unbuilt".into();
    let mut unbuilt = FakePorts::seeded();
    let error = submit_release_acceptance(
        &mut unbuilt, &unbuilt_actor, &submit_input(), "k2", "release-x", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "RELEASE_BUILD_REQUIRED");

    // Setup no longer accepted.
    let mut changed = FakePorts::seeded();
    changed.facts.as_mut().unwrap().setup = Some(SetupFact { version: 3, status: "pending".into() });
    let error = submit_release_acceptance(
        &mut changed, &actor(&["organization.manage"]), &submit_input(), "k3", "release-x", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "RELEASE_INPUTS_CHANGED");
    assert!(changed.submitted.lock().unwrap().is_empty());

    // Malformed input (missing a criterion) refused before facts.
    let mut malformed = FakePorts::seeded();
    let mut bad = submit_input();
    bad["evidence"].as_array_mut().unwrap().pop();
    let error = submit_release_acceptance(
        &mut malformed, &actor(&["organization.manage"]), &bad, "k4", "release-x", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "RELEASE_ACCEPTANCE_INPUT_INVALID");
}

#[tokio::test]
async fn review_requires_independent_latest_current_reviewer() {
    let mut ports = FakePorts::seeded();
    let result = review_release_acceptance(
        &mut ports, &actor(&["pms.approve"]), "release-1", &review_input(), "review-key-1", NOW,
    ).await.unwrap();
    assert_eq!(result["version"], 5);
    assert_eq!(result["state"], "passed");
    assert_eq!(
        *ports.reviewed.lock().unwrap(),
        vec![("pms.approve".to_owned(), "hotel".to_owned(), 5)]
    );

    // Same person as the requester.
    let mut same_actor = actor(&["pms.approve"]);
    same_actor.user_id = "requester-9".into();
    let mut same = FakePorts::seeded();
    let error = review_release_acceptance(
        &mut same, &same_actor, "release-1", &review_input(), "k", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "INDEPENDENT_REVIEW_REQUIRED");

    // Superseded by a newer release.
    let mut old = FakePorts::seeded();
    old.latest = Some("release-2".into());
    let error = review_release_acceptance(
        &mut old, &actor(&["pms.approve"]), "release-1", &review_input(), "k", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "RELEASE_SUPERSEDED");

    // Legal criterion on a production release.
    let mut legal_actor = actor(&["legal.manage"]);
    legal_actor.software_version = "release-built-1".into();
    let mut wrong_scope = FakePorts::seeded();
    let error = review_release_acceptance(
        &mut wrong_scope, &legal_actor, "release-1",
        &json!({"expectedVersion": 4, "criterionId": "legal_ai", "state": "passed", "reason": "Legal criterion reviewed."}),
        "k", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "RELEASE_CRITERION_SCOPE");
    assert_eq!(error.kind, FailureKind::InvalidInput);

    // Stale version and missing row.
    let mut stale = FakePorts::seeded();
    let error = review_release_acceptance(
        &mut stale, &actor(&["pms.approve"]), "release-1",
        &json!({"expectedVersion": 3, "criterionId": "hotel", "state": "passed", "reason": "Hotel journey verified."}),
        "k", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "STALE_VERSION");

    let mut missing = FakePorts::seeded();
    missing.row = None;
    let error = review_release_acceptance(
        &mut missing, &actor(&["pms.approve"]), "release-404", &review_input(), "k", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "RELEASE_NOT_FOUND");
    assert_eq!(error.kind, FailureKind::NotFound);
}

#[tokio::test]
async fn revoke_and_evidence_bind_follow_the_retained_flow() {
    let mut ports = FakePorts::seeded();
    let revoked = revoke_release_acceptance(
        &mut ports, &actor(&["organization.manage"]), "release-1",
        &json!({"expectedVersion": 4, "reason": "Withdrawn by the requester."}),
        "revoke-key-1", NOW,
    ).await.unwrap();
    assert_eq!(revoked, json!({"id": "release-1", "version": 5, "state": "pending"}));

    let mut evidence_ports = FakePorts::seeded();
    let bound = bind_release_evidence(
        &mut evidence_ports, &actor(&["organization.manage"]), "release-1",
        &json!({"expectedVersion": 4, "attachmentSetIds": ["set-1"], "reason": "Sanitized evidence attached."}),
        "evidence-key-1", NOW,
    ).await.unwrap();
    assert_eq!(bound["version"], 5);
    assert_eq!(bound["manifest"][0]["linkId"], "link-1");
    assert_eq!(evidence_ports.calls(), vec![
        "authorize:organization.manage",
        "replay:release.acceptance.evidence.bind:release-1",
        "prepare",
        "commit",
    ]);

    // Revoked owner row is not found for evidence.
    let mut revoked_ports = FakePorts::seeded();
    revoked_ports.evidence_row = Some(ReleaseEvidenceRow { version: 4, revoked_at: Some(NOW) });
    let error = bind_release_evidence(
        &mut revoked_ports, &actor(&["organization.manage"]), "release-1",
        &json!({"expectedVersion": 4, "attachmentSetIds": ["set-1"], "reason": "Sanitized evidence attached."}),
        "k", NOW,
    ).await.unwrap_err();
    assert_eq!(error.code, "RELEASE_NOT_FOUND");
}

#[test]
fn owner_sql_is_the_registered_rendering() {
    assert_eq!(
        INSERT_ACCEPTANCE_SQL,
        "INSERT INTO company_release_acceptances(id,company_id,scope_version,software_version,configuration_revision,setup_version,evidence_sha256,evidence_json,requested_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)"
    );
    assert_eq!(
        REVOKE_RELEASE_SQL,
        "UPDATE company_release_acceptances SET revoked_at=$1,version=$2,updated_at=$3 WHERE company_id=$4 AND id=$5"
    );
    assert_eq!(
        LOCK_RELEASE_ROW_SQL,
        "SELECT id FROM company_release_acceptances WHERE company_id=$1 AND id=$2 FOR UPDATE"
    );
    assert!(UPSERT_GATE_REVIEW_SQL.contains("ON CONFLICT(release_id,criterion_id)"));
    assert_eq!(ReleaseAcceptanceWriteKind::Submit.operation(), "release.acceptance.submit");
    assert_eq!(ReleaseAcceptanceWriteKind::Evidence.operation(), "release.acceptance.evidence.bind");
}

struct Probe {
    seen: Mutex<Vec<String>>,
}

impl ReleaseAcceptanceWriteHttpBackend for Probe {
    fn execute<'a>(
        &'a self,
        request: ReleaseAcceptanceWriteHttpRequest<'a>,
    ) -> ReleaseAcceptanceWriteHttpFuture<'a, ReleaseAcceptanceWriteHttpResponse> {
        self.seen.lock().unwrap().push(format!(
            "{}:{}:{}",
            request.command.kind.operation(),
            request.command.id.as_deref().unwrap_or("-"),
            request.command.idempotency_key
        ));
        Box::pin(async {
            Ok(ReleaseAcceptanceWriteHttpResponse {
                data: json!({"id": "release-1", "version": 5, "state": "passed"}),
                context: json!({"companyId": "company-001"}),
            })
        })
    }
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes);
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn router_reviews_a_release_and_fails_closed() {
    let probe = Arc::new(Probe { seen: Mutex::new(Vec::new()) });
    let router = release_acceptance_write_router(vec![ReleaseAcceptanceWriteHttpTarget {
        host: "erpx-internal.example.test".into(),
        holding_slug: "erpx".into(),
        origin: "https://erpx-internal.example.test".into(),
        backend: probe.clone(),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
    });
    let body = review_input().to_string();
    let post = |extra: &str, key: Option<&str>| {
        format!(
            "POST /api/v1/holdings/erpx/business-readiness/releases/release-1/review HTTP/1.1\r\nHost: erpx-internal.example.test\r\nOrigin: https://erpx-internal.example.test\r\nContent-Type: application/json\r\n{}Connection: close\r\nContent-Length: {}\r\n\r\n{}",
            key.map(|key| format!("Idempotency-Key: {key}\r\n")).unwrap_or_default(),
            body.len(),
            extra.replace("{body}", &body),
        )
    };
    let (status, value) = http(addr, post("{body}", Some("review-key-001"))).await;
    assert_eq!(status, 200, "{value}");
    assert_eq!(value["data"]["version"], 5);
    assert_eq!(
        *probe.seen.lock().unwrap(),
        vec!["release.acceptance.review:release-1:review-key-001".to_owned()]
    );

    let (status, value) = http(addr, post("{body}", None)).await;
    assert_eq!(status, 422);
    assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

    let foreign = post("{body}", Some("review-key-001"))
        .replace("https://erpx-internal.example.test\r\nContent-Type", "https://evil.example.test\r\nContent-Type");
    let (status, value) = http(addr, foreign).await;
    assert_eq!(status, 403);
    assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    assert_eq!(probe.seen.lock().unwrap().len(), 1);

    let unknown = post("{body}", Some("review-key-001")).replace(
        "Host: erpx-internal.example.test",
        "Host: missing.example.test",
    );
    let (status, value) = http(addr, unknown).await;
    assert_eq!(status, 404);
    assert_eq!(value["error"]["code"], "NOT_FOUND");

    server.abort();
}
