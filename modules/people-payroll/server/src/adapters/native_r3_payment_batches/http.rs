//! Owner-local axum ingress for the payment-batch writes
//! (`POST .../people/payments/batches` (201), retry / approve /
//! export / confirm / import-result (200), `{data}` envelope).
//! Origin fence, `Idempotency-Key` presence gate
//! (`IDEMPOTENCY_KEY_REQUIRED`) and body schemas mirror the
//! retained catch-all POST preamble; the commit key-shape gate
//! runs in the Pg units.

use super::application::{
    BatchPorts, FailClosedFile, FailClosedFinanceStmts, FailClosedJournal, FailClosedStatutory,
    FilePort, FinanceStmtPort, JournalPort, StatutoryPort, approve_batch, confirm_batch,
    create_batch, export_batch, import_results, retry_batch,
};
use super::domain::{
    BatchActor, MAX_BODY, configuration_invalid, invalid, parse_confirm, parse_create,
    parse_expected_version, parse_import_csv, parse_synthetic_csv, valid_slug,
};
use super::postgres::PgPaymentBatches;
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BatchTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct BatchState {
    targets: BTreeMap<(String, String), (BatchTarget, Arc<BatchPorts>)>,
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
        "PEOPLE_PAYROLL_PAYMENT_BATCHES_REQUEST_INVALID",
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
        Some(value) if super::domain::valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(request_invalid()),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| super::domain::valid_id(value))
        .map(ToOwned::to_owned)
        .ok_or_else(request_invalid)
}

