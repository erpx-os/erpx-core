//! Owner-local axum ingress for the native R3 payroll tail reads plus the
//! Thai profile writes (`POST .../people/payroll/thai-profiles` 201 and
//! `POST .../people/payroll/thai-profiles/{id}/decision` 200):
//! `GET .../people/payroll/thai-configuration`,
//! `GET .../people/payroll/posting-options`,
//! `GET .../people/payroll/cost-assignments/{engagementId}`,
//! `GET .../people/pay-groups/{id}/schedule`,
//! `GET .../people/payroll/runs/{id}/liabilities`,
//! `GET .../people/payroll/runs/{id}/review-file`,
//! `GET .../people/payments/batches/{id}/file`,
//! `GET .../people/summary`.
//!
//! Subpath dispatch, access gates, the `{data: ...}` envelope, status codes
//! and per-route headers mirror the retained Next catch-all. The retained
//! `readiness` and `other-liabilities` reads are not mounted here (they need
//! composition hash/Thai-evidence and finance-state ports). Like the sibling
//! R3 slices, `canonicalDestinationLinks` wrapping stays with the retained
//! route until composition mounts this router.

use super::application::{PayrollFileRead, PayrollTailRead, TailFile, ThaiProfileWrite};
use super::domain::{
    LIABILITY_KINDS, SummaryDto, THAI_PACK_JSON, TailActor, can_manage_people,
    configuration_invalid, engagement_not_found, invalid, obligation, parse_create_thai_profile,
    parse_decide_thai_profile, pay_group_not_found, payment_file_not_found, posting_missing,
    require_company_scope, require_permission, review_export_not_found, revision_required,
    summary_runs_visible, summary_scope, valid_id, valid_slug, write_unavailable,
};
use super::postgres::{PgPayrollTailRead, PgThaiProfileWrite};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::{get, post}, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub const MAX_BODY: usize = 1_048_576;

const COMPANY_WIDE: &str = "Company-wide payroll requires a holding-level assignment.";

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TailReadsTarget {
    pub host: String,
    pub holding_slug: String,
}

struct TailState {
    targets: BTreeMap<(String, String), Arc<dyn PayrollTailRead>>,
    /// Thai profile writers per target; absent only for the reader-only
    /// test constructor, where POST handlers fail closed with the
    /// write-unavailable error.
    writers: BTreeMap<(String, String), Arc<dyn ThaiProfileWrite>>,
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid()),
    }
}

fn actor(headers: &HeaderMap) -> Result<TailActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(TailActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        role: unique(headers, CONTEXT_ROLE)?
            .unwrap_or_default()
            .to_owned(),
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (TailReadsTarget, Arc<dyn PayrollTailRead>)>,
) -> Result<BTreeMap<(String, String), Arc<dyn PayrollTailRead>>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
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

fn finish(
    configured: BTreeMap<(String, String), Arc<dyn PayrollTailRead>>,
    writers: BTreeMap<(String, String), Arc<dyn ThaiProfileWrite>>,
) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/thai-configuration",
            get(thai_configuration),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/thai-profiles",
            post(create_thai_profile_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/thai-profiles/{id}/decision",
            post(decide_thai_profile_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/posting-options",
            get(posting_options),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/cost-assignments/{id}",
            get(cost_assignments),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/pay-groups/{id}/schedule",
            get(schedule),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/liabilities",
            get(liabilities),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/review-file",
            get(review_file),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payments/batches/{id}/file",
            get(payment_file),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/summary",
            get(summary),
        )
        .with_state(Arc::new(TailState {
            targets: configured,
            writers,
        }))
}

/// Native router with one Pg owner reader and Thai profile writer per
/// registered Holding pool. Composition supplies the object-store port for
/// exported files. This is the composition mount form: the GET reads plus
/// the Thai profile create (201) and decision (200) writes.
pub fn router(
    targets: Vec<(TailReadsTarget, DatabasePool, Arc<dyn PayrollFileRead>)>,
) -> Result<Router, BusinessError> {
    let mut readers = Vec::new();
    let mut writers = Vec::new();
    for (target, pool, files) in targets {
        writers.push((
            target.clone(),
            Arc::new(PgThaiProfileWrite::new(pool.clone())) as Arc<dyn ThaiProfileWrite>,
        ));
        readers.push((
            target,
            Arc::new(PgPayrollTailRead::new(pool, files)) as Arc<dyn PayrollTailRead>,
        ));
    }
    Ok(finish(
        configure(readers)?,
        writers
            .into_iter()
            .map(|(target, writer)| ((target.host, target.holding_slug), writer))
            .collect(),
    ))
}

