//! Native Records self-service summary: owner ports, the Records-owned
//! next-shift SQL read, destination-link decoration and the axum ingress
//! for `GET /api/v1/holdings/{holdingSlug}/self-service/summary`.
//!
//! Ports the retained TypeScript path:
//! - handler `platform/workplace/.../self-service/summary/route.ts`
//!   (`requireWorkContext`, `{data}` envelope, `Cache-Control: private,
//!   no-store`, `X-ERPX-Work-Count` from [`crate::domain::native_r3_self_service_summary::work_count_header`],
//!   `errorResponse` failures);
//! - application `modules/records/server/src/application/self-service.ts`
//!   (four settled sources behind composition ports below);
//! - adapter `modules/records/server/src/adapters/self-service.ts`
//!   (next-shift facts delegated to the people-payroll owned statement,
//!   open vs enforced package mode — executed here with sqlx);
//! - decoration `canonicalDestinationLinks` from work-projection-ui.
//!
//! Session resolution (`requireWorkContext`) and the Leave, Overtime,
//! Work and active-staff reads stay composition ports; this module
//! never mints a session, actor, company or permission.

use crate::domain::native_r3_self_service_summary::{
    LeaveFacts, LeaveOutcome, NextShift, OvertimeFacts, OvertimeOutcome, SelfServiceActor,
    SelfServiceSummary, ShiftOutcome, SourceFailure, WorkFacts, WorkOutcome, assemble,
    configuration_invalid, not_found, request_invalid, unavailable, work_count_header,
};
use crate::domain::record_search::{valid_id, valid_slug};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type NativeR3SelfServiceSummaryFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Active-staff facts the schedule source needs (Operations
/// `activeStaff`: exactly one active engagement, else
/// `STAFF_LINK_REQUIRED`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Staff {
    pub roster_required: bool,
    pub engagement_id: String,
}

/// Composition-owned session resolution: the current WorkContext actor
/// for one registered Holding target (retained `requireWorkContext`).
pub trait ActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> NativeR3SelfServiceSummaryFuture<'a, SelfServiceActor>;
}

/// Operations active-staff read.
pub trait StaffPort: Send + Sync {
    fn active_staff<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> NativeR3SelfServiceSummaryFuture<'a, Staff>;
}

/// Records-owned next-published-shift read (SQL below).
pub trait ShiftPort: Send + Sync {
    fn next_shift<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        now_ms: i64,
    ) -> NativeR3SelfServiceSummaryFuture<'a, Option<NextShift>>;
}

/// People-payroll leave summary read (`leaveSummary`).
pub trait LeavePort: Send + Sync {
    fn leave<'a>(
        &'a self,
        actor: &'a SelfServiceActor,
    ) -> NativeR3SelfServiceSummaryFuture<'a, LeaveFacts>;
}

/// People-payroll overtime setup read (`overtimeSetup`).
pub trait OvertimePort: Send + Sync {
    fn overtime<'a>(
        &'a self,
        actor: &'a SelfServiceActor,
    ) -> NativeR3SelfServiceSummaryFuture<'a, OvertimeFacts>;
}

/// Work-projection work snapshot read (`workSnapshot`).
pub trait WorkPort: Send + Sync {
    fn work<'a>(
        &'a self,
        actor: &'a SelfServiceActor,
    ) -> NativeR3SelfServiceSummaryFuture<'a, WorkFacts>;
}

fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// The retained summary assembly over composition ports. Sources settle
/// independently and sequentially; the retained `Promise.allSettled`
/// carries no ordering side effects between reads, so isolation and
/// shaping match the TypeScript (see domain `assemble`).
pub struct NativeR3SelfServiceSummaryApp {
    pub actor: Arc<dyn ActorPort>,
    pub staff: Arc<dyn StaffPort>,
    pub shift: Arc<dyn ShiftPort>,
    pub leave: Arc<dyn LeavePort>,
    pub overtime: Arc<dyn OvertimePort>,
    pub work: Arc<dyn WorkPort>,
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl NativeR3SelfServiceSummaryApp {
    pub fn new(
        actor: Arc<dyn ActorPort>,
        staff: Arc<dyn StaffPort>,
        shift: Arc<dyn ShiftPort>,
        leave: Arc<dyn LeavePort>,
        overtime: Arc<dyn OvertimePort>,
        work: Arc<dyn WorkPort>,
    ) -> Self {
        Self {
            actor,
            staff,
            shift,
            leave,
            overtime,
            work,
            clock: Arc::new(system_now_ms),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    /// Settle the four sources for one resolved actor. The schedule
    /// source reads the next shift only for roster-required staff,
    /// exactly as retained (`roster_required === 1` gate).
    pub async fn summary_for(
        &self,
        actor: &SelfServiceActor,
    ) -> Result<SelfServiceSummary, BusinessError> {
        let now = (self.clock)();
        let shift = match self
            .staff
            .active_staff(&actor.company_id, &actor.user_id)
            .await
        {
            Ok(staff) if staff.roster_required => {
                match self
                    .shift
                    .next_shift(&actor.company_id, &staff.engagement_id, now)
                    .await
                {
                    Ok(next_shift) => ShiftOutcome::Ready {
                        roster_required: true,
                        next_shift,
                    },
                    Err(error) => ShiftOutcome::Failed(SourceFailure::classify(&error)),
                }
            }
            Ok(_) => ShiftOutcome::Ready {
                roster_required: false,
                next_shift: None,
            },
            Err(error) => ShiftOutcome::Failed(SourceFailure::classify(&error)),
        };
        let leave = match self.leave.leave(actor).await {
            Ok(facts) => LeaveOutcome::Ready(facts),
            Err(error) => LeaveOutcome::Failed(SourceFailure::classify(&error)),
        };
        let overtime = match self.overtime.overtime(actor).await {
            Ok(facts) => OvertimeOutcome::Ready(facts),
            Err(error) => OvertimeOutcome::Failed(SourceFailure::classify(&error)),
        };
        let work = match self.work.work(actor).await {
            Ok(facts) => WorkOutcome::Ready(facts),
            Err(error) => WorkOutcome::Failed(SourceFailure::classify(&error)),
        };
        assemble(actor, now, shift, leave, overtime, work)
    }
}

/// People-payroll package-enforcement mode (retained
/// `peoplePackageEnforcementMode()` branch): only `Enforced` selects
/// the commercial predicate; `Disabled` and `Shadow` read open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageMode {
    Disabled,
    Shadow,
    Enforced,
}

/// Retired `people_payroll_rd_records_self_service_summary_open`
/// statement (predicate `TRUE`). Binds: `$1` company, `$2` engagement,
/// `$3` now (epoch millis). Earliest-starting published, assigned,
/// active shift ending after `now`; one row at most.
pub const SQL_NEXT_SHIFT_OPEN: &str = "SELECT s.id,s.name,s.local_date,s.start_time,s.end_time,s.starts_at,s.ends_at,w.timezone FROM people_roster_assignments a JOIN people_roster_shifts s ON s.id=a.shift_id JOIN people_roster_weeks w ON w.id=s.week_id WHERE w.company_id=$1 AND TRUE AND a.engagement_id=$2 AND w.state='published' AND a.state='assigned' AND s.state='active' AND s.ends_at>$3 ORDER BY s.starts_at LIMIT 1";

/// Retired `people_payroll_rd_records_self_service_summary_enforced`
/// statement: people-workforce grant (v1) plus retained `people`
/// parent history (v1) at the workforce history clock.
pub const SQL_NEXT_SHIFT_ENFORCED: &str = "SELECT s.id,s.name,s.local_date,s.start_time,s.end_time,s.starts_at,s.ends_at,w.timezone FROM people_roster_assignments a JOIN people_roster_shifts s ON s.id=a.shift_id JOIN people_roster_weeks w ON w.id=s.week_id WHERE w.company_id=$1 AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=w.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=w.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=w.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=w.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) workforce_history_clock) AND a.engagement_id=$2 AND w.state='published' AND a.state='assigned' AND s.state='active' AND s.ends_at>$3 ORDER BY s.starts_at LIMIT 1";

/// Retired mode branch: only `Enforced` selects the commercial predicate.
pub fn next_shift_sql(mode: PackageMode) -> &'static str {
    if mode == PackageMode::Enforced {
        SQL_NEXT_SHIFT_ENFORCED
    } else {
        SQL_NEXT_SHIFT_OPEN
    }
}

fn shift_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn shift_int(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<Option<i64>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i32>, _>(column)
                .ok()
                .flatten()
                .map(i64::from)
        })
        .ok_or_else(unavailable)
}

