//! Additive native business-readiness slice (R3 / L05).
//!
//! Scope: the `GET /api/v1/holdings/{holding_slug}/business-readiness`
//! handler — real SQLx over the Organization company-acceptance reads (the
//! statement constants owned by [`crate::adapters::native_acceptance_read`]),
//! the Platform Administration release-status reads (latest row, scope
//! inputs, gate reviews), the catalogue snapshot projection, the exact
//! `{"data": ...}` envelope and `Cache-Control: private, no-store`.
//!
//! The retained TypeScript authority is `businessReadiness` in
//! platform-runtime: `companyAuthority` + `companyBusinessAcceptance`
//! (Organization) + `companyReleaseStatus` (Platform Administration) over
//! the generated catalogue snapshot. The sibling `business-readiness/
//! releases` catch-all handler is a separate route and is not ported here.
//!
//! `canonicalDestinationLinks` in the retained handler only rewrites string
//! fields named `href`/`*Href`/`*_href`. No field of this payload (sign-off
//! flags, acceptance record, release gates, snapshot capabilities or
//! observations) carries such a key, so the exact envelope is the single
//! `data` wrapper.

use crate::adapters::native_acceptance_read::{
    AUTHORITY_SQL, BRANCHES_SQL, CEO_SQL, COMPANY_SQL, CURRENT_SQL, EVENTS_SQL, LEVELS_SQL,
    PLACEMENT_SQL, AcceptanceFacts, AcceptanceQuery, AcceptanceRow, CompanyRow, EventRow,
    valid_id,
};
use crate::application::native_r3_business_readiness::{
    BusinessReadinessRead, ReadinessFuture, handle,
};
use crate::domain::native_r3_business_readiness::{
    LEGAL_SCOPE, MAX_REVIEWS, PRODUCTION_SCOPE, ReadinessFacts, ReleaseFacts, ReleaseRow,
    ReviewRow, invalid, unavailable,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

// -- adapters: release-status SQL ---------------------------------------------
//
// Byte-identical renders of the retired TypeScript repository statements
// (see `native_release_acceptance_read` in Platform Administration, whose
// rendered-string hashes pin these statements), with `?` binds converted to
// sqlx `$n` in repository bind order.

/// `latestReleaseRowSql('*','AND scope_version=?')` for the default
/// production scope; binds `[company_id, scope_version]`.
pub const RELEASE_ROW_SQL: &str =
    "SELECT * FROM company_release_acceptances WHERE company_id=$1 AND scope_version=$2 ORDER BY created_at DESC,id DESC LIMIT 1";
/// `releaseRevisionReadSql(scope)` for the production scope.
pub const RELEASE_REVISION_PRODUCTION_SQL: &str =
    "SELECT revision FROM company_release_revisions WHERE company_id=$1";
/// `releaseRevisionReadSql(scope)` for the legal scope.
pub const RELEASE_REVISION_LEGAL_SQL: &str =
    "SELECT revision FROM company_legal_release_revisions WHERE company_id=$1";
/// `businessAcceptanceSetupSql('?', { columns: 'version,status' })`.
pub const RELEASE_SETUP_SQL: &str =
    "SELECT version,status FROM (SELECT \"company_id\",\"status\",\"version\" FROM company_business_acceptance) company_business_acceptance WHERE company_id=$1";
/// `activeBranchCountSql('?', { countAlias: 'count' })` (unqualified head).
pub const RELEASE_BRANCHES_SQL: &str =
    "SELECT count(*) count FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active'";
/// `SELECT ${releaseCurrencyPredicate('?')} AS compatible`; the single bind
/// is the company expression inside `scope_company`.
pub const RELEASE_CURRENCY_SQL: &str =
"SELECT (SELECT NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"currency\" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"name\",\"country_code\",\"currency\",\"frequency\",\"timezone\",\"calendar_json\",\"status\",\"created_by\",\"created_at\",\"updated_at\",\"overtime_multiplier_bps\",\"proration_method\",\"schedule_enabled\",\"pay_delay_days\",\"schedule_anchor_date\",\"schedule_version\" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))\n    FROM (SELECT $1::text AS id) scope_company) AS compatible";
/// The retired TypeScript `reviews` statement; binds are
/// `[requested_by, company_id, release_id]` in repository order.
pub const RELEASE_REVIEWS_SQL: &str =
"SELECT g.*,EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a WHERE a.id=g.assignment_id\n     AND a.company_id=g.company_id AND a.user_id=g.reviewer_id AND a.scope_kind='holding'\n     AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n     AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n     AND iam_role_allows(a.role,a.company_id,g.permission)\n     AND NOT iam_same_person(g.reviewer_id,$1,g.company_id)) authority_current\n     FROM company_release_gate_reviews g WHERE g.company_id=$2 AND g.release_id=$3";

// -- adapters: catalogue snapshot and compiled artifact ---------------------------

static SNAPSHOT: OnceLock<serde_json::Value> = OnceLock::new();

/// The generated catalogue snapshot the retained TypeScript application
/// imports statically (`business-readiness.generated.json`), parsed once.
pub fn snapshot() -> &'static serde_json::Value {
    SNAPSHOT.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/business-readiness.generated.json"
        ))
        .expect("business-readiness catalogue snapshot must be valid JSON")
    })
}