/// Reader-injection path used by owner-local contract tests. POST routes
/// fail closed (503) in this shape.
pub fn router_with_reader(
    targets: Vec<(TailReadsTarget, Arc<dyn PayrollTailRead>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?, BTreeMap::new()))
}

/// Reader+writer injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(
        TailReadsTarget,
        Arc<dyn PayrollTailRead>,
        Arc<dyn ThaiProfileWrite>,
    )>,
) -> Result<Router, BusinessError> {
    let mut readers = Vec::new();
    let mut writers = Vec::new();
    for (target, reader, writer) in targets {
        writers.push((
            (target.host.clone(), target.holding_slug.clone()),
            writer,
        ));
        readers.push((target, reader));
    }
    Ok(finish(configure(readers)?, writers.into_iter().collect()))
}

fn writer_for<'a>(
    state: &'a TailState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<dyn ThaiProfileWrite>, BusinessError> {
    // Target must exist first: an unknown host/slug is the retained 404,
    // while a known target without a writer fails closed with 503.
    let _ = reader_for(state, headers, slug)?;
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .writers
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(write_unavailable)
}

fn reader_for<'a>(
    state: &'a TailState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<dyn PayrollTailRead>, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Retained handler transport order: actor, JSON body, then the
/// Idempotency-Key presence check (`command(request)`).
fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        })
}

async fn json_body(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| {
        BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON.")
    })
}

#[derive(serde::Serialize)]
struct WriteResponse {
    data: Value,
}

async fn create_thai_profile_handler(
    State(state): State<Arc<TailState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let writer = writer_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_create_thai_profile(&body)?;
        let data = writer.create(&who, &input, &key).await?;
        Ok::<_, BusinessError>((StatusCode::CREATED, Json(WriteResponse { data })))
    }
    .await;
    match result {
        Ok(response) => response.into_response(),
        Err(error) => error_response(error),
    }
}

async fn decide_thai_profile_handler(
    State(state): State<Arc<TailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let writer = writer_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_decide_thai_profile(&body)?;
        let data = writer.decide(&who, &id, &input, &key).await?;
        Ok::<_, BusinessError>((StatusCode::OK, Json(WriteResponse { data })))
    }
    .await;
    match result {
        Ok(response) => response.into_response(),
        Err(error) => error_response(error),
    }
}

/// All tail reads except cost-assignments and summary carry
/// `private, no-store` (the retained routes set no header there).
fn ok(data: Value, cache: bool) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
    if cache {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    response
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// First `URLSearchParams.get` match, percent-decoded.
fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    query?.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(name) == key {
            Some(percent_decode(value))
        } else {
            None
        }
    })
}

fn query_of(request: &Request) -> Option<String> {
    request.uri().query().map(str::to_owned)
}

/// Route-level revision gate: retained `Number(query.get("revision"))` must
/// be an integer >= 1, checked before authorization like the Next route.
fn revision(query: Option<&str>) -> Result<i64, BusinessError> {
    let raw = query_param(query, "revision").ok_or_else(revision_required)?;
    let value: f64 = raw.trim().parse().map_err(|_| revision_required())?;
    if !value.is_finite() || value.fract() != 0.0 || value < 1.0 || value > i64::MAX as f64 {
        return Err(revision_required());
    }
    Ok(value as i64)
}

fn tail_file_response(file: &TailFile, filename: &str, charset: bool) -> Response {
    let mut response = Response::new(file.body.clone().into());
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(if charset {
            "text/csv; charset=utf-8"
        } else {
            "text/csv"
        }),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
            .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    if let Some(checksum) = &file.checksum
        && let Ok(value) = HeaderValue::from_str(checksum)
    {
        headers.insert(header::ETAG, value);
    }
    response
}

async fn thai_configuration(
    State(state): State<Arc<TailState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let engagement = query_param(query_of(&request).as_deref(), "engagementId");
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        require_permission(&who, "payroll.configuration.read")?;
        require_company_scope(
            &who,
            "Use a Company Payroll assignment for statutory evidence.",
        )?;
        let profiles = reader
            .thai_profiles(&who.company_id, engagement.as_deref())
            .await?;
        let employees = reader.thai_employees(&who.company_id).await?;
        let pack: Value = serde_json::from_str(THAI_PACK_JSON).map_err(|_| invalid())?;
        Ok::<_, BusinessError>(json!({
            "supportedPack": pack,
            "profiles": profiles,
            "employees": employees,
        }))
    }
    .await;
    match result {
        Ok(data) => ok(data, true),
        Err(error) => error_response(error),
    }
}