fn pack_shift(row: &sqlx::postgres::PgRow) -> Result<NextShift, BusinessError> {
    Ok(NextShift {
        id: shift_text(row, "id")?,
        name: shift_text(row, "name")?,
        local_date: shift_text(row, "local_date")?,
        start_time: shift_text(row, "start_time")?,
        end_time: shift_text(row, "end_time")?,
        starts_at: shift_int(row, "starts_at")?,
        ends_at: shift_int(row, "ends_at")?,
        timezone: shift_text(row, "timezone")?,
    })
}

/// Read the next published shift for one engagement, if any.
pub async fn read_next_shift(
    connection: &mut PgConnection,
    company_id: &str,
    engagement_id: &str,
    now_ms: i64,
    mode: PackageMode,
) -> Result<Option<NextShift>, BusinessError> {
    if !valid_id(company_id) || !valid_id(engagement_id) {
        return Err(request_invalid());
    }
    let row = sqlx::query(next_shift_sql(mode))
        .bind(company_id)
        .bind(engagement_id)
        .bind(now_ms)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    row.as_ref().map(pack_shift).transpose()
}

/// Pool-backed [`ShiftPort`]. Composition supplies the package mode.
pub struct PgNextShiftRead {
    pool: DatabasePool,
    mode: PackageMode,
}

impl PgNextShiftRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            mode: PackageMode::Disabled,
        }
    }

    pub fn with_mode(pool: DatabasePool, mode: PackageMode) -> Self {
        Self { pool, mode }
    }
}