static SOFTWARE_VERSION: OnceLock<String> = OnceLock::new();

/// Compiled release artifact version (`release-artifact.json`
/// `softwareVersion`), read once from the same catalogue file the TypeScript
/// generator imports; `unbuilt` when absent or unreadable.
pub fn software_version() -> &'static str {
    SOFTWARE_VERSION
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn now_millis() -> i64 {
    i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis())
        .unwrap_or(i64::MAX)
}

fn company_row(row: sqlx::postgres::PgRow) -> Result<CompanyRow, BusinessError> {
    Ok(CompanyRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        display_name: row.try_get("display_name").map_err(|_| unavailable())?,
        status: row.try_get("status").map_err(|_| unavailable())?,
    })
}

fn acceptance_row(row: sqlx::postgres::PgRow) -> Result<AcceptanceRow, BusinessError> {
    Ok(AcceptanceRow {
        company_id: row.try_get("company_id").map_err(|_| unavailable())?,
        status: row.try_get("status").map_err(|_| unavailable())?,
        version: row.try_get("version").map_err(|_| unavailable())?,
        requested_by: row.try_get("requested_by").map_err(|_| unavailable())?,
        reviewed_by: row.try_get("reviewed_by").map_err(|_| unavailable())?,
        requested_at: row.try_get("requested_at").map_err(|_| unavailable())?,
        reviewed_at: row.try_get("reviewed_at").map_err(|_| unavailable())?,
        reason: row.try_get("reason").map_err(|_| unavailable())?,
        review_reason: row.try_get("review_reason").map_err(|_| unavailable())?,
        updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
    })
}

fn event_row(row: sqlx::postgres::PgRow) -> Result<EventRow, BusinessError> {
    Ok(EventRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        action: row.try_get("action").map_err(|_| unavailable())?,
        actor_id: row.try_get("actor_id").map_err(|_| unavailable())?,
        version: row.try_get("version").map_err(|_| unavailable())?,
        reason: row.try_get("reason").map_err(|_| unavailable())?,
        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
    })
}

fn release_row(row: &sqlx::postgres::PgRow) -> Result<ReleaseRow, BusinessError> {
    Ok(ReleaseRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        company_id: row.try_get("company_id").map_err(|_| unavailable())?,
        scope_version: row.try_get("scope_version").map_err(|_| unavailable())?,
        software_version: row.try_get("software_version").map_err(|_| unavailable())?,
        configuration_revision: row
            .try_get("configuration_revision")
            .map_err(|_| unavailable())?,
        setup_version: row.try_get("setup_version").map_err(|_| unavailable())?,
        evidence_sha256: row
            .try_get("evidence_sha256")
            .map_err(|_| unavailable())?,
        evidence_json: row.try_get("evidence_json").map_err(|_| unavailable())?,
        requested_by: row.try_get("requested_by").map_err(|_| unavailable())?,
        version: row.try_get("version").map_err(|_| unavailable())?,
        revoked_at: row.try_get("revoked_at").map_err(|_| unavailable())?,
        reason: row.try_get("reason").map_err(|_| unavailable())?,
        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
        updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
    })
}

/// Postgres-backed owner reader. The company-acceptance reads, the authority
/// probe and the release-status reads share one unit so checks, record,
/// gates and inputs form a consistent snapshot. No lock is taken and no
/// command is executed by this read port.
pub struct PgBusinessReadinessRead {
    pool: DatabasePool,
}

