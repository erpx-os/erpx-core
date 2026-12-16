//! Owner-local axum ingress for the payroll recovery writes
//! `POST .../people/payroll/runs/{id}/recoveries`,
//! `POST .../people/payroll/recoveries/{id}/consent`,
//! `POST .../people/payroll/recoveries/{id}/review` and
//! `POST .../people/payroll/recoveries/{id}/recognize` (retained
//! request answers 201, the rest 200, `{data}` envelope). Origin
//! fence, `Idempotency-Key` presence gate
//! (`IDEMPOTENCY_KEY_REQUIRED`) and strict body schemas mirror
//! the retained catch-all POST preamble; the commit key-shape
//! gate runs in the Pg units. No TypeScript fallback.

use super::application::{
    JournalPort, ModulePort, MoneyPort, RecoveryPorts, RecoveryReads, RecoveryUnit,
    consent_recovery, recognize_recovery, request_recovery, review_recovery,
};
use super::domain::{
    MAX_BODY, RecoveryActor, configuration_invalid, invalid, parse_consent, parse_recognize,
    parse_request, parse_review, valid_id, valid_slug,
};
use super::postgres::PgRecoveries;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct RecoveryState {
    targets: BTreeMap<(String, String), (RecoveryTarget, Arc<RecoveryPorts>)>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn request_invalid() -> BusinessError {
    invalid(
        "PEOPLE_PAYROLL_RECOVERIES_REQUEST_INVALID",
        "Use one bounded context header value.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(request_invalid()),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(ToOwned::to_owned)
        .ok_or_else(request_invalid)
}

fn actor(headers: &HeaderMap) -> Result<RecoveryActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let role = unique_header(headers, CONTEXT_ROLE)?
        .filter(|value| valid_id(value))
        .unwrap_or_default()
        .to_owned();
    Ok(RecoveryActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        role,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (RecoveryTarget, Arc<RecoveryPorts>)>,
) -> Result<BTreeMap<(String, String), (RecoveryTarget, Arc<RecoveryPorts>)>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || target.origin.is_empty()
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(configured: BTreeMap<(String, String), (RecoveryTarget, Arc<RecoveryPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/recoveries",
            post(request_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/recoveries/{id}/consent",
            post(consent_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/recoveries/{id}/review",
            post(review_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/recoveries/{id}/recognize",
            post(recognize_h),
        )
        .with_state(Arc::new(RecoveryState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/units per registered Holding
/// pool; the finance money/journal and PMS module ports are
/// composition-bound, so there is no pool-only constructor —
/// without them the slice fails closed at configuration time
/// rather than falling back.
pub fn router_with_ports_external(
    targets: Vec<(RecoveryTarget, DatabasePool)>,
    money: Arc<dyn MoneyPort>,
    journal: Arc<dyn JournalPort>,
    module: Arc<dyn ModulePort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgRecoveries::new(pool));
                (
                    target,
                    Arc::new(RecoveryPorts {
                        reads: store.clone() as Arc<dyn RecoveryReads>,
                        money: money.clone(),
                        journal: journal.clone(),
                        module: module.clone(),
                        unit: store as Arc<dyn RecoveryUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(RecoveryTarget, Arc<RecoveryPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

struct Gate {
    ports: Arc<RecoveryPorts>,
    actor: RecoveryActor,
    key: String,
}

async fn gate(
    state: &Arc<RecoveryState>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<Gate, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    let (target, ports) = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)?;
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin for this action.",
        ));
    }
    let key = unique_header(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."))?
        .to_owned();
    let actor = actor(headers)?;
    Ok(Gate { ports, actor, key })
}

async fn body_of(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Use a bounded JSON body."))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("VALIDATION_FAILED", "Use a JSON object body."))
}

fn respond<T: serde::Serialize>(result: Result<T, BusinessError>, created: bool) -> Response {
    match result {
        Ok(data) => {
            let status = if created {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (status, Json(serde_json::json!({"data": data}))).into_response()
        }
        Err(error) => error_response(error),
    }
}

fn recovery_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAYROLL_RECOVERY_NOT_FOUND",
        "Payroll recovery not found in this Company.",
    )
}

fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAYROLL_ADJUSTMENT_SOURCE_NOT_FOUND",
        "Select a posted statutory employee item in this Company.",
    )
}

async fn request_h(
    State(state): State<Arc<RecoveryState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_request(&body)?;
        if !valid_id(&id) {
            return Err(source_not_found());
        }
        request_recovery(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, true)
}

async fn consent_h(
    State(state): State<Arc<RecoveryState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_consent(&body)?;
        if !valid_id(&id) {
            return Err(recovery_not_found());
        }
        consent_recovery(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

async fn review_h(
    State(state): State<Arc<RecoveryState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_review(&body)?;
        if !valid_id(&id) {
            return Err(recovery_not_found());
        }
        review_recovery(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

async fn recognize_h(
    State(state): State<Arc<RecoveryState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_recognize(&body)?;
        if !valid_id(&id) {
            return Err(recovery_not_found());
        }
        recognize_recovery(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        JournalPort, ModulePort, MoneyPort, RecognizePlan, RecoveryFuture, RecoveryReads,
        RecoveryUnit, RequestPlan,
    };
    use super::super::domain::{
        ConsentInput, ConsentResult, EmployeeRow, JournalLine, JournalPlan, MoneyPlan, OriginRow,
        PaidRow, RecognizeInput, RecognizeResult, RecoveryActor, RecoveryRow, RequestInput,
        RequestResult, ReviewInput, ReviewResult, SlipRow, Stmt,
    };
    use super::*;

    struct ProbeReads;

    impl RecoveryReads for ProbeReads {
        fn recovery_row<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _id: &'a str,
        ) -> RecoveryFuture<'a, Option<RecoveryRow>> {
            Box::pin(async move {
                Ok(Some(RecoveryRow {
                    status: "consent_pending".into(),
                    version: 1,
                    employee_user_id: "user-2".into(),
                    person_id: "person-1".into(),
                    engagement_id: "eng-1".into(),
                    requested_by: "user-9".into(),
                    reviewed_by: None,
                    amount_minor: 500,
                    installment_count: 2,
                    first_deduction_period: "2026-03-01".into(),
                    reason: "overpayment recovery reason".into(),
                    source_ref: "source-ref-1".into(),
                    original_run_id: "run-1".into(),
                    original_item_id: "item-1".into(),
                    source_snapshot_json: "{}".into(),
                    source_digest: "d1".into(),
                    policy_json: "{}".into(),
                    policy_digest: "p1".into(),
                    consent_at: None,
                    consent_sha256: None,
                    journal_id: None,
                    legal_basis_ref: None,
                }))
            })
        }
        fn original_source<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _r: &'a str,
            _i: &'a str,
        ) -> RecoveryFuture<'a, OriginRow> {
            Box::pin(async move {
                Ok(OriginRow {
                    run_version: 7,
                    run_period_end: "2026-02-28".into(),
                    run_pay_group_id: "grp-1".into(),
                    run_json: "{}".into(),
                    item_json: "{}".into(),
                    item_engagement_id: "eng-1".into(),
                    item_net_minor: 1000,
                    slips: vec![SlipRow {
                        id: "slip-1".into(),
                        source_digest: None,
                        export_sha256: None,
                    }],
                })
            })
        }
        fn request_employee<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _e: &'a str,
        ) -> RecoveryFuture<'a, Option<EmployeeRow>> {
            Box::pin(async move {
                Ok(Some(EmployeeRow {
                    person_id: "person-1".into(),
                    user_id: "user-2".into(),
                    legal_name: "Ann Example".into(),
                }))
            })
        }
        fn request_paid<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _r: &'a str,
            _p: &'a str,
        ) -> RecoveryFuture<'a, Vec<PaidRow>> {
            Box::pin(async move {
                Ok(vec![PaidRow {
                    batch_id: "batch-1".into(),
                    settlement_id: "settle-1".into(),
                    journal_id: None,
                    reference: None,
                    amount_minor: 1000,
                    settled_at: None,
                }])
            })
        }
        fn consent_name<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _p: &'a str,
        ) -> RecoveryFuture<'a, Option<String>> {
            Box::pin(async move { Ok(Some("Ann Example".into())) })
        }
        fn recognize_mapping<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _p: &'a str,
        ) -> RecoveryFuture<'a, Option<super::super::domain::MappingRow>> {
            Box::pin(async move { Ok(None) })
        }
        fn chart_currency<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _c: &'a str,
        ) -> RecoveryFuture<'a, Option<String>> {
            Box::pin(async move { Ok(Some("THB".into())) })
        }
        fn current_permission<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _p: &'a str,
        ) -> RecoveryFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
    }

    struct ProbeMoney;
    impl MoneyPort for ProbeMoney {
        fn snapshot<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _t: &'a str,
            _s: &'a str,
            _k: &'a str,
            _d: &'a str,
            _c: &'a str,
            _sc: i64,
            _u: &'a str,
        ) -> RecoveryFuture<'a, MoneyPlan> {
            Box::pin(async move {
                Ok(MoneyPlan {
                    currency_scale: 2,
                    amount_units: "500".into(),
                    usd_units: "500".into(),
                    rate_id: None,
                    used_latest_fallback: false,
                    captured_at: 1,
                })
            })
        }
    }

    struct ProbeJournal;
    impl JournalPort for ProbeJournal {
        fn prepare<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _ch: &'a str,
            _p: &'a str,
            _e: &'a str,
            _c: &'a str,
            _m: &'a str,
            _t: &'a str,
            _s: &'a str,
            _l: &'a [JournalLine],
            _k: &'a str,
        ) -> RecoveryFuture<'a, JournalPlan> {
            Box::pin(async move {
                Ok(JournalPlan {
                    journal_id: "journal-1".into(),
                    steps: Vec::new(),
                })
            })
        }
    }

    struct ProbeModule;
    impl ModulePort for ProbeModule {
        fn assert_enabled<'a>(&'a self, _a: &'a RecoveryActor) -> RecoveryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn feature_guards<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            _k: &'a str,
        ) -> RecoveryFuture<'a, Vec<Stmt>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    struct ProbeUnit;
    impl RecoveryUnit for ProbeUnit {
        fn replay_request<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> RecoveryFuture<'a, Option<RequestResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_consent<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> RecoveryFuture<'a, Option<ConsentResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_review<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> RecoveryFuture<'a, Option<ReviewResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_recognize<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> RecoveryFuture<'a, Option<RecognizeResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_request<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            run_id: &'a str,
            _i: &'a RequestInput,
            _p: &'a RequestPlan,
            key: &'a str,
            _n: i64,
        ) -> RecoveryFuture<'a, RequestResult> {
            let id = format!("payroll-recovery-{key}");
            let run_id = run_id.to_owned();
            Box::pin(async move {
                Ok(RequestResult {
                    id,
                    status: "consent_pending".into(),
                    version: 1,
                    run_id,
                })
            })
        }
        fn commit_consent<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            id: &'a str,
            input: &'a ConsentInput,
            _h: Option<&'a str>,
            checksum: Option<&'a str>,
            _k: &'a str,
            _n: i64,
        ) -> RecoveryFuture<'a, ConsentResult> {
            let id = id.to_owned();
            let version = input.expected_version + 1;
            let checksum = checksum.map(str::to_owned);
            Box::pin(async move {
                Ok(ConsentResult {
                    id,
                    status: "review_pending".into(),
                    version,
                    agreement_checksum: checksum,
                })
            })
        }
        fn commit_review<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            id: &'a str,
            input: &'a ReviewInput,
            _p: &'a str,
            _s: &'a str,
            _d: &'a str,
            _k: &'a str,
            _n: i64,
        ) -> RecoveryFuture<'a, ReviewResult> {
            let id = id.to_owned();
            let version = input.expected_version + 1;
            Box::pin(async move {
                Ok(ReviewResult {
                    id,
                    status: "approved".into(),
                    version,
                })
            })
        }
        fn commit_recognize<'a>(
            &'a self,
            _a: &'a RecoveryActor,
            id: &'a str,
            _i: &'a RecognizeInput,
            _r: &'a RecoveryRow,
            plan: &'a RecognizePlan,
            _k: &'a str,
            _n: i64,
        ) -> RecoveryFuture<'a, RecognizeResult> {
            let id = id.to_owned();
            let journal_id = plan.journal_id.clone();
            let advance_id = plan.advance_id.clone();
            Box::pin(async move {
                Ok(RecognizeResult {
                    id,
                    status: "recognized".into(),
                    version: 4,
                    journal_id,
                    advance_id,
                })
            })
        }
    }

    fn ports() -> Arc<RecoveryPorts> {
        Arc::new(RecoveryPorts {
            reads: Arc::new(ProbeReads),
            money: Arc::new(ProbeMoney),
            journal: Arc::new(ProbeJournal),
            module: Arc::new(ProbeModule),
            unit: Arc::new(ProbeUnit),
        })
    }

    fn target() -> RecoveryTarget {
        RecoveryTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports()), (target(), ports())]).is_err());
        assert!(router_with_ports(vec![]).is_err());
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn request(path: &str, key: Option<&str>, permissions: &str, body: &str) -> String {
        let mut lines = vec![
            format!("POST {path} HTTP/1.1"),
            "Host: acme.test".to_owned(),
            "Origin: https://acme.test".to_owned(),
            "x-erpx-context-company: co-1".to_owned(),
            "x-erpx-context-user: user-1".to_owned(),
            "x-erpx-context-assignment: asg-1".to_owned(),
            "x-erpx-context-role: payroll".to_owned(),
            format!("x-erpx-context-permissions: {permissions}"),
            "Content-Type: application/json".to_owned(),
            format!("Content-Length: {}", body.len()),
            "Connection: close".to_owned(),
        ];
        if let Some(key) = key {
            lines.push(format!("Idempotency-Key: {key}"));
        }
        format!("{}\r\n\r\n{}", lines.join("\r\n"), body)
    }

    #[tokio::test]
    async fn request_answers_201_and_consent_hides_other_employee() {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await
                .unwrap();
        });
        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/runs/run-1/recoveries",
                Some("key-0001"),
                "payroll.prepare",
                "{\"expectedVersion\":7,\"originalItemId\":\"item-1\",\"sourceRef\":\"source-ref-1\",\"amountMinor\":500,\"installmentCount\":2,\"firstDeductionPeriod\":\"2026-03-01\",\"reason\":\"overpayment recovery reason\",\"evidenceRef\":\"evidence-1\"}",
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(body["data"]["id"], "payroll-recovery-key-0001");
        assert_eq!(body["data"]["runId"], "run-1");

        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/recoveries/payroll-recovery-key-0001/consent",
                Some("key-0002"),
                "self.requests",
                "{\"expectedVersion\":1,\"action\":\"consent\",\"signedName\":\"Ann Example\",\"agreementAcknowledged\":true,\"reason\":\"I agree to this recovery\"}",
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "PAYROLL_RECOVERY_NOT_FOUND");
        assert_eq!(
            body["error"]["message"],
            "Only the original employee may decide this specific recovery agreement."
        );
    }
}