async fn posting_options(
    State(state): State<Arc<TailState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        require_permission(&who, "finance.approve")?;
        require_company_scope(&who, COMPANY_WIDE)?;
        let charts = reader.posting_charts(&who.company_id).await?;
        let periods = reader.posting_periods(&who.company_id).await?;
        let mappings = reader.posting_mappings(&who.company_id).await?;
        let groups = reader.posting_groups(&who.company_id).await?;
        let chart_ids: Vec<String> = charts
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect();
        let accounts = if chart_ids.is_empty() {
            vec![]
        } else {
            reader.posting_accounts(&who.company_id, &chart_ids).await?
        };
        Ok::<_, BusinessError>(json!({
            "charts": charts,
            "periods": periods,
            "accounts": accounts,
            "mappings": mappings,
            "groups": groups,
        }))
    }
    .await;
    match result {
        Ok(data) => ok(data, true),
        Err(error) => error_response(error),
    }
}

async fn cost_assignments(
    State(state): State<Arc<TailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        require_permission(&who, "payroll.prepare")?;
        require_company_scope(
            &who,
            "Use a Company Payroll assignment to review dated cost units.",
        )?;
        if !reader.cost_engagement(&who.company_id, &id).await? {
            return Err(engagement_not_found());
        }
        let rows = reader.cost_assignments(&who.company_id, &id).await?;
        serde_json::to_value(rows).map_err(|_| invalid())
    }
    .await;
    match result {
        // Retained cost-assignments route sets no Cache-Control header.
        Ok(data) => ok(data, false),
        Err(error) => error_response(error),
    }
}

async fn schedule(
    State(state): State<Arc<TailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        require_permission(&who, "payroll.read")?;
        require_company_scope(&who, COMPANY_WIDE)?;
        let found = reader
            .schedule(&who.company_id, &id)
            .await?
            .ok_or_else(pay_group_not_found)?;
        serde_json::to_value(found).map_err(|_| invalid())
    }
    .await;
    match result {
        Ok(data) => ok(data, true),
        Err(error) => error_response(error),
    }
}

async fn liabilities(
    State(state): State<Arc<TailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        require_permission(&who, "finance.pay")?;
        require_company_scope(
            &who,
            "Use a company Treasury assignment to view payroll liabilities.",
        )?;
        let run = reader
            .posted_run(&who.company_id, &id)
            .await?
            .ok_or_else(posting_missing)?;
        let mut obligations = Vec::with_capacity(LIABILITY_KINDS.len());
        for (kind, description) in LIABILITY_KINDS {
            let credits = reader
                .liability_credits(&run.journal_id, description)
                .await?;
            let remitted = reader.statutory_remitted(&run.id, kind).await?;
            obligations.push(
                serde_json::to_value(obligation(kind, &credits, remitted)?)
                    .map_err(|_| invalid())?,
            );
        }
        Ok::<_, BusinessError>(json!({
            "runId": run.id,
            "runVersion": run.version,
            "currency": run.currency,
            "obligations": obligations,
        }))
    }
    .await;
    match result {
        Ok(data) => ok(data, true),
        Err(error) => error_response(error),
    }
}

async fn review_file(
    State(state): State<Arc<TailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    // Retained route checks the revision before authorization.
    let early = revision(query_of(&request).as_deref());
    let result = async {
        let rev = early?;
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        require_permission(&who, "payroll.read")?;
        require_company_scope(&who, COMPANY_WIDE)?;
        let file = reader
            .review_file(&who.company_id, &id, rev)
            .await?
            .ok_or_else(review_export_not_found)?;
        Ok::<_, BusinessError>((file, rev))
    }
    .await;
    match result {
        Ok((file, rev)) => {
            tail_file_response(&file, &format!("payroll-{id}-review-{rev}.csv"), true)
        }
        Err(error) => error_response(error),
    }
}