impl PgBusinessReadinessRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl BusinessReadinessRead for PgBusinessReadinessRead {
    fn read<'a>(&'a self, query: &'a AcceptanceQuery) -> ReadinessFuture<'a, ReadinessFacts> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = query.company.clone();
        let assignment = query.assignment.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let assignment = assignment.clone();
                Box::pin(async move {
                    // Company-acceptance reads (Organization owner statements
                    // shared with `native_acceptance_read`).
                    let company_row = sqlx::query(COMPANY_SQL)
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .map(company_row)
                        .transpose()?;
                    let branches = sqlx::query_scalar::<_, i64>(BRANCHES_SQL)
                        .bind(company.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let levels = sqlx::query_scalar::<_, i64>(LEVELS_SQL)
                        .bind(company.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let ceo = sqlx::query_scalar::<_, i64>(CEO_SQL)
                        .bind(company.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let incomplete = sqlx::query_scalar::<_, i64>(PLACEMENT_SQL)
                        .bind(company.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let current = sqlx::query(CURRENT_SQL)
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .map(acceptance_row)
                        .transpose()?;
                    let event_rows = sqlx::query(EVENTS_SQL)
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let events = event_rows
                        .into_iter()
                        .map(event_row)
                        .collect::<Result<Vec<_>, BusinessError>>()?;
                    let now = now_millis();
                    let authority = sqlx::query_scalar::<_, i32>(AUTHORITY_SQL)
                        .bind(assignment.as_str())
                        .bind(company.as_str())
                        .bind("organization.manage")
                        .bind(now)
                        .bind(now)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .is_some();
                    // Release-status reads: latest production-scope row, then
                    // scope-selected inputs, then gate reviews for that row.
                    let found = sqlx::query(RELEASE_ROW_SQL)
                        .bind(company.as_str())
                        .bind(PRODUCTION_SCOPE)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let row = found.as_ref().map(release_row).transpose()?;
                    let revision_sql = match row.as_ref() {
                        Some(entry) if entry.scope_version == LEGAL_SCOPE => {
                            RELEASE_REVISION_LEGAL_SQL
                        }
                        Some(entry) if entry.scope_version == PRODUCTION_SCOPE => {
                            RELEASE_REVISION_PRODUCTION_SQL
                        }
                        Some(_) => return Err(PgTransactionError::Business(unavailable())),
                        None => RELEASE_REVISION_PRODUCTION_SQL,
                    };
                    let revision = sqlx::query_scalar::<_, i64>(revision_sql)
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let setup_row = sqlx::query(RELEASE_SETUP_SQL)
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let setup = match &setup_row {
                        Some(found) => Some((
                            found
                                .try_get::<i64, _>("version")
                                .map_err(|_| PgTransactionError::Business(unavailable()))?,
                            found
                                .try_get::<String, _>("status")
                                .map_err(|_| PgTransactionError::Business(unavailable()))?,
                        )),
                        None => None,
                    };
                    let release_branches = sqlx::query_scalar::<_, i64>(RELEASE_BRANCHES_SQL)
                        .bind(company.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let currency_compatible = sqlx::query_scalar::<_, bool>(RELEASE_CURRENCY_SQL)
                        .bind(company.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let reviews = match &row {
                        Some(entry) => {
                            let rows = sqlx::query(RELEASE_REVIEWS_SQL)
                                .bind(entry.requested_by.as_str())
                                .bind(company.as_str())
                                .bind(entry.id.as_str())
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            if rows.len() > MAX_REVIEWS {
                                return Err(PgTransactionError::Business(unavailable()));
                            }
                            rows.iter()
                                .map(|found| {
                                    Ok(ReviewRow {
                                        criterion_id: found
                                            .try_get("criterion_id")
                                            .map_err(|_| unavailable())?,
                                        state: found.try_get("state").map_err(|_| unavailable())?,
                                        reviewer_id: found
                                            .try_get("reviewer_id")
                                            .map_err(|_| unavailable())?,
                                        reason: found.try_get("reason").map_err(|_| unavailable())?,
                                        reviewed_at: found
                                            .try_get("reviewed_at")
                                            .map_err(|_| unavailable())?,
                                        authority_current: found
                                            .try_get("authority_current")
                                            .map_err(|_| unavailable())?,
                                    })
                                })
                                .collect::<Result<Vec<_>, BusinessError>>()?
                        }
                        None => Vec::new(),
                    };
                    Ok(ReadinessFacts {
                        acceptance: AcceptanceFacts {
                            company: company_row,
                            branches,
                            levels,
                            ceo,
                            incomplete,
                            current,
                            events,
                            authority,
                        },
                        release: ReleaseFacts {
                            row,
                            revision,
                            setup,
                            branches: Some(release_branches),
                            currency_compatible: Some(currency_compatible),
                            reviews,
                        },
                    })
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

// -- adapters: owner-local axum ingress ----------------------------------------

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, header, routing::get, serde_json,
};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_PERSON_IDS: HeaderName = HeaderName::from_static("x-erpx-context-person-ids");
const CONTEXT_SCOPE: HeaderName = HeaderName::from_static("x-erpx-context-scope");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");

/// One exact registered browser origin/Holding pair. Loose patterns and
/// duplicates are rejected so one Holding cannot read another Holding's
/// readiness state.
#[derive(Clone, Debug)]
pub struct LaneTarget {
    pub host: String,
    pub holding_slug: String,
}

struct LaneState {
    targets: BTreeMap<(String, String), Arc<dyn BusinessReadinessRead>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ORGANIZATION_BUSINESS_READINESS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_BUSINESS_READINESS_READ_RESPONSE_INVALID",
        "The native business-readiness read could not be encoded.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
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

fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn values(headers: &HeaderMap, name: HeaderName) -> Result<Vec<String>, BusinessError> {
    match unique_header(headers, name)? {
        Some(value) => Ok(value
            .split(',')
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect()),
        None => Ok(Vec::new()),
    }
}

fn actor(headers: &HeaderMap) -> Result<AcceptanceQuery, BusinessError> {
    let company = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?
        .to_owned();
    let user = unique_header(headers, CONTEXT_USER)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?
        .to_owned();
    let assignment = unique_header(headers, CONTEXT_ASSIGNMENT)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?
        .to_owned();
    let scope = unique_header(headers, CONTEXT_SCOPE)?
        .filter(|value| valid_id(value))
        .ok_or_else(invalid)?
        .to_owned();
    let branch = unique_header(headers, CONTEXT_BRANCH)?.map(str::to_owned);
    let department = unique_header(headers, CONTEXT_DEPARTMENT)?.map(str::to_owned);
    Ok(AcceptanceQuery {
        company,
        user,
        assignment,
        permissions: values(headers, CONTEXT_PERMISSIONS)?,
        person_ids: values(headers, CONTEXT_PERSON_IDS)?,
        scope,
        branch,
        department,
    })
}

fn router_with_readers(
    targets: Vec<(LaneTarget, Arc<dyn BusinessReadinessRead>)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in targets {
        if target.host.is_empty()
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
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/business-readiness",
            get(readiness),
        )
        .with_state(Arc::new(LaneState { targets: configured })))
}

/// Build the native business-readiness router. The lead mounts it; no
/// composition is edited here. One owner reader is shared across exact
/// distinct targets.
pub fn router(pool: DatabasePool, targets: Vec<LaneTarget>) -> Result<Router, BusinessError> {
    let reader: Arc<dyn BusinessReadinessRead> = Arc::new(PgBusinessReadinessRead::new(pool));
    router_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )
}

/// Build the router with one owner reader and database pool per Holding.
pub fn router_for_holdings(
    targets: Vec<(LaneTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let reader: Arc<dyn BusinessReadinessRead> =
                    Arc::new(PgBusinessReadinessRead::new(pool));
                (target, reader)
            })
            .collect(),
    )
}

async fn readiness(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let query = actor(request.headers())?;
        let envelope = handle(reader.as_ref(), &query, snapshot(), software_version()).await?;
        serde_json::to_value(envelope).map_err(|_| response_invalid())
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_acceptance_read::{AcceptanceFacts, AcceptanceRow, CompanyRow, EventRow};

    struct Stub {
        facts: Result<ReadinessFacts, BusinessError>,
    }

    impl BusinessReadinessRead for Stub {
        fn read<'a>(&'a self, _: &'a AcceptanceQuery) -> ReadinessFuture<'a, ReadinessFacts> {
            let facts = self.facts.clone();
            Box::pin(async move { facts })
        }
    }

    fn facts() -> ReadinessFacts {
        ReadinessFacts {
            acceptance: AcceptanceFacts {
                company: Some(CompanyRow {
                    id: "acme-co".into(),
                    display_name: "Acme".into(),
                    status: "active".into(),
                }),
                branches: 1,
                levels: 6,
                ceo: 1,
                incomplete: 0,
                current: Some(AcceptanceRow {
                    company_id: "acme-co".into(),
                    status: "accepted".into(),
                    version: 2,
                    requested_by: "user-1".into(),
                    reviewed_by: Some("reviewer-1".into()),
                    requested_at: 10,
                    reviewed_at: Some(11),
                    reason: "Ready".into(),
                    review_reason: None,
                    updated_at: 11,
                }),
                events: vec![EventRow {
                    id: "event-1".into(),
                    action: "accepted".into(),
                    actor_id: "reviewer-1".into(),
                    version: 2,
                    reason: "Ready".into(),
                    created_at: 11,
                }],
                authority: true,
            },
            release: ReleaseFacts {
                row: None,
                revision: None,
                setup: Some((2, "accepted".into())),
                branches: Some(1),
                currency_compatible: Some(true),
                reviews: vec![],
            },
        }
    }

    #[test]
    fn release_statements_are_select_only_company_keyed_and_bound() {
        for statement in [
            RELEASE_ROW_SQL,
            RELEASE_REVISION_PRODUCTION_SQL,
            RELEASE_REVISION_LEGAL_SQL,
            RELEASE_SETUP_SQL,
            RELEASE_BRANCHES_SQL,
            RELEASE_CURRENCY_SQL,
            RELEASE_REVIEWS_SQL,
        ] {
            let head = statement.trim_start().to_ascii_uppercase();
            assert!(head.starts_with("SELECT"), "owner read must be SELECT-only");
            assert!(!statement.contains('?'), "binds must be sqlx placeholders");
            assert!(statement.contains("company_id=$") || statement.contains("$1::text"), "read must be Company-keyed");
            for banned in ["INSERT INTO", "UPDATE ", "DELETE FROM", "LOCK TABLE"] {
                assert!(!statement.contains(banned), "{banned} in statement");
            }
        }
        assert!(RELEASE_ROW_SQL.contains("ORDER BY created_at DESC,id DESC LIMIT 1"));
        assert!(RELEASE_REVIEWS_SQL.contains("iam_same_person(g.reviewer_id,$1,g.company_id)"));
        assert!(RELEASE_REVIEWS_SQL.contains("g.company_id=$2 AND g.release_id=$3"));
        assert!(RELEASE_CURRENCY_SQL.contains("scope_company"));
    }

    #[test]
    fn catalogue_snapshot_parses_with_expected_shape() {
        let value = snapshot();
        assert_eq!(value["capabilities"].as_array().unwrap().len(), 187);
        assert_eq!(value["observations"].as_array().unwrap().len(), 142);
        assert!(value["evidenceLedgerSha256"].as_str().is_some());
    }

    fn router_with() -> Router {
        let reader: Arc<dyn BusinessReadinessRead> = Arc::new(Stub { facts: Ok(facts()) });
        router_with_readers(vec![(
            LaneTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
            },
            reader,
        )])
        .unwrap()
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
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
        (status, text)
    }

    async fn spawn(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    fn request(host: &str, scope: &str, branch: Option<&str>) -> String {
        format!(
            "GET /api/v1/holdings/acme/business-readiness HTTP/1.1\r\nHost: {host}\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-permissions: organization.manage\r\nx-erpx-context-person-ids: \r\nx-erpx-context-scope: {scope}\r\n{}\r\nConnection: close\r\n\r\n",
            branch
                .map(|value| format!("x-erpx-context-branch: {value}\r\n"))
                .unwrap_or_default()
        )
    }

    #[tokio::test]
    async fn exact_holding_reads_readiness_and_fences_other_scopes() {
        let (addr, server) = spawn(router_with()).await;
        let (status, text) =
            http(addr, request("acme.example.test", "holding", None)).await;
        assert_eq!(status, 200);
        // The catalogue projection is large (187 capabilities), so assert on
        // the raw body instead of a single-shot JSON parse of the framing.
        assert!(text.contains("\"scope\":\"workspace_simulation\""));
        assert!(text.contains("\"companySignOff\":true"));
        assert!(text.contains("\"evidenceLedgerSha256\""));

        let wrong_host = http(addr, request("other.example.test", "holding", None)).await;
        assert_eq!(wrong_host.0, 404);
        let branched = http(addr, request("acme.example.test", "branch", Some("branch-1"))).await;
        assert_eq!(branched.0, 403);
        assert!(branched.1.contains("COMPANY_READINESS_ACCESS_REQUIRED"));
        let _ = server.abort();
    }
}