impl ShiftPort for PgNextShiftRead {
    fn next_shift<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        now_ms: i64,
    ) -> NativeR3SelfServiceSummaryFuture<'a, Option<NextShift>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company_id = company_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        let mode = self.mode;
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let engagement_id = engagement_id.clone();
                Box::pin(async move {
                    read_next_shift(&mut *connection, &company_id, &engagement_id, now_ms, mode)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

/// Legacy source prefixes and their workspace path: verbatim
/// `routePrefixes` from work-projection-ui `destination-registry.ts`.
/// Longest match wins; dispatch is order-independent.
const ROUTE_PREFIXES: &[(&str, &str)] = &[
    ("payroll", "people-organization/people/payroll"),
    ("people", "people-organization/people/directory"),
    ("people/settings", "people-organization/people/hr-settings"),
    ("people/payroll", "people-organization/people/payroll"),
    ("people/payslips", "people-organization/people/payslips"),
    ("people/organization", "people-organization/people/organization"),
    ("people/roster", "people-organization/people/roster"),
    ("people/evaluation", "people-organization/people/evaluation"),
    ("people/access", "people-organization/people/users-access"),
    ("people/clearance", "people-organization/people/clearance"),
    ("people/hire-handoffs", "people-organization/people/hire-handoffs"),
    ("people/move", "people-organization/people/move"),
    ("talent", "people-organization/talent"),
    ("benefits", "people-organization/benefits"),
    ("marketing", "customers-sales/marketing"),
    ("ecommerce", "customers-sales/ecommerce"),
    ("customers", "customers-sales/customers/directory"),
    ("crm", "customers-sales/sales/pipeline"),
    ("customer-followups", "customers-sales/sales/followups"),
    ("customer-identity", "customers-sales/customers/reviews/identity"),
    ("customer-duplicates", "customers-sales/customers/reviews/duplicates"),
    ("customer-access", "customers-sales/customers/reviews/access"),
    ("support", "customers-sales/customers/service/cases"),
    ("support/incidents", "customers-sales/customers/service/incidents"),
    ("support/sessions", "customers-sales/customers/service/sessions"),
    ("support/sla", "customers-sales/customers/service/sla"),
    ("support/ticket-portal", "customers-sales/customers/service/portal"),
    ("commerce/orders", "customers-sales/sales/documents/sales"),
    ("commerce", "customers-sales/sales/documents/sales"),
    ("procurement-rfqs", "purchasing/rfqs"),
    ("supplier-bills", "purchasing/supplier-bills"),
    ("landed-costs", "purchasing/landed-costs"),
    ("stock-counts", "inventory-quality/counts"),
    ("stock-transfers", "inventory-quality/transfers"),
    ("stock-transit", "inventory-quality/transit"),
    ("quality", "inventory-quality/quality"),
    ("projects", "projects-routines/projects"),
    ("staff-tasks", "projects-routines/tasks"),
    ("routine-templates", "projects-routines/routines"),
    ("operations", "projects-routines/operations"),
    ("field-service", "services/field-service"),
    ("requests", "services/desk"),
    ("assets", "services/assets/register"),
    ("maintenance", "services/assets/maintenance"),
    ("maintenance/plans", "services/assets/plans"),
    ("legal", "services/legal"),
    ("planning", "production/planning"),
    ("manufacturing", "production/manufacturing"),
    ("handbook", "knowledge/handbook/published"),
    ("learning", "knowledge/learning/assignments"),
    ("learn", "knowledge/guides"),
    ("future-features", "knowledge/roadmap"),
    ("executive", "insights/executive"),
    ("technology", "administration/technology"),
    ("settings", "administration"),
    ("agents", "administration/agents"),
    ("usage", "administration/usage"),
    ("finance", "finance/today"),
    ("finance/sales", "finance/documents/sales"),
    ("finance/invoices", "finance/documents/invoices"),
    ("expenses", "finance/documents/expenses"),
    ("finance/contracts", "finance/documents/contracts"),
    ("finance/due-drafts", "finance/documents/due-drafts"),
    ("finance/payments", "finance/cash/payments"),
    ("finance/bank", "finance/cash/bank"),
    ("finance/supplier-batches", "finance/cash/supplier-batches"),
    ("finance/refunds", "finance/cash/refunds"),
    ("finance/collections", "finance/cash/collections"),
    ("finance/accounting", "finance/accounting/journals"),
    ("finance/journals", "finance/accounting/journals"),
    ("finance/tax", "finance/accounting/tax"),
    ("finance/close", "finance/accounting/close"),
    ("finance/hotels", "finance/accounting/hotels"),
    ("finance/hotel-accounts", "finance/accounting/hotels/accounts"),
    ("finance/hotel-documents", "finance/accounting/hotels/documents"),
    ("finance/restaurants", "finance/accounting/restaurants"),
    ("finance/engines", "finance/accounting/engines"),
    ("finance/assets", "finance/accounting/assets"),
    ("finance/instruments", "finance/accounting/instruments"),
    ("finance/book-adjustments", "finance/accounting/book-adjustments"),
    ("finance/reports", "finance/reports/company"),
    ("finance/group", "finance/reports/group"),
    ("finance/group-editions", "finance/reports/group-editions"),
    ("finance/hospitality-settings", "finance/setup/hospitality-settings"),
    ("finance/hotel-import", "finance/setup/hotel-import"),
    ("finance/asset-policies", "finance/setup/asset-policies"),
    ("finance/thai-tax", "finance/setup/thai-tax"),
    ("finance/thai-documents", "finance/setup/thai-documents"),
    ("finance/statement-packages", "finance/reports/statement-packages"),
    ("hospitality/setup", "pms/setup"),
    ("feed", "home"),
    ("manage-erpx", "erpx-management"),
    ("manage-erpx/billing/usage", "erpx-management/usage"),
    ("manage-erpx/iam", "erpx-management/iam"),
];

fn word_chars(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `^(?:href|\w*Href|\w*_href)$` restricted to ASCII word characters,
/// exactly as retained `canonicalDestinationLinks` tests destination keys.
fn is_destination_key(key: &str) -> bool {
    key == "href"
        || key
            .strip_suffix("Href")
            .is_some_and(|prefix| prefix.is_empty() || word_chars(prefix))
        || key
            .strip_suffix("_href")
            .is_some_and(|prefix| prefix.is_empty() || word_chars(prefix))
}

/// Port of `canonicalDestinationLink` (work-projection-ui
/// `destination-links.ts`). `/api/` links and non-rooted links stay;
/// rooted legacy links with a longest `routePrefixes` match rewrite to
/// the mapped workspace path with tail (query/hash) preserved. The
/// retained `/holdings/`, `/platform`, absolute-URL and special-source
/// (`work`,`calendar`,`inbox`,`sales`,`customers`,`knowledge`,`pos`,`pms`)
/// arms delegate to full `canonicalUiHref` destination selection in
/// TypeScript; here they pass through unchanged (named residual).
pub fn canonical_destination_link(href: &str) -> String {
    if href.starts_with("/api/") {
        return href.to_owned();
    }
    if href.starts_with("/holdings/")
        || href.starts_with("/platform")
        || href.starts_with("http://")
        || href.starts_with("https://")
    {
        return href.to_owned();
    }
    if !href.starts_with('/') {
        return href.to_owned();
    }
    let rest = &href[1..];
    let source = rest.split(['?', '#']).next().unwrap_or("");
    let matched = ROUTE_PREFIXES
        .iter()
        .filter(|(prefix, _)| source == *prefix || source.starts_with(&format!("{prefix}/")))
        .max_by_key(|(prefix, _)| prefix.len());
    let Some((prefix, path)) = matched else {
        return href.to_owned();
    };
    let tail = &rest[prefix.len()..];
    format!("/{path}{tail}")
}

/// Port of `canonicalDestinationLinks({data})`: only string values
/// under destination keys change; everything else recurses verbatim.
pub fn canonical_destination_links(value: &mut Value) {
    match value {
        Value::Array(items) => {
            for item in items {
                canonical_destination_links(item);
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if is_destination_key(key)
                    && let Value::String(href) = item
                {
                    *href = canonical_destination_link(href);
                } else {
                    canonical_destination_links(item);
                }
            }
        }
        _ => {}
    }
}

/// Composition-owned backend: resolve the actor and settle the four
/// sources. [`NativeR3SelfServiceSummaryApp`] implements this over the
/// owner ports above.
pub trait NativeR3SelfServiceSummaryBackend: Send + Sync {
    fn summary<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> NativeR3SelfServiceSummaryFuture<'a, SelfServiceSummary>;
}

impl NativeR3SelfServiceSummaryBackend for NativeR3SelfServiceSummaryApp {
    fn summary<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> NativeR3SelfServiceSummaryFuture<'a, SelfServiceSummary> {
        Box::pin(async move {
            let actor = self.actor.resolve(host, holding_slug, headers).await?;
            self.summary_for(&actor).await
        })
    }
}

/// One registered Holding target. `origin` is the exact browser origin
/// for the host, for example `https://acme.jesadakorn.com`.
pub struct NativeR3SelfServiceSummaryTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeR3SelfServiceSummaryBackend>,
}

struct NativeR3SelfServiceSummaryState {
    targets: BTreeMap<(String, String), NativeR3SelfServiceSummaryTarget>,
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

/// Retained `errorResponse` envelope for business errors:
/// `{error:{code,message}}` at the error's HTTP status.
fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

/// Success response exactly as the retained handler built it:
/// `Response.json({data}, {headers: {'Cache-Control':
/// 'private, no-store', 'X-ERPX-Work-Count': count ?? 'unknown'}})`.
fn bounded(body: Value, work_count: Option<usize>) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    if let Ok(value) = HeaderValue::from_str(&work_count_header(work_count)) {
        response
            .headers_mut()
            .insert(HeaderName::from_static("x-erpx-work-count"), value);
    }
    response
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

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

/// Pure target check, exercised without a live pool.
pub fn validate_targets(
    targets: &[NativeR3SelfServiceSummaryTarget],
) -> Result<(), BusinessError> {
    let mut seen = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || seen
                .insert((&target.host, &target.holding_slug), ())
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if targets.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(())
}

/// Router for `GET /api/v1/holdings/{holdingSlug}/self-service/summary`.
/// GET only: the retained handler exported only `GET` (plus
/// `dynamic="force-dynamic"`); other methods fall through to the
/// router's 405.
pub fn native_r3_self_service_summary_router(
    targets: Vec<NativeR3SelfServiceSummaryTarget>,
) -> Result<Router, BusinessError> {
    validate_targets(&targets)?;
    let configured = targets
        .into_iter()
        .map(|target| ((target.host.clone(), target.holding_slug.clone()), target))
        .collect();
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/self-service/summary",
            get(read_summary),
        )
        .with_state(Arc::new(NativeR3SelfServiceSummaryState {
            targets: configured,
        })))
}

fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(request_invalid()),
    }
}

async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| request_invalid())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(request_invalid())
    }
}

async fn read_summary(
    State(state): State<Arc<NativeR3SelfServiceSummaryState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(not_found)?;
        let target = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(not_found)?;
        ensure_no_query(&request)?;
        ensure_empty_body(request).await?;
        target
            .backend
            .summary(&target.host, &target.holding_slug, &headers)
            .await
    }
    .await;
    match result {
        Ok(summary) => {
            let work_count = summary.work_count;
            let mut value = summary.value();
            canonical_destination_links(&mut value);
            bounded(value, work_count)
        }
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::native_r3_self_service_summary::{STAFF_LINK_MESSAGE, WorkItemFacts};
    use serde_json::{Value, json};
    use std::sync::Mutex;

    fn actor() -> SelfServiceActor {
        SelfServiceActor {
            company_id: "c1".into(),
            user_id: "u1".into(),
            assignment_id: "a1".into(),
        }
    }

    fn staff_link() -> BusinessError {
        BusinessError::new(
            FailureKind::Conflict,
            "STAFF_LINK_REQUIRED",
            "An active employee or contractor engagement and account are required in this company.",
        )
    }

    struct ActorFake;
    impl ActorPort for ActorFake {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> NativeR3SelfServiceSummaryFuture<'a, SelfServiceActor> {
            Box::pin(async move { Ok(actor()) })
        }
    }

    struct StaffFake(Result<Staff, BusinessError>);
    impl StaffPort for StaffFake {
        fn active_staff<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
        ) -> NativeR3SelfServiceSummaryFuture<'a, Staff> {
            match &self.0 {
                Ok(staff) => {
                    let staff = staff.clone();
                    Box::pin(async move { Ok(staff) })
                }
                Err(error) => {
                    let error = BusinessError::new(error.kind, error.code, error.message);
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    struct ShiftFake {
        calls: Arc<Mutex<Vec<(String, String, i64)>>>,
    }
    impl ShiftPort for ShiftFake {
        fn next_shift<'a>(
            &'a self,
            company: &'a str,
            engagement: &'a str,
            now: i64,
        ) -> NativeR3SelfServiceSummaryFuture<'a, Option<NextShift>> {
            self.calls
                .lock()
                .unwrap()
                .push((company.to_owned(), engagement.to_owned(), now));
            Box::pin(async move {
                Ok(Some(NextShift {
                    id: "s1".into(),
                    name: "Morning".into(),
                    local_date: "2026-12-11".into(),
                    start_time: "09:00".into(),
                    end_time: "17:00".into(),
                    starts_at: 10,
                    ends_at: 20,
                    timezone: "Asia/Bangkok".into(),
                }))
            })
        }
    }

    struct LeaveFake;
    impl LeavePort for LeaveFake {
        fn leave<'a>(
            &'a self,
            _actor: &'a SelfServiceActor,
        ) -> NativeR3SelfServiceSummaryFuture<'a, LeaveFacts> {
            Box::pin(async move {
                Ok(LeaveFacts {
                    setup_required: false,
                    policy: json!({"days": 6}),
                    setup_message: None,
                })
            })
        }
    }

    struct OvertimeFake;
    impl OvertimePort for OvertimeFake {
        fn overtime<'a>(
            &'a self,
            _actor: &'a SelfServiceActor,
        ) -> NativeR3SelfServiceSummaryFuture<'a, OvertimeFacts> {
            Box::pin(async move { Ok(OvertimeFacts::default()) })
        }
    }

    struct WorkFake;
    impl WorkPort for WorkFake {
        fn work<'a>(
            &'a self,
            _actor: &'a SelfServiceActor,
        ) -> NativeR3SelfServiceSummaryFuture<'a, WorkFacts> {
            Box::pin(async move {
                Ok(WorkFacts {
                    items: vec![WorkItemFacts {
                        my_action: true,
                        queue: Some("todo".into()),
                        relationships: vec!["requested".into()],
                        updated_at: 5,
                        wire: json!({"id": "a", "href": "/requests/r1"}),
                    }],
                    unavailable_sources: vec![],
                })
            })
        }
    }

    fn app(staff: StaffFake, calls: Arc<Mutex<Vec<(String, String, i64)>>>) -> NativeR3SelfServiceSummaryApp {
        NativeR3SelfServiceSummaryApp::new(
            Arc::new(ActorFake),
            Arc::new(staff),
            Arc::new(ShiftFake { calls }),
            Arc::new(LeaveFake),
            Arc::new(OvertimeFake),
            Arc::new(WorkFake),
        )
        .with_clock(Arc::new(|| 100))
    }

    #[tokio::test]
    async fn app_reads_shift_only_for_roster_staff() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let roster = app(
            StaffFake(Ok(Staff {
                roster_required: true,
                engagement_id: "e1".into(),
            })),
            calls.clone(),
        );
        let summary = roster.summary_for(&actor()).await.unwrap();
        assert_eq!(summary.work_count, Some(1));
        assert_eq!(summary.data["nextShift"]["name"], "Morning");
        assert_eq!(
            *calls.lock().unwrap(),
            vec![("c1".to_owned(), "e1".to_owned(), 100)]
        );

        let calls = Arc::new(Mutex::new(Vec::new()));
        let plain = app(
            StaffFake(Ok(Staff {
                roster_required: false,
                engagement_id: "e1".into(),
            })),
            calls.clone(),
        );
        let summary = plain.summary_for(&actor()).await.unwrap();
        assert_eq!(summary.data["rosterRequired"], false);
        assert_eq!(summary.data["nextShift"], Value::Null);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn app_staff_link_error_guides_setup_without_shift_read() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let unlinked = app(StaffFake(Err(staff_link())), calls.clone());
        let summary = unlinked.summary_for(&actor()).await.unwrap();
        assert_eq!(summary.data["staffSetupRequired"], true);
        assert_eq!(summary.data["setupBlockers"], json!([STAFF_LINK_MESSAGE]));
        assert_eq!(summary.data["unavailableSources"], json!([]));
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn next_shift_statements_keep_the_retired_shape() {
        assert!(SQL_NEXT_SHIFT_OPEN.contains("w.company_id=$1"));
        assert!(SQL_NEXT_SHIFT_OPEN.contains("AND TRUE AND"));
        assert!(SQL_NEXT_SHIFT_OPEN.contains("a.engagement_id=$2"));
        assert!(SQL_NEXT_SHIFT_OPEN.contains("s.ends_at>$3"));
        assert!(SQL_NEXT_SHIFT_OPEN.contains("w.state='published'"));
        assert!(SQL_NEXT_SHIFT_OPEN.contains("a.state='assigned'"));
        assert!(SQL_NEXT_SHIFT_OPEN.contains("s.state='active'"));
        assert!(SQL_NEXT_SHIFT_OPEN.ends_with("ORDER BY s.starts_at LIMIT 1"));
        assert!(!SQL_NEXT_SHIFT_OPEN.contains('?'));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("company_package_grants"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("company_package_history_rights"));
        assert!(
            SQL_NEXT_SHIFT_ENFORCED.contains("purchase.package_id='people-workforce'")
        );
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("parent.package_id='people'"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("parent.package_version IN (1)"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("a.engagement_id=$2"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.ends_with("ORDER BY s.starts_at LIMIT 1"));
        assert!(!SQL_NEXT_SHIFT_ENFORCED.contains('?'));
        assert!(!SQL_NEXT_SHIFT_ENFORCED.contains("AND TRUE AND"));
        assert_eq!(next_shift_sql(PackageMode::Disabled), SQL_NEXT_SHIFT_OPEN);
        assert_eq!(next_shift_sql(PackageMode::Shadow), SQL_NEXT_SHIFT_OPEN);
        assert_eq!(
            next_shift_sql(PackageMode::Enforced),
            SQL_NEXT_SHIFT_ENFORCED
        );
    }

    #[test]
    fn canonical_links_rewrite_only_destination_keys() {
        let mut value = json!({
            "href": "/requests/r1",
            "taskHref": "/people/roster?view=mine",
            "path": "/people/roster?view=mine",
            "apiHref": "/api/v1/holdings/acme/self-service/summary",
            "nested": {"action_href": "/finance/invoices", "label": "/finance/invoices"},
            "items": [{"href": "/tasks/people_payroll/x"}]
        });
        canonical_destination_links(&mut value);
        assert_eq!(value["href"], "/services/desk/r1");
        assert_eq!(
            value["taskHref"],
            "/people-organization/people/roster?view=mine"
        );
        // `path` is not a destination key: retained behavior leaves it.
        assert_eq!(value["path"], "/people/roster?view=mine");
        assert_eq!(
            value["apiHref"],
            "/api/v1/holdings/acme/self-service/summary"
        );
        assert_eq!(value["nested"]["action_href"], "/finance/documents/invoices");
        assert_eq!(value["nested"]["label"], "/finance/invoices");
        assert_eq!(value["items"][0]["href"], "/tasks/people_payroll/x");
        assert_eq!(canonical_destination_link("relative/path"), "relative/path");
        assert_eq!(
            canonical_destination_link("https://example.test/x"),
            "https://example.test/x"
        );
    }

    struct BackendFake {
        outcome: Result<SelfServiceSummary, BusinessError>,
    }

    impl NativeR3SelfServiceSummaryBackend for BackendFake {
        fn summary<'a>(
            &'a self,
            _host: &'a str,
            _slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> NativeR3SelfServiceSummaryFuture<'a, SelfServiceSummary> {
            match &self.outcome {
                Ok(summary) => {
                    let summary = SelfServiceSummary {
                        data: summary.data.clone(),
                        work_count: summary.work_count,
                    };
                    Box::pin(async move { Ok(summary) })
                }
                Err(error) => {
                    let error = BusinessError::new(error.kind, error.code, error.message);
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    fn target(backend: Arc<dyn NativeR3SelfServiceSummaryBackend>) -> NativeR3SelfServiceSummaryTarget {
        NativeR3SelfServiceSummaryTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
            backend,
        }
    }

    fn ok_backend(work_count: Option<usize>) -> Arc<dyn NativeR3SelfServiceSummaryBackend> {
        Arc::new(BackendFake {
            outcome: Ok(SelfServiceSummary {
                data: json!({
                    "companyId": "c1",
                    "attention": [{"id": "a", "href": "/requests/r1"}]
                }),
                work_count,
            }),
        })
    }

    #[test]
    fn targets_must_be_exact_distinct_registered_hosts() {
        assert!(validate_targets(&[target(ok_backend(Some(1)))]).is_ok());
        let mut bad_slug = target(ok_backend(None));
        bad_slug.holding_slug = "BAD SLUG".into();
        assert_eq!(
            validate_targets(&[bad_slug]).unwrap_err().code,
            "NATIVE_RECORDS_SELF_SERVICE_CONFIG_INVALID"
        );
        assert!(validate_targets(&[
            target(ok_backend(None)),
            target(ok_backend(None))
        ])
        .is_err());
        assert!(validate_targets(&[]).is_err());
    }

    async fn serve(
        backend: Arc<dyn NativeR3SelfServiceSummaryBackend>,
        raw: String,
    ) -> (u16, String, Value) {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let router = native_r3_self_service_summary_router(vec![target(backend)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        server.abort();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (
            status,
            text,
            serde_json::from_str(&body).unwrap_or(Value::Null),
        )
    }

    #[tokio::test]
    async fn envelope_headers_and_scope_are_exact() {
        let raw = "GET /api/v1/holdings/acme/self-service/summary HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\r\n".to_owned();
        let (code, text, body) = serve(ok_backend(Some(3)), raw.clone()).await;
        assert_eq!(code, 200);
        let lower = text.to_ascii_lowercase();
        assert!(lower.contains("cache-control: private, no-store"));
        assert!(lower.contains("x-erpx-work-count: 3"));
        assert_eq!(body["data"]["companyId"], json!("c1"));
        // Destination href inside the payload is canonicalized.
        assert_eq!(
            body["data"]["attention"][0]["href"],
            json!("/services/desk/r1")
        );

        // Null work count renders the literal `unknown`, never `0`.
        let (code, text, _) = serve(ok_backend(None), raw.clone()).await;
        assert_eq!(code, 200);
        assert!(text.to_ascii_lowercase().contains("x-erpx-work-count: unknown"));

        // Unregistered holding slug on a registered host: 404 NOT_FOUND.
        let (code, _, body) = serve(
            ok_backend(Some(1)),
            "GET /api/v1/holdings/other/self-service/summary HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        // Query string: 422 request-invalid (retained handler read no query).
        let (code, _, body) = serve(
            ok_backend(Some(1)),
            "GET /api/v1/holdings/acme/self-service/summary?x=1 HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], "RECORDS_SELF_SERVICE_REQUEST_INVALID");

        // Non-empty body on GET: 422.
        let (code, _, body) = serve(
            ok_backend(Some(1)),
            "GET /api/v1/holdings/acme/self-service/summary HTTP/1.1\r\nHost: acme.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\nxx".to_owned(),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], "RECORDS_SELF_SERVICE_REQUEST_INVALID");

        // POST is not exported by the retained handler: router 405.
        let (code, _, _) = serve(
            ok_backend(Some(1)),
            "POST /api/v1/holdings/acme/self-service/summary HTTP/1.1\r\nHost: acme.test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(code, 405);
    }

    #[tokio::test]
    async fn backend_errors_keep_code_message_and_status() {
        let backend: Arc<dyn NativeR3SelfServiceSummaryBackend> = Arc::new(BackendFake {
            outcome: Err(BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "Sign in to continue.",
            )),
        });
        let (code, _, body) = serve(
            backend,
            "GET /api/v1/holdings/acme/self-service/summary HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(code, 401);
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
        assert_eq!(body["error"]["message"], "Sign in to continue.");
    }
}