/// `peopleSummary`: five scoped counts with no permission gate in the
/// retained application. The retained purchase wrapper (people.directory
/// history plus the `people.payroll` history strip of `payroll.read`) is
/// omitted like the sibling tail reads; see `summary_runs_visible`.
async fn summary(
    State(state): State<Arc<TailState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let scope = summary_scope(&who);
        let people = reader
            .summary_people(&scope.company_id, scope.kind, &scope.id)
            .await?;
        let active = reader
            .summary_active(&scope.company_id, scope.kind, &scope.id)
            .await?;
        let contractors = reader
            .summary_contractor(&scope.company_id, scope.kind, &scope.id)
            .await?;
        // Retained application reads the runs count only when visible and
        // substitutes zero otherwise.
        let payroll_runs = if summary_runs_visible(&who) {
            reader.summary_runs(&scope.company_id).await?
        } else {
            0
        };
        let pending_leave = reader
            .summary_pending_leave(
                &scope.company_id,
                scope.kind,
                &scope.id,
                can_manage_people(&who),
                &who.user_id,
            )
            .await?;
        serde_json::to_value(SummaryDto {
            people,
            active,
            contractors,
            payroll_runs,
            pending_leave,
        })
        .map_err(|_| invalid())
    }
    .await;
    match result {
        // Retained summary route sets no Cache-Control header.
        Ok(data) => ok(data, false),
        Err(error) => error_response(error),
    }
}