fn actor(headers: &HeaderMap) -> Result<BatchActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let role = unique_header(headers, CONTEXT_ROLE)?
        .filter(|value| super::domain::valid_id(value))
        .unwrap_or_default()
        .to_owned();
    Ok(BatchActor {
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
    entries: impl IntoIterator<Item = (BatchTarget, Arc<BatchPorts>)>,
) -> Result<BTreeMap<(String, String), (BatchTarget, Arc<BatchPorts>)>, BusinessError> {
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

fn finish(configured: BTreeMap<(String, String), (BatchTarget, Arc<BatchPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/payments/batches",
            post(create_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payments/batches/{id}/retry",
            post(retry_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payments/batches/{id}/approve",
            post(approve_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payments/batches/{id}/export",
            post(export_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payments/batches/{id}/confirm",
            post(confirm_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payments/batches/{id}/import-result",
            post(import_h),
        )
        .with_state(Arc::new(BatchState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/units per registered Holding
/// pool and composition-bound finance/file/statutory ports
/// (`router_with_ports_external`); the fail-closed defaults answer
/// 503 until bound.
pub fn router_with_ports_external(
    targets: Vec<(BatchTarget, DatabasePool)>,
    journal: Arc<dyn JournalPort>,
    files: Arc<dyn FilePort>,
    statutory: Arc<dyn StatutoryPort>,
    finance_stmts: Arc<dyn FinanceStmtPort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgPaymentBatches::new(pool));
                (
                    target,
                    Arc::new(BatchPorts {
                        reads: store.clone() as Arc<dyn super::application::BatchReads>,
                        journal: journal.clone(),
                        files: files.clone(),
                        statutory: statutory.clone(),
                        finance_stmts: finance_stmts.clone(),
                        unit: store as Arc<dyn super::application::BatchUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Fail-closed router (all composition ports unavailable).
pub fn router(targets: Vec<(BatchTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    router_with_ports_external(
        targets,
        Arc::new(FailClosedJournal),
        Arc::new(FailClosedFile),
        Arc::new(FailClosedStatutory),
        Arc::new(FailClosedFinanceStmts),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(BatchTarget, Arc<BatchPorts>)>,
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
    ports: Arc<BatchPorts>,
    actor: BatchActor,
    key: String,
}

async fn gate(
    state: &Arc<BatchState>,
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

async fn create_h(
    State(state): State<Arc<BatchState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_create(&body)?;
        create_batch(&gate.ports, &gate.actor, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, true)
}

async fn retry_h(
    State(state): State<Arc<BatchState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let expected_version = parse_expected_version(&body, true)?;
        retry_batch(
            &gate.ports,
            &gate.actor,
            &id,
            expected_version,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result, false)
}

async fn approve_h(
    State(state): State<Arc<BatchState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let expected_version = parse_expected_version(&body, false)?;
        approve_batch(
            &gate.ports,
            &gate.actor,
            &id,
            expected_version,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result, false)
}

async fn export_h(
    State(state): State<Arc<BatchState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let _body = body_of(request).await?;
        export_batch(&gate.ports, &gate.actor, &id, &slug, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

async fn confirm_h(
    State(state): State<Arc<BatchState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let rows = parse_confirm(&body)?;
        confirm_batch(&gate.ports, &gate.actor, &id, &rows, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

async fn import_h(
    State(state): State<Arc<BatchState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let csv = parse_import_csv(&body)?;
        let rows = parse_synthetic_csv(&csv)?;
        import_results(&gate.ports, &gate.actor, &id, &rows, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        BatchFuture, BatchReads, BatchUnit, FilePort, FinanceStmtPort, JournalPort, StatutoryPort,
    };
    use super::super::domain::{
        ApproveBatchRow, ApproveResult, BankTxRow, BatchActor, ConfirmBatchRow, ConfirmItemRow,
        ConfirmPlan, ConfirmResult, ConfirmRow, CreateInput, CreatePlan, CreateResult,
        ExportBatchRow, ExportItemPlan, ExportItemRow, ExportResult, InvoiceRow, JournalLine,
        JournalPlan, PayrollItemRow, PostedRow, PostingRow, RetryBatchRow, RetryResult, SourceRow,
        Stmt,
    };
    use super::*;

    struct ProbeReads;

    impl BatchReads for ProbeReads {
        fn duplicate_exists<'a>(
            &'a self,
            _c: &'a str,
            _t: &'a str,
            _s: &'a str,
        ) -> BatchFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn payroll_source<'a>(
            &'a self,
            _c: &'a str,
            _s: &'a str,
        ) -> BatchFuture<'a, Option<SourceRow>> {
            Box::pin(async move {
                Ok(Some(SourceRow {
                    status: "posted".into(),
                    currency: "THB".into(),
                }))
            })
        }
        fn posted_items<'a>(&'a self, _s: &'a str) -> BatchFuture<'a, Vec<PostedRow>> {
            Box::pin(async move {
                Ok(vec![PostedRow {
                    id: "item-1".into(),
                    engagement_id: Some("eng-1".into()),
                    net_minor: 9000,
                    currency: "THB".into(),
                    input_snapshot_json: Some(
                        "{\"payee\":{\"id\":\"person-1\",\"legal_name\":\"Legal One\",\"preferred_name\":null},\"engagement\":{\"person_id\":\"person-1\"}}"
                            .into(),
                    ),
                }])
            })
        }
        fn invoice<'a>(&'a self, _c: &'a str, _s: &'a str) -> BatchFuture<'a, Option<InvoiceRow>> {
            Box::pin(async move { Ok(None) })
        }
        fn bank_account_exists<'a>(
            &'a self,
            _b: &'a str,
            _c: &'a str,
            _cu: &'a str,
        ) -> BatchFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn retry_batch<'a>(
            &'a self,
            _c: &'a str,
            _b: &'a str,
        ) -> BatchFuture<'a, Option<RetryBatchRow>> {
            Box::pin(async move {
                Ok(Some(RetryBatchRow {
                    source_type: "payroll".into(),
                    source_id: "run-1".into(),
                    status: "partially_settled".into(),
                    version: 2,
                }))
            })
        }
        fn failed_count<'a>(&'a self, _b: &'a str) -> BatchFuture<'a, i64> {
            Box::pin(async move { Ok(1) })
        }
        fn approve_batch<'a>(
            &'a self,
            _c: &'a str,
            _b: &'a str,
        ) -> BatchFuture<'a, Option<ApproveBatchRow>> {
            Box::pin(async move {
                Ok(Some(ApproveBatchRow {
                    status: "draft".into(),
                    version: 1,
                    source_type: "payroll".into(),
                    created_by: "other-user".into(),
                    retry_requested_by: None,
                }))
            })
        }
        fn export_batch<'a>(
            &'a self,
            _c: &'a str,
            _b: &'a str,
        ) -> BatchFuture<'a, Option<ExportBatchRow>> {
            Box::pin(async move {
                Ok(Some(ExportBatchRow {
                    id: "batch-1".into(),
                    status: "approved".into(),
                    version: 2,
                    source_type: "payroll".into(),
                    source_id: "run-1".into(),
                    format_code: "generic-csv".into(),
                    retry_requested_by: None,
                }))
            })
        }
        fn export_items<'a>(
            &'a self,
            _b: &'a str,
            _s: &'a str,
        ) -> BatchFuture<'a, Vec<ExportItemRow>> {
            Box::pin(async move {
                Ok(vec![ExportItemRow {
                    id: "payitem-1".into(),
                    reference: "PAY-run-1-item-1".into(),
                    person_id: Some("person-1".into()),
                    payee_name: "Legal One".into(),
                    amount_minor: 9000,
                    currency: "THB".into(),
                }])
            })
        }
        fn export_posted<'a>(
            &'a self,
            _s: &'a str,
            _r: &'a str,
        ) -> BatchFuture<'a, Option<PostedRow>> {
            Box::pin(async move {
                Ok(Some(PostedRow {
                    id: "item-1".into(),
                    engagement_id: Some("eng-1".into()),
                    net_minor: 9000,
                    currency: "THB".into(),
                    input_snapshot_json: Some(
                        "{\"payee\":{\"id\":\"person-1\",\"legal_name\":\"Legal One\",\"preferred_name\":null},\"engagement\":{\"person_id\":\"person-1\"}}"
                            .into(),
                    ),
                }))
            })
        }
        fn confirm_batch<'a>(
            &'a self,
            _c: &'a str,
            _b: &'a str,
        ) -> BatchFuture<'a, Option<ConfirmBatchRow>> {
            Box::pin(async move {
                Ok(Some(ConfirmBatchRow {
                    id: "batch-1".into(),
                    status: "exported".into(),
                    version: 3,
                    source_type: "expense".into(),
                    source_id: "exp-1".into(),
                    currency: "THB".into(),
                    bank_account_id: None,
                }))
            })
        }
        fn confirm_items<'a>(&'a self, _b: &'a str) -> BatchFuture<'a, Vec<ConfirmItemRow>> {
            Box::pin(async move {
                Ok(vec![ConfirmItemRow {
                    id: "payitem-1".into(),
                    reference: "PAY-1".into(),
                    status: "outstanding".into(),
                    amount_minor: 9000,
                    engagement_id: None,
                }])
            })
        }
        fn confirm_posting<'a>(
            &'a self,
            _c: &'a str,
            _s: &'a str,
        ) -> BatchFuture<'a, Option<PostingRow>> {
            Box::pin(async move { Ok(None) })
        }
        fn payables<'a>(&'a self, _j: &'a str) -> BatchFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn confirm_bank_account<'a>(
            &'a self,
            _b: &'a str,
            _c: &'a str,
            _ch: &'a str,
            _cu: &'a str,
        ) -> BatchFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn bank_transaction<'a>(
            &'a self,
            _c: &'a str,
            _t: &'a str,
        ) -> BatchFuture<'a, Option<BankTxRow>> {
            Box::pin(async move { Ok(None) })
        }
        fn confirm_periods<'a>(&'a self, _c: &'a str, _d: &'a str) -> BatchFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn confirm_payroll_item<'a>(
            &'a self,
            _s: &'a str,
            _e: Option<&'a str>,
            _a: i64,
        ) -> BatchFuture<'a, Option<PayrollItemRow>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct ProbeJournal;
    impl JournalPort for ProbeJournal {
        fn prepare<'a>(
            &'a self,
            _a: &'a BatchActor,
            _ch: &'a str,
            _p: &'a str,
            _e: &'a str,
            _c: &'a str,
            _m: &'a str,
            _t: &'a str,
            _s: &'a str,
            _l: &'a [JournalLine],
            _k: &'a str,
        ) -> BatchFuture<'a, JournalPlan> {
            Box::pin(async move {
                Ok(JournalPlan {
                    journal_id: "journal-1".into(),
                    steps: Vec::new(),
                })
            })
        }
    }

    struct ProbeFile;
    impl FilePort for ProbeFile {
        fn put<'a>(
            &'a self,
            _a: &'a BatchActor,
            _k: &'a str,
            _c: &'a str,
            _f: &'a str,
            _s: &'a str,
        ) -> BatchFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct ProbeStatutory;
    impl StatutoryPort for ProbeStatutory {
        fn assert_ready<'a>(&'a self, _a: &'a BatchActor, _r: &'a str) -> BatchFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct ProbeFinance;
    impl FinanceStmtPort for ProbeFinance {
        fn invoice_version<'a>(
            &'a self,
            _a: &'a BatchActor,
            _s: &'a str,
            _n: i64,
        ) -> BatchFuture<'a, Vec<Stmt>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn bank_match<'a>(
            &'a self,
            _a: &'a BatchActor,
            _i: &'a str,
            _t: &'a str,
            _v: i64,
        ) -> BatchFuture<'a, Vec<Stmt>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    struct ProbeUnit;
    impl BatchUnit for ProbeUnit {
        fn replay_create<'a>(
            &'a self,
            _a: &'a BatchActor,
            _j: &'a str,
            _k: &'a str,
        ) -> BatchFuture<'a, Option<CreateResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_retry<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> BatchFuture<'a, Option<RetryResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_approve<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> BatchFuture<'a, Option<ApproveResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_export<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> BatchFuture<'a, Option<ExportResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_confirm<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> BatchFuture<'a, Option<ConfirmResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_create<'a>(
            &'a self,
            _a: &'a BatchActor,
            _i: &'a CreateInput,
            p: &'a CreatePlan,
            _k: &'a str,
            _n: i64,
        ) -> BatchFuture<'a, CreateResult> {
            let (id, total, count) = (p.batch_id.clone(), p.total_minor, p.items.len() as i64);
            Box::pin(async move {
                Ok(CreateResult {
                    id,
                    status: "draft".into(),
                    total_minor: total,
                    item_count: count,
                })
            })
        }
        fn commit_retry<'a>(
            &'a self,
            _a: &'a BatchActor,
            b: &'a str,
            v: i64,
            failed: i64,
            _k: &'a str,
            _n: i64,
        ) -> BatchFuture<'a, RetryResult> {
            let b = b.to_owned();
            Box::pin(async move {
                Ok(RetryResult {
                    id: b,
                    status: "draft".into(),
                    version: v + 1,
                    retry_items: failed,
                })
            })
        }
        fn commit_approve<'a>(
            &'a self,
            _a: &'a BatchActor,
            b: &'a str,
            v: i64,
            _k: &'a str,
            _n: i64,
        ) -> BatchFuture<'a, ApproveResult> {
            let b = b.to_owned();
            Box::pin(async move {
                Ok(ApproveResult {
                    id: b,
                    status: "approved".into(),
                    version: v + 1,
                })
            })
        }
        fn commit_export<'a>(
            &'a self,
            _a: &'a BatchActor,
            b: &'a ExportBatchRow,
            items: &'a [ExportItemPlan],
            _e: &'a str,
            fk: &'a str,
            cs: &'a str,
            total: i64,
            _k: &'a str,
            _n: i64,
        ) -> BatchFuture<'a, ExportResult> {
            let (id, fk, cs, count) = (
                b.id.clone(),
                fk.to_owned(),
                cs.to_owned(),
                items.len() as i64,
            );
            Box::pin(async move {
                Ok(ExportResult {
                    id,
                    status: "exported".into(),
                    file_key: fk,
                    checksum: cs,
                    item_count: count,
                    total_minor: total,
                    synthetic: true,
                })
            })
        }
        fn commit_confirm<'a>(
            &'a self,
            _a: &'a BatchActor,
            b: &'a ConfirmBatchRow,
            rows: &'a [ConfirmRow],
            _p: &'a [ConfirmPlan],
            status: &'a str,
            _k: &'a str,
            _n: i64,
        ) -> BatchFuture<'a, ConfirmResult> {
            let (id, status) = (b.id.clone(), status.to_owned());
            let (confirmed, failed) = (
                rows.iter().filter(|r| r.status == "confirmed").count() as i64,
                rows.iter().filter(|r| r.status == "failed").count() as i64,
            );
            Box::pin(async move {
                Ok(ConfirmResult {
                    id,
                    status,
                    confirmed,
                    failed,
                })
            })
        }
    }

    fn ports() -> Arc<BatchPorts> {
        Arc::new(BatchPorts {
            reads: Arc::new(ProbeReads),
            journal: Arc::new(ProbeJournal),
            files: Arc::new(ProbeFile),
            statutory: Arc::new(ProbeStatutory),
            finance_stmts: Arc::new(ProbeFinance),
            unit: Arc::new(ProbeUnit),
        })
    }

    fn target() -> BatchTarget {
        BatchTarget {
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
    async fn batch_wire_and_gates() {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await
                .unwrap();
        });
        let base = "/api/v1/holdings/acme/people/payments/batches";
        let (status, body) = http(
            addr,
            request(
                base,
                Some("key-0001"),
                "payroll.payment.prepare",
                "{\"sourceType\":\"payroll\",\"sourceId\":\"run-1\"}",
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(body["data"]["status"], "draft");
        assert_eq!(body["data"]["totalMinor"], 9000);

        let (status, body) = http(
            addr,
            request(
                &format!("{base}/batch-1/retry"),
                Some("key-0002"),
                "payroll.payment.prepare",
                "{\"expectedVersion\":2}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "draft");
        assert_eq!(body["data"]["retryItems"], 1);

        let (status, body) = http(
            addr,
            request(
                &format!("{base}/batch-1/approve"),
                Some("key-0003"),
                "finance.pay",
                "{\"expectedVersion\":1}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "approved");

        let (status, body) = http(
            addr,
            request(
                &format!("{base}/batch-1/export"),
                Some("key-0004"),
                "payroll.payment.execute",
                "{}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "exported");
        assert_eq!(body["data"]["synthetic"], true);

        let (status, body) = http(
            addr,
            request(
                &format!("{base}/batch-1/confirm"),
                Some("key-0005"),
                "finance.pay",
                "{\"rows\":[{\"reference\":\"PAY-1\",\"status\":\"failed\"}]}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "partially_settled");
        assert_eq!(body["data"]["failed"], 1);

        let import_body = "{\"csv\":\"reference,status,confirmation_ref,bank_transaction_id,bank_version\\nPAY-1,failed,,,\"}";
        let (status, body) = http(
            addr,
            request(
                &format!("{base}/batch-1/import-result"),
                Some("key-0006"),
                "finance.pay",
                import_body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["failed"], 1);

        let (status, body) = http(addr, request(base, None, "payroll.payment.prepare", "{}")).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    }
}
