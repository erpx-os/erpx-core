//! Owner-local axum ingress for the other-liability remittance
//! writes (`POST .../people/payroll/runs/{id}/other-remittances`,
//! `.../bank-evidence`, `.../bank-evidence/ignore` — each with
//! `Cache-Control: private, no-store` on success) and the
//! statutory remit (`POST .../people/payroll/runs/{id}/remit`);
//! all answer 200, `{data}` envelope. Origin fence,
//! `Idempotency-Key` presence gate (`IDEMPOTENCY_KEY_REQUIRED`)
//! and body schemas mirror the retained catch-all POST preamble;
//! the commit key-shape gate runs in the Pg units.

use super::application::{
    BankPort, FailClosedBank, FailClosedJournal, FailClosedModule, FailClosedMoney,
    FailClosedStatutory, JournalPort, ModulePort, MoneyPort, RemitPorts, StatutoryPort,
    ignore_bank_evidence, import_bank_evidence, remit_other, remit_statutory,
};
use super::domain::{
    MAX_BODY, RemitActor, configuration_invalid, invalid, parse_bank_ignore, parse_bank_import,
    parse_remit_other, parse_remit_statutory, valid_slug,
};
use super::postgres::PgOtherRemittances;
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
pub struct RemitTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct RemitState {
    targets: BTreeMap<(String, String), (RemitTarget, Arc<RemitPorts>)>,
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
        "PEOPLE_PAYROLL_OTHER_REMITTANCES_REQUEST_INVALID",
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

fn actor(headers: &HeaderMap) -> Result<RemitActor, BusinessError> {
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
    Ok(RemitActor {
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
    entries: impl IntoIterator<Item = (RemitTarget, Arc<RemitPorts>)>,
) -> Result<BTreeMap<(String, String), (RemitTarget, Arc<RemitPorts>)>, BusinessError> {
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

fn finish(configured: BTreeMap<(String, String), (RemitTarget, Arc<RemitPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/other-remittances",
            post(remit_other_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/other-remittances/bank-evidence",
            post(bank_import_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/other-remittances/bank-evidence/ignore",
            post(bank_ignore_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/remit",
            post(remit_statutory_h),
        )
        .with_state(Arc::new(RemitState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/units per registered Holding
/// pool and composition-bound finance ports
/// (`router_with_ports_external`); the fail-closed defaults answer
/// 503 until bound.
pub fn router_with_ports_external(
    targets: Vec<(RemitTarget, DatabasePool)>,
    journal: Arc<dyn JournalPort>,
    money: Arc<dyn MoneyPort>,
    bank: Arc<dyn BankPort>,
    statutory: Arc<dyn StatutoryPort>,
    module: Arc<dyn ModulePort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgOtherRemittances::new(pool));
                (
                    target,
                    Arc::new(RemitPorts {
                        reads: store.clone() as Arc<dyn super::application::RemitReads>,
                        journal: journal.clone(),
                        money: money.clone(),
                        bank: bank.clone(),
                        statutory: statutory.clone(),
                        module: module.clone(),
                        unit: store as Arc<dyn super::application::RemitUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Fail-closed router (all composition ports unavailable).
pub fn router(targets: Vec<(RemitTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    router_with_ports_external(
        targets,
        Arc::new(FailClosedJournal),
        Arc::new(FailClosedMoney),
        Arc::new(FailClosedBank),
        Arc::new(FailClosedStatutory),
        Arc::new(FailClosedModule),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(RemitTarget, Arc<RemitPorts>)>,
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
    ports: Arc<RemitPorts>,
    actor: RemitActor,
    key: String,
}

async fn gate(
    state: &Arc<RemitState>,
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

fn respond_no_store<T: serde::Serialize>(result: Result<T, BusinessError>) -> Response {
    let mut response = respond(result, false);
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, no-store"),
    );
    response
}

async fn remit_other_h(
    State(state): State<Arc<RemitState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_remit_other(&body)?;
        remit_other(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond_no_store(result)
}

async fn bank_import_h(
    State(state): State<Arc<RemitState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_bank_import(&body)?;
        import_bank_evidence(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond_no_store(result)
}

async fn bank_ignore_h(
    State(state): State<Arc<RemitState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_bank_ignore(&body)?;
        ignore_bank_evidence(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond_no_store(result)
}

async fn remit_statutory_h(
    State(state): State<Arc<RemitState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_remit_statutory(&body)?;
        remit_statutory(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result, false)
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        BankPort, JournalPort, ModulePort, MoneyPort, RemitFuture, RemitReads, RemitUnit,
        StatBankTxRow, StatutoryPort,
    };
    use super::super::domain::{
        BankIgnoreInput, BankIgnoreResult, BankImportInput, BankImportPlan, BankImportPublic,
        FinanceState, JournalLine, JournalPlan, MoneyPlan, PostedRunRow, RemitActor,
        RemitOtherInput, RemitOtherResult, RemitStatutoryInput, RemitStatutoryResult, SourceImage,
        Stmt,
    };
    use super::*;
    use serde_json::json;

    fn test_source() -> SourceImage {
        SourceImage {
            run: json!({"id":"run-1","company_id":"co-1","version":2,"currency":"THB","period_end":"2026-09-30"}),
            journal_id: "journal-0".into(),
            posting_command_id: "post-1".into(),
            image: "[]".into(),
            identity: "src".into(),
        }
    }

    fn test_state() -> FinanceState {
        FinanceState {
            header: json!({"chart_id":"chart-1"}),
            lines: vec![
                json!({"account_id":"acc-1","credit_minor":1000,"debit_minor":0,"description":"Payroll benefit contributions payable"}),
            ],
            references: Default::default(),
            remittances: Vec::new(),
            evidence: Vec::new(),
        }
    }

    struct ProbeReads;

    impl RemitReads for ProbeReads {
        fn other_source<'a>(
            &'a self,
            _c: &'a str,
            _r: &'a str,
        ) -> RemitFuture<'a, Option<SourceImage>> {
            Box::pin(async move { Ok(Some(test_source())) })
        }
        fn schema_available<'a>(&'a self) -> RemitFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn finance_state<'a>(
            &'a self,
            _c: &'a str,
            _s: &'a SourceImage,
        ) -> RemitFuture<'a, Option<FinanceState>> {
            Box::pin(async move { Ok(Some(test_state())) })
        }
        fn journal_image<'a>(
            &'a self,
            _c: &'a str,
            _j: &'a str,
        ) -> RemitFuture<'a, Option<serde_json::Value>> {
            Box::pin(async move { Ok(Some(json!({}))) })
        }
        fn money_image<'a>(
            &'a self,
            _c: &'a str,
            _r: &'a str,
        ) -> RemitFuture<'a, Option<serde_json::Value>> {
            Box::pin(async move { Ok(Some(json!({}))) })
        }
        fn posted_run<'a>(
            &'a self,
            _c: &'a str,
            _r: &'a str,
        ) -> RemitFuture<'a, Option<PostedRunRow>> {
            Box::pin(async move {
                Ok(Some(PostedRunRow {
                    id: "run-1".into(),
                    version: 2,
                    currency: "THB".into(),
                    period_end: "2026-09-30".into(),
                    chart_id: "chart-1".into(),
                    journal_id: "journal-0".into(),
                }))
            })
        }
        fn statutory_credits<'a>(
            &'a self,
            _j: &'a str,
            _d: &'a str,
        ) -> RemitFuture<'a, Vec<(String, i64)>> {
            Box::pin(async move { Ok(vec![("acc-tax".into(), 5000)]) })
        }
        fn statutory_remitted<'a>(&'a self, _r: &'a str, _k: &'a str) -> RemitFuture<'a, i64> {
            Box::pin(async move { Ok(1000) })
        }
        fn remit_bank_tx<'a>(
            &'a self,
            _c: &'a str,
            _t: &'a str,
        ) -> RemitFuture<'a, Option<StatBankTxRow>> {
            Box::pin(async move {
                Ok(Some(StatBankTxRow {
                    id: "tx-1".into(),
                    version: 1,
                    amount_minor: -1500,
                    currency: "THB".into(),
                    match_status: "unmatched".into(),
                    transaction_date: "2026-10-05".into(),
                    external_id: "REF-1".into(),
                    bank_account: "bank-1".into(),
                }))
            })
        }
        fn remit_bank_account<'a>(
            &'a self,
            _c: &'a str,
            _b: &'a str,
            _ch: &'a str,
            _cu: &'a str,
        ) -> RemitFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn remit_periods<'a>(&'a self, _c: &'a str, _d: &'a str) -> RemitFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(vec!["period-1".into()]) })
        }
    }

    struct ProbeJournal;
    impl JournalPort for ProbeJournal {
        fn prepare<'a>(
            &'a self,
            _a: &'a RemitActor,
            _ch: &'a str,
            _p: &'a str,
            _e: &'a str,
            _c: &'a str,
            _m: &'a str,
            _t: &'a str,
            _s: &'a str,
            _l: &'a [JournalLine],
            _k: &'a str,
        ) -> RemitFuture<'a, JournalPlan> {
            Box::pin(async move {
                Ok(JournalPlan {
                    journal_id: "journal-1".into(),
                    steps: Vec::new(),
                    fx_rate_micros: 1000000,
                    prepared_lines: Vec::new(),
                    chart_id: String::new(),
                    period_id: String::new(),
                    entry_date: String::new(),
                    currency: String::new(),
                    memo: String::new(),
                    source_type: String::new(),
                    source_id: String::new(),
                })
            })
        }
    }

    struct ProbeMoney;
    impl MoneyPort for ProbeMoney {
        fn snapshot<'a>(
            &'a self,
            _a: &'a RemitActor,
            _t: &'a str,
            _s: &'a str,
            _k: &'a str,
            _d: &'a str,
            _c: &'a str,
            _sc: i64,
            _u: &'a str,
        ) -> RemitFuture<'a, MoneyPlan> {
            Box::pin(async move {
                Ok(MoneyPlan {
                    stmt: Stmt {
                        sql: "SELECT 1".into(),
                        binds: Vec::new(),
                    },
                    usd_units: "0".into(),
                    rate_id: "rate-1".into(),
                    used_latest_fallback: false,
                })
            })
        }
    }

    struct ProbeBank;
    impl BankPort for ProbeBank {
        fn prepare_import<'a>(
            &'a self,
            _a: &'a RemitActor,
            _i: &'a BankImportInput,
            _k: &'a str,
            _n: i64,
        ) -> RemitFuture<'a, BankImportPlan> {
            Box::pin(async move {
                Ok(BankImportPlan {
                    steps: Vec::new(),
                    statement_id: "statement-1".into(),
                    opening_minor: 0,
                    closing_minor: 0,
                    closing_fx_rate_micros: None,
                    base_closing_minor: None,
                    digest: "d".repeat(64),
                    amounts: vec![-100],
                })
            })
        }
    }

    struct ProbeOk;
    impl StatutoryPort for ProbeOk {
        fn assert_ready<'a>(&'a self, _a: &'a RemitActor, _r: &'a str) -> RemitFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }
    impl ModulePort for ProbeOk {
        fn assert_enabled<'a>(&'a self, _a: &'a RemitActor, _m: &'a str) -> RemitFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct ProbeUnit;
    impl RemitUnit for ProbeUnit {
        fn replay_remit_other<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> RemitFuture<'a, Option<RemitOtherResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_bank_import<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> RemitFuture<'a, Option<serde_json::Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_bank_ignore<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> RemitFuture<'a, Option<serde_json::Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_remit_statutory<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> RemitFuture<'a, Option<RemitStatutoryResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_remit_other<'a>(
            &'a self,
            _a: &'a RemitActor,
            i: &'a RemitOtherInput,
            _s: &'a SourceImage,
            _b: &'a FinanceState,
            j: &'a JournalPlan,
            _m: &'a MoneyPlan,
            k: &'a str,
            _n: i64,
        ) -> RemitFuture<'a, RemitOtherResult> {
            let (kind, liability, amount, journal_id, key) = (
                i.kind.clone(),
                i.liability_account_id.clone(),
                i.amount_minor,
                j.journal_id.clone(),
                k.to_owned(),
            );
            Box::pin(async move {
                Ok(RemitOtherResult {
                    id: format!("payroll-remit-{key}"),
                    run_id: "run-1".into(),
                    kind,
                    liability_account_id: liability,
                    amount_minor: amount,
                    journal_id,
                    remaining_minor: 0,
                })
            })
        }
        fn commit_bank_import<'a>(
            &'a self,
            _a: &'a RemitActor,
            i: &'a BankImportInput,
            _s: &'a SourceImage,
            _b: &'a FinanceState,
            p: &'a BankImportPlan,
            _st: &'a serde_json::Value,
            k: &'a str,
            _n: i64,
        ) -> RemitFuture<'a, BankImportPublic> {
            let (id, kind, liability, key) = (
                p.statement_id.clone(),
                i.kind.clone(),
                i.liability_account_id.clone(),
                k.to_owned(),
            );
            Box::pin(async move {
                Ok(BankImportPublic {
                    id,
                    status: "imported".into(),
                    imported: 1,
                    payroll_run_id: "run-1".into(),
                    kind,
                    liability_account_id: liability,
                    bank_transaction_id: format!("bankrow-{key}-0"),
                })
            })
        }
        fn commit_bank_ignore<'a>(
            &'a self,
            _a: &'a RemitActor,
            i: &'a BankIgnoreInput,
            _s: &'a SourceImage,
            _b: &'a FinanceState,
            _ik: &'a str,
            _sj: &'a str,
            _k: &'a str,
            _n: i64,
        ) -> RemitFuture<'a, BankIgnoreResult> {
            let (tx, kind, liability, version) = (
                i.bank_transaction_id.clone(),
                i.kind.clone(),
                i.liability_account_id.clone(),
                i.bank_version + 1,
            );
            Box::pin(async move {
                Ok(BankIgnoreResult {
                    id: tx,
                    status: "ignored".into(),
                    version,
                    payroll_run_id: "run-1".into(),
                    kind,
                    liability_account_id: liability,
                })
            })
        }
        fn commit_remit_statutory<'a>(
            &'a self,
            _a: &'a RemitActor,
            i: &'a RemitStatutoryInput,
            _r: &'a PostedRunRow,
            _d: &'a str,
            rid: &'a str,
            j: &'a JournalPlan,
            remaining: i64,
            _k: &'a str,
            _n: i64,
        ) -> RemitFuture<'a, RemitStatutoryResult> {
            let (kind, amount, journal_id, rid) = (
                i.kind.clone(),
                i.amount_minor,
                j.journal_id.clone(),
                rid.to_owned(),
            );
            Box::pin(async move {
                Ok(RemitStatutoryResult {
                    id: rid,
                    run_id: "run-1".into(),
                    kind,
                    amount_minor: amount,
                    journal_id,
                    remaining_minor: remaining,
                })
            })
        }
    }

    fn ports() -> Arc<RemitPorts> {
        Arc::new(RemitPorts {
            reads: Arc::new(ProbeReads),
            journal: Arc::new(ProbeJournal),
            money: Arc::new(ProbeMoney),
            bank: Arc::new(ProbeBank),
            statutory: Arc::new(ProbeOk),
            module: Arc::new(ProbeOk),
            unit: Arc::new(ProbeUnit),
        })
    }

    fn target() -> RemitTarget {
        RemitTarget {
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
            "x-erpx-context-role: finance".to_owned(),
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
    async fn statutory_wire_and_gates() {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await
                .unwrap();
        });
        let remit_body = "{\"kind\":\"withholding_tax\",\"amountMinor\":1500,\"expectedRunVersion\":2,\"bankAccountId\":\"bank-1\",\"bankTransactionId\":\"tx-1\",\"bankVersion\":1,\"bankReference\":\"REF-1\"}";
        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/runs/run-1/remit",
                Some("key-0001"),
                "finance.pay",
                remit_body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], serde_json::Value::Null);
        assert_eq!(body["data"]["remainingMinor"], 2500);
        assert_eq!(body["data"]["amountMinor"], 1500);

        let other_body = "{\"kind\":\"benefit\",\"liabilityAccountId\":\"acc-1\",\"expectedRunVersion\":2,\"contextKey\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"reason\":\"settle benefit\",\"amountMinor\":100,\"bankAccountId\":\"bank-1\",\"bankTransactionId\":\"tx-1\",\"bankVersion\":1,\"bankReference\":\"REF-1\"}";
        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/runs/run-1/other-remittances",
                Some("key-0002"),
                "",
                other_body,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "PERMISSION_REQUIRED");

        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/runs/run-1/remit",
                None,
                "finance.pay",
                remit_body,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    }
}