async fn payment_file(
    State(state): State<Arc<TailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        require_permission(&who, "payroll.payment.read")?;
        let file = reader
            .payment_file(&who.company_id, &id)
            .await?
            .ok_or_else(payment_file_not_found)?;
        Ok::<_, BusinessError>(file)
    }
    .await;
    match result {
        Ok(file) => tail_file_response(&file, &format!("{id}.csv"), false),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::{TailFile, TailReadFuture};
    use super::super::application::ThaiWriteFuture;
    use super::super::domain::{PostedRun, ScheduleDto, permission_required};
    use super::*;

    struct Probe {
        ambiguous: bool,
    }

    fn schedule_dto() -> ScheduleDto {
        ScheduleDto {
            id: "group-1".into(),
            frequency: "monthly".into(),
            timezone: "Asia/Bangkok".into(),
            currency: "THB".into(),
            enabled: true,
            pay_delay_days: 5,
            anchor_date: Some("2026-01-01".into()),
            version: 3,
        }
    }

    impl PayrollTailRead for Probe {
        fn thai_profiles<'a>(
            &'a self,
            _company: &'a str,
            _engagement: Option<&'a str>,
        ) -> TailReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "profile-1"})]) })
        }

        fn thai_employees<'a>(&'a self, _company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "eng-1"})]) })
        }

        fn posting_charts<'a>(&'a self, _company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "chart-1"})]) })
        }

        fn posting_periods<'a>(&'a self, _company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "period-1"})]) })
        }

        fn posting_mappings<'a>(&'a self, _company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "mapping-1"})]) })
        }

        fn posting_groups<'a>(&'a self, _company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "group-1"})]) })
        }

        fn posting_accounts<'a>(
            &'a self,
            _company: &'a str,
            chart_ids: &'a [String],
        ) -> TailReadFuture<'a, Vec<Value>> {
            let count = chart_ids.len();
            Box::pin(async move { Ok(vec![json!({"id": "acct-1", "charts": count})]) })
        }

        fn cost_engagement<'a>(
            &'a self,
            _company: &'a str,
            engagement: &'a str,
        ) -> TailReadFuture<'a, bool> {
            Box::pin(async move { Ok(engagement == "eng-1") })
        }

        fn cost_assignments<'a>(
            &'a self,
            _company: &'a str,
            _engagement: &'a str,
        ) -> TailReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "assign-1"})]) })
        }

        fn schedule<'a>(
            &'a self,
            _company: &'a str,
            _group: &'a str,
        ) -> TailReadFuture<'a, Option<ScheduleDto>> {
            Box::pin(async move { Ok(Some(schedule_dto())) })
        }

        fn posted_run<'a>(
            &'a self,
            _company: &'a str,
            run: &'a str,
        ) -> TailReadFuture<'a, Option<PostedRun>> {
            Box::pin(async move {
                Ok((run == "run-1").then(|| PostedRun {
                    id: "run-1".into(),
                    version: 7,
                    currency: "THB".into(),
                    period_end: "2026-01-31".into(),
                    chart_id: "chart-1".into(),
                    journal_id: "journal-1".into(),
                }))
            })
        }

        fn liability_credits<'a>(
            &'a self,
            _journal: &'a str,
            description: &'a str,
        ) -> TailReadFuture<'a, Vec<(String, i64)>> {
            let ambiguous = self.ambiguous;
            Box::pin(async move {
                if ambiguous {
                    Ok(vec![("acct-1".into(), 1), ("acct-2".into(), 2)])
                } else if description == "Payroll tax" {
                    Ok(vec![("acct-tax".into(), 1000)])
                } else {
                    Ok(vec![])
                }
            })
        }

        fn statutory_remitted<'a>(
            &'a self,
            _run: &'a str,
            kind: &'a str,
        ) -> TailReadFuture<'a, i64> {
            Box::pin(async move { Ok(if kind == "withholding_tax" { 250 } else { 0 }) })
        }

        fn review_file<'a>(
            &'a self,
            _company: &'a str,
            _run: &'a str,
            _revision: i64,
        ) -> TailReadFuture<'a, Option<TailFile>> {
            Box::pin(async move {
                Ok(Some(TailFile {
                    body: "a,b\n1,2\n".into(),
                    checksum: Some("sum-r".into()),
                }))
            })
        }

        fn payment_file<'a>(
            &'a self,
            _company: &'a str,
            batch: &'a str,
        ) -> TailReadFuture<'a, Option<TailFile>> {
            Box::pin(async move {
                Ok((batch == "batch-1").then(|| TailFile {
                    body: "x,y\n3,4\n".into(),
                    checksum: Some("sum-p".into()),
                }))
            })
        }

        fn summary_people<'a>(
            &'a self,
            _company: &'a str,
            kind: &'a str,
            _id: &'a str,
        ) -> TailReadFuture<'a, i64> {
            Box::pin(async move {
                Ok(match kind {
                    "department" => 31,
                    "branch" => 32,
                    _ => 30,
                })
            })
        }

        fn summary_active<'a>(
            &'a self,
            _company: &'a str,
            _kind: &'a str,
            _id: &'a str,
        ) -> TailReadFuture<'a, i64> {
            Box::pin(async move { Ok(7) })
        }

        fn summary_contractor<'a>(
            &'a self,
            _company: &'a str,
            _kind: &'a str,
            _id: &'a str,
        ) -> TailReadFuture<'a, i64> {
            Box::pin(async move { Ok(3) })
        }

        fn summary_runs<'a>(&'a self, _company: &'a str) -> TailReadFuture<'a, i64> {
            Box::pin(async move { Ok(5) })
        }

        fn summary_pending_leave<'a>(
            &'a self,
            _company: &'a str,
            _kind: &'a str,
            _id: &'a str,
            manage: bool,
            user: &'a str,
        ) -> TailReadFuture<'a, i64> {
            let manage = manage && user == "user-1";
            Box::pin(async move { Ok(if manage { 9 } else { 4 }) })
        }
    }

    fn target(host: &str, slug: &str) -> TailReadsTarget {
        TailReadsTarget {
            host: host.into(),
            holding_slug: slug.into(),
        }
    }

    fn probe(ambiguous: bool) -> Arc<dyn PayrollTailRead> {
        Arc::new(Probe { ambiguous })
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, text, body)
    }

    fn get(path: &str, permissions: &str, branch: Option<&str>) -> String {
        let branch_header = branch
            .map(|b| format!("x-erpx-workspace-branch: {b}\r\n"))
            .unwrap_or_default();
        format!(
            "GET {path} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\
             x-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\n\
             x-erpx-context-assignment: assign-1\r\nx-erpx-context-permissions: {permissions}\r\n\
             {branch_header}\r\n"
        )
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_reader(vec![(target("acme.test", "acme"), probe(false))]).is_ok());
        assert!(
            router_with_reader(vec![
                (target("acme.test", "acme"), probe(false)),
                (target("acme.test", "acme"), probe(false)),
            ])
            .is_err()
        );
        assert!(router_with_reader(vec![]).is_err());
    }

    #[test]
    fn revision_and_query_parsing_mirror_retained_route() {
        assert_eq!(revision(Some("revision=2")).unwrap(), 2);
        assert_eq!(revision(Some("x=1&revision=%32")).unwrap(), 2);
        assert_eq!(revision(Some("revision=2.0")).unwrap(), 2);
        for bad in [
            None,
            Some(""),
            Some("revision="),
            Some("revision=0"),
            Some("revision=-1"),
            Some("revision=2.5"),
            Some("revision=abc"),
        ] {
            assert_eq!(revision(bad).unwrap_err().code, "REVISION_REQUIRED");
        }
        assert_eq!(
            query_param(Some("engagementId=eng%2D1"), "engagementId").as_deref(),
            Some("eng-1")
        );
        assert_eq!(query_param(Some("a=1&a=2"), "a").as_deref(), Some("1"));
    }

    #[tokio::test]
    async fn router_serves_tail_reads_and_denies_like_retained_route() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe(false))]).unwrap();
        let (addr, server) = serve(router).await;
        let base = "/api/v1/holdings/acme/people";

        let thai = http(
            addr,
            get(
                &format!("{base}/payroll/thai-configuration?engagementId=eng-1"),
                "payroll.configuration.read",
                None,
            ),
        )
        .await;
        assert_eq!(thai.0, 200, "{}", thai.2);
        let thai_json: Value = serde_json::from_str(&thai.2).unwrap();
        assert_eq!(
            thai_json["data"]["supportedPack"]["rules"]["version"],
            "TH-2026-10-02-r1"
        );
        assert_eq!(thai_json["data"]["profiles"][0]["id"], "profile-1");
        assert!(thai.1.contains("cache-control: private, no-store"));

        let options = http(
            addr,
            get(
                &format!("{base}/payroll/posting-options"),
                "finance.approve",
                None,
            ),
        )
        .await;
        assert_eq!(options.0, 200, "{}", options.2);
        let options_json: Value = serde_json::from_str(&options.2).unwrap();
        assert_eq!(options_json["data"]["accounts"][0]["charts"], 1);
        assert_eq!(options_json["data"]["mappings"][0]["id"], "mapping-1");

        // Posting options without finance.approve is the retained 403.
        let denied = http(
            addr,
            get(
                &format!("{base}/payroll/posting-options"),
                "payroll.read",
                None,
            ),
        )
        .await;
        assert_eq!(denied.0, 403);
        assert!(denied.2.contains("PERMISSION_REQUIRED"));

        // Branch-scoped actor fails the company-scope gate.
        let scoped = http(
            addr,
            get(
                &format!("{base}/payroll/posting-options"),
                "finance.approve",
                Some("br-1"),
            ),
        )
        .await;
        assert_eq!(scoped.0, 403);
        assert!(scoped.2.contains("COMPANY_PAYROLL_SCOPE_REQUIRED"));

        let costs = http(
            addr,
            get(
                &format!("{base}/payroll/cost-assignments/eng-1"),
                "payroll.prepare",
                None,
            ),
        )
        .await;
        assert_eq!(costs.0, 200, "{}", costs.2);
        assert!(!costs.1.contains("cache-control"));

        let costs_missing = http(
            addr,
            get(
                &format!("{base}/payroll/cost-assignments/eng-x"),
                "payroll.prepare",
                None,
            ),
        )
        .await;
        assert_eq!(costs_missing.0, 404);
        assert!(costs_missing.2.contains("ENGAGEMENT_NOT_FOUND"));

        let schedule = http(
            addr,
            get(
                &format!("{base}/pay-groups/group-1/schedule"),
                "payroll.read",
                None,
            ),
        )
        .await;
        assert_eq!(schedule.0, 200, "{}", schedule.2);
        let schedule_json: Value = serde_json::from_str(&schedule.2).unwrap();
        assert_eq!(schedule_json["data"]["payDelayDays"], 5);
        assert_eq!(schedule_json["data"]["anchorDate"], "2026-01-01");

        server.abort();
    }

    #[tokio::test]
    async fn router_assembles_liabilities_and_serves_files() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe(false))]).unwrap();
        let (addr, server) = serve(router).await;
        let base = "/api/v1/holdings/acme/people";

        let liabilities = http(
            addr,
            get(
                &format!("{base}/payroll/runs/run-1/liabilities"),
                "finance.pay",
                None,
            ),
        )
        .await;
        assert_eq!(liabilities.0, 200, "{}", liabilities.2);
        let liabilities_json: Value = serde_json::from_str(&liabilities.2).unwrap();
        assert_eq!(liabilities_json["data"]["runVersion"], 7);
        assert_eq!(
            liabilities_json["data"]["obligations"][0]["outstandingMinor"],
            750
        );
        assert_eq!(
            liabilities_json["data"]["obligations"][1]["accountId"],
            Value::Null
        );

        let unposted = http(
            addr,
            get(
                &format!("{base}/payroll/runs/run-x/liabilities"),
                "finance.pay",
                None,
            ),
        )
        .await;
        assert_eq!(unposted.0, 409);
        assert!(unposted.2.contains("PAYROLL_POSTING_MISSING"));

        // Bad revision is the retained route-level 422 before authz.
        let bad_revision = http(
            addr,
            get(
                &format!("{base}/payroll/runs/run-1/review-file"),
                "payroll.read",
                None,
            ),
        )
        .await;
        assert_eq!(bad_revision.0, 422);
        assert!(bad_revision.2.contains("REVISION_REQUIRED"));

        let review = http(
            addr,
            get(
                &format!("{base}/payroll/runs/run-1/review-file?revision=2"),
                "payroll.read",
                None,
            ),
        )
        .await;
        assert_eq!(review.0, 200, "{}", review.2);
        assert_eq!(review.2, "a,b\n1,2\n");
        assert!(review.1.contains("payroll-run-1-review-2.csv"));
        assert!(review.1.contains("etag: sum-r"));

        let payment = http(
            addr,
            get(
                &format!("{base}/payments/batches/batch-1/file"),
                "payroll.payment.read",
                None,
            ),
        )
        .await;
        assert_eq!(payment.0, 200, "{}", payment.2);
        assert_eq!(payment.2, "x,y\n3,4\n");
        assert!(payment.1.contains("attachment; filename=\"batch-1.csv\""));
        assert!(payment.1.contains("etag: sum-p"));

        let payment_missing = http(
            addr,
            get(
                &format!("{base}/payments/batches/batch-x/file"),
                "payroll.payment.read",
                None,
            ),
        )
        .await;
        assert_eq!(payment_missing.0, 404);
        assert!(payment_missing.2.contains("PAYMENT_FILE_NOT_FOUND"));

        server.abort();
    }

    #[tokio::test]
    async fn router_serves_summary_counts_like_retained_application() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe(false))]).unwrap();
        let (addr, server) = serve(router).await;
        let path = "/api/v1/holdings/acme/people/summary";

        // Company actor with payroll.read + people.manage sees all counts;
        // the retained summary route sets no Cache-Control header.
        let full = http(addr, get(path, "payroll.read,people.manage", None)).await;
        assert_eq!(full.0, 200, "{}", full.2);
        let full_json: Value = serde_json::from_str(&full.2).unwrap();
        assert_eq!(full_json["data"]["people"], 30);
        assert_eq!(full_json["data"]["active"], 7);
        assert_eq!(full_json["data"]["contractors"], 3);
        assert_eq!(full_json["data"]["payrollRuns"], 5);
        assert_eq!(full_json["data"]["pendingLeave"], 9);
        assert!(!full.1.contains("cache-control"));

        // No payroll.read: runs count is zero without a read; no
        // people.manage: pending leave scoped to own requests.
        let plain = http(addr, get(path, "people.view", None)).await;
        assert_eq!(plain.0, 200, "{}", plain.2);
        let plain_json: Value = serde_json::from_str(&plain.2).unwrap();
        assert_eq!(plain_json["data"]["payrollRuns"], 0);
        assert_eq!(plain_json["data"]["pendingLeave"], 4);

        // Branch-scoped actor: branch scope binds, runs count hidden even
        // with payroll.read.
        let scoped = http(addr, get(path, "payroll.read", Some("br-1"))).await;
        assert_eq!(scoped.0, 200, "{}", scoped.2);
        let scoped_json: Value = serde_json::from_str(&scoped.2).unwrap();
        assert_eq!(scoped_json["data"]["people"], 32);
        assert_eq!(scoped_json["data"]["payrollRuns"], 0);
        assert_eq!(scoped_json["data"]["pendingLeave"], 4);

        server.abort();
    }

    struct ProbeWrite {
        created: Value,
        decided: Value,
        fail_code: Option<BusinessError>,
    }

    impl ThaiProfileWrite for ProbeWrite {
        fn create<'a>(
            &'a self,
            _actor: &'a TailActor,
            _input: &'a super::super::domain::CreateThaiProfileInput,
            _key: &'a str,
        ) -> ThaiWriteFuture<'a, Value> {
            let fail = self.fail_code.clone();
            let created = self.created.clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(created)
            })
        }

        fn decide<'a>(
            &'a self,
            _actor: &'a TailActor,
            _profile_id: &'a str,
            _input: &'a super::super::domain::DecideThaiProfileInput,
            _key: &'a str,
        ) -> ThaiWriteFuture<'a, Value> {
            let fail = self.fail_code.clone();
            let decided = self.decided.clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(decided)
            })
        }
    }

    fn post(path: &str, key: Option<&str>, body: &str) -> String {
        let key_header = key
            .map(|value| format!("Idempotency-Key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\
             x-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\n\
             x-erpx-context-assignment: assign-1\r\n\
             x-erpx-context-permissions: payroll.prepare,people.compensation.approve\r\n\
             {key_header}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    const CREATE_BODY: &str = r#"{"engagementId":"eng-1","expectedEngagementVersion":2,"taxYear":2026,"effectiveFrom":"2026-01-01","effectiveTo":"2026-12-31","verifiedAnnualDeductionsMinor":6000000,"scheduledPaysInYear":12,"socialSecurityEligible":true,"openingThroughDate":"2025-12-31","openingTaxableMinor":100,"openingIrregularMinor":50,"openingWithheldMinor":10,"priorIncomeComplete":true,"evidenceRef":"form-2026-evidence"}"#;

    #[tokio::test]
    async fn thai_profile_writes_match_retained_contract() {
        let writer: Arc<dyn ThaiProfileWrite> = Arc::new(ProbeWrite {
            created: json!({"id": "thai-payroll-profile-command-key-1", "status": "draft", "version": 1}),
            decided: json!({"id": "profile-1", "status": "approved", "version": 2}),
            fail_code: None,
        });
        let router = router_with_ports(vec![(target("acme.test", "acme"), probe(false), writer)]).unwrap();
        let (addr, server) = serve(router).await;
        let base = "/api/v1/holdings/acme/people/payroll/thai-profiles";

        let created = http(addr, post(base, Some("command-key-1"), CREATE_BODY)).await;
        assert_eq!(created.0, 201, "{}", created.2);
        let created_json: Value = serde_json::from_str(&created.2).unwrap();
        assert_eq!(created_json["data"]["status"], json!("draft"));

        let decided = http(
            addr,
            post(
                &format!("{base}/profile-1/decision"),
                Some("command-key-1"),
                r#"{"expectedVersion":1,"action":"approve","reason":"reviewed evidence"}"#,
            ),
        )
        .await;
        assert_eq!(decided.0, 200, "{}", decided.2);

        let no_key = http(addr, post(base, None, CREATE_BODY)).await;
        assert_eq!(no_key.0, 422);
        assert!(no_key.2.contains("IDEMPOTENCY_KEY_REQUIRED"));

        let bad_json = http(addr, post(base, Some("command-key-1"), "{broken")).await;
        assert_eq!(bad_json.0, 422);
        assert!(bad_json.2.contains("INVALID_JSON"));

        let bad_schema = http(addr, post(base, Some("command-key-1"), "{}")).await;
        assert_eq!(bad_schema.0, 422);
        assert!(bad_schema.2.contains("VALIDATION_FAILED"));

        let wrong_host = http(
            addr,
            post(base, Some("command-key-1"), CREATE_BODY)
                .replace("Host: acme.test", "Host: other.test"),
        )
        .await;
        assert_eq!(wrong_host.0, 404);
        server.abort();

        let denied: Arc<dyn ThaiProfileWrite> = Arc::new(ProbeWrite {
            created: json!({}),
            decided: json!({}),
            fail_code: Some(permission_required()),
        });
        let router = router_with_ports(vec![(target("acme.test", "acme"), probe(false), denied)]).unwrap();
        let (addr, server) = serve(router).await;
        let denied = http(addr, post(base, Some("command-key-1"), CREATE_BODY)).await;
        assert_eq!(denied.0, 403);
        assert!(denied.2.contains("PERMISSION_REQUIRED"));
        server.abort();

        let router = router_with_reader(vec![(target("acme.test", "acme"), probe(false))]).unwrap();
        let (addr, server) = serve(router).await;
        let unavailable = http(addr, post(base, Some("command-key-1"), CREATE_BODY)).await;
        assert_eq!(unavailable.0, 503);
        assert!(unavailable.2.contains("PEOPLE_PAYROLL_THAI_PROFILE_WRITE_UNAVAILABLE"));
        server.abort();
    }

    #[tokio::test]
    async fn ambiguous_liability_credits_conflict() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe(true))]).unwrap();
        let (addr, server) = serve(router).await;
        let hit = http(
            addr,
            get(
                "/api/v1/holdings/acme/people/payroll/runs/run-1/liabilities",
                "finance.pay",
                None,
            ),
        )
        .await;
        assert_eq!(hit.0, 409);
        assert!(hit.2.contains("PAYROLL_LIABILITY_AMBIGUOUS"));
        server.abort();
    }
}
