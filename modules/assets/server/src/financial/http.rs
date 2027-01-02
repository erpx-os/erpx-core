//! Native HTTP ingress for the Finance-owned Assets accounting reads.
//!
//! The retained Next handlers under
//! `holdings/{holding_slug}/assets/financial-assets` are a Finance-owned seam
//! exposed by the Assets application. This module registers only their three
//! GET shapes (workspace root, one asset detail, posting prerequisites);
//! every identifier is bound by SQLx against the Holding pool and every query
//! is Company-scoped. Composition registers exact `(Host, holding_slug,
//! company)` targets and supplies the authority flags on
//! [`PgFinancialAssetsBackend`]; a request can never supply SQL, another
//! Company or another Holding.
//!
//! POST commands (create/edit/cancel/recognize/disposals and the reference
//! setup writes) are registered by `asset_accounting_router` in
//! `asset_accounting_http`; composition mounts the Finance owner backend
//! there and normally [`PgFinancialAssetsBackend`] here.
use crate::read::asset_register_reads::domain;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, get, header, json, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub const ASSET_LIST_SQL: &str = concat!(
    "SELECT id,asset_number,name,status,version,currency,cost_minor,accumulated_depreciation_minor ",
    "FROM finance_assets WHERE company_id=$1 ORDER BY asset_number,id"
);
pub const ASSET_DETAIL_SQL: &str = concat!(
    "SELECT a.id,a.account_id,a.asset_number,a.name,a.status,a.version,a.currency,",
    "a.cost_minor,a.residual_minor,a.useful_life_months,a.in_service_date::text AS in_service_date,",
    "a.accumulated_depreciation_minor,a.depreciation_account_id,",
    "a.depreciation_expense_account_id,a.activation_journal_id,a.created_by,c.chart_id,",
    "(c.id IS NOT NULL) AS has_account ",
    "FROM finance_assets a LEFT JOIN finance_accounts c ON c.id=a.account_id AND c.company_id=a.company_id ",
    "WHERE a.id=$1 AND a.company_id=$2"
);
pub const DISPOSALS_SQL: &str = concat!(
    "SELECT id,status,version,asset_version,left(entry_date,10) AS entry_date,proceeds_minor,period_id,proceeds_account_id,evidence_ref,journal_id,created_by,decided_by ",
    "FROM finance_asset_disposals WHERE asset_id=$1 AND company_id=$2 ORDER BY created_at,id"
);
pub const EVENTS_SQL: &str = concat!(
    "SELECT id,event_type,asset_version,created_at ",
    "FROM finance_asset_events WHERE asset_id=$1 AND company_id=$2 ORDER BY created_at,id"
);
pub const DEPRECIATIONS_SQL: &str = concat!(
    "SELECT id,depreciation_month::text AS depreciation_month,left(entry_date,10) AS entry_date,amount_minor,journal_id ",
    "FROM finance_asset_depreciations WHERE asset_id=$1 AND company_id=$2 ORDER BY ordinal,id"
);
pub const PHYSICAL_LINKS_SQL: &str = concat!(
    "SELECT id,code,name,lifecycle_status AS status,version FROM operational_assets ",
    "WHERE company_id=$1 AND finance_asset_id=$2 AND ($3::text IS NULL OR branch_id=$3) ",
    "AND ($4::text IS NULL OR department_id=$4) ORDER BY id"
);
pub const ACCOUNT_OPTIONS_SQL: &str = concat!(
    "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.status,a.currency ",
    "FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id ",
    "WHERE a.company_id=$1 AND a.status='active' AND c.status='active' AND NOT EXISTS(SELECT 1 FROM finance_book_rules r ",
    "WHERE r.company_id=a.company_id AND r.secondary_chart_id=a.chart_id AND r.status='approved') ",
    "ORDER BY a.code,a.id"
);
pub const PERIOD_OPTIONS_SQL: &str = concat!(
    "SELECT id,name,left(start_date,10) AS start_date,left(end_date,10) AS end_date,state ",
    "FROM finance_periods WHERE company_id=$1 AND state='open' ORDER BY end_date DESC,id"
);
pub const DIMENSIONS_SQL: &str = concat!(
    "SELECT id,code,name,required FROM finance_dimension_definitions ",
    "WHERE company_id=$1 AND status='active' ORDER BY code"
);
pub const DIMENSION_VALUES_SQL: &str = concat!(
    "SELECT dimension_id,code,name FROM finance_dimension_values ",
    "WHERE company_id=$1 AND status='active' ORDER BY code"
);
pub const PREREQ_CHARTS_SQL: &str = concat!(
    "SELECT c.id,c.name,c.base_currency,c.status,c.version FROM finance_charts c ",
    "WHERE c.company_id=$1 AND c.status='active' ORDER BY c.id"
);
pub const PREREQ_ACCOUNTS_SQL: &str = concat!(
    "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version ",
    "FROM finance_accounts a WHERE a.company_id=$1 AND a.status='active' ORDER BY a.id"
);
pub const PREREQ_PERIODS_SQL: &str = concat!(
    "SELECT p.id,p.name,left(p.start_date,10) AS start_date,left(p.end_date,10) AS end_date,p.state,p.close_version AS version ",
    "FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.id"
);
pub const PREREQ_RATES_SQL: &str = concat!(
    "SELECT r.id,r.currency,left(r.effective_date::text,10) AS effective_date,r.currency_per_usd::text AS currency_per_usd,",
    "r.confirmed_at ",
    "FROM company_fx_rates r WHERE r.company_id=$1 ORDER BY r.id"
);
pub const PREREQ_MONEY_SQL: &str = concat!(
    "SELECT 'settings' AS kind FROM company_money_settings WHERE company_id=$1 ",
    "UNION ALL SELECT 'scale:'||currency AS kind FROM company_currency_scales WHERE company_id=$1 ",
    "ORDER BY kind"
);
/// Retained Finance owner guard: linked rows must share the asset Company.
pub const SOURCE_INVALID_SQL: &str = concat!(
    "SELECT EXISTS(SELECT 1 FROM finance_assets a LEFT JOIN finance_accounts c ",
    "ON c.id=a.account_id AND c.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND c.id IS NULL) ",
    "OR EXISTS(SELECT 1 FROM finance_assets a LEFT JOIN finance_accounts d ",
    "ON d.id=a.depreciation_account_id AND d.company_id=a.company_id LEFT JOIN finance_accounts e ",
    "ON e.id=a.depreciation_expense_account_id AND e.company_id=a.company_id ",
    "WHERE a.id=$1 AND a.company_id=$2 AND ((a.depreciation_account_id IS NOT NULL AND d.id IS NULL) OR (a.depreciation_expense_account_id IS NOT NULL AND e.id IS NULL))) ",
    "OR EXISTS(SELECT 1 FROM finance_asset_disposals d JOIN finance_assets a ON a.id=d.asset_id ",
    "WHERE a.id=$1 AND a.company_id=$2 AND d.company_id<>a.company_id) ",
    "OR EXISTS(SELECT 1 FROM finance_asset_disposals d JOIN finance_assets a ON a.id=d.asset_id ",
    "LEFT JOIN finance_journals j ON j.id=d.journal_id ",
    "WHERE a.id=$1 AND a.company_id=$2 AND d.journal_id IS NOT NULL AND (j.id IS NULL OR j.company_id<>a.company_id)) ",
    "OR EXISTS(SELECT 1 FROM finance_asset_events e JOIN finance_assets a ON a.id=e.asset_id ",
    "WHERE a.id=$1 AND a.company_id=$2 AND e.company_id<>a.company_id) ",
    "OR EXISTS(SELECT 1 FROM finance_asset_depreciations d JOIN finance_assets a ON a.id=d.asset_id ",
    "WHERE a.id=$1 AND a.company_id=$2 AND d.company_id<>a.company_id) ",
    "OR EXISTS(SELECT 1 FROM finance_asset_depreciations d JOIN finance_assets a ON a.id=d.asset_id ",
    "LEFT JOIN finance_journals j ON j.id=d.journal_id ",
    "WHERE a.id=$1 AND a.company_id=$2 AND (j.id IS NULL OR j.company_id<>a.company_id)) ",
    "OR EXISTS(SELECT 1 FROM finance_asset_policy_editions p JOIN finance_assets a ON a.id=p.asset_id ",
    "WHERE a.id=$1 AND a.company_id=$2 AND p.company_id<>a.company_id) ",
    "OR EXISTS(SELECT 1 FROM finance_asset_policy_runs r JOIN finance_assets a ON a.id=r.asset_id ",
    "JOIN finance_asset_policy_editions p ON p.id=r.policy_id WHERE a.id=$1 AND a.company_id=$2 ",
    "AND (r.company_id<>a.company_id OR p.company_id<>a.company_id OR p.asset_id<>a.id)) ",
    "OR EXISTS(SELECT 1 FROM operational_asset_finance_links l LEFT JOIN operational_assets a ",
    "ON a.id=l.asset_id AND a.company_id=$2 AND a.finance_asset_id=$1 ",
    "WHERE l.finance_asset_id=$1 AND a.id IS NULL) ",
    "OR EXISTS(SELECT 1 FROM maintenance_work_orders w JOIN operational_assets a ON a.id=w.asset_id ",
    "WHERE a.company_id=$2 AND a.finance_asset_id=$1 AND w.company_id<>a.company_id) AS invalid"
);

const RESERVED: [&str; 6] = ["prerequisites", "charts", "accounts", "periods", "rates", "disposals"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subpath {
    Root,
    Prerequisites,
    Asset(String),
}

/// Only the three GET shapes retained by the Next catch-all are accepted.
/// Like the retained handler, any single non-reserved segment is an asset
/// id lookup (a missing id resolves to `ASSET_NOT_FOUND`, never a shape
/// rejection).
pub fn parse_subpath(wildcard: &str) -> Option<Subpath> {
    let parts: Vec<&str> = wildcard.split('/').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [] => Some(Subpath::Root),
        [one] if *one == "prerequisites" => Some(Subpath::Prerequisites),
        [one] if !RESERVED.contains(one) => Some(Subpath::Asset((*one).to_owned())),
        _ => None,
    }
}

/// Mirror the retained TS prerequisites rate text: decimal trailing zeros
/// (and a then-trailing dot) are stripped; integers without a dot pass
/// through unchanged.
pub fn strip_rate_trailing_zeros(value: &str) -> String {
    if !value.contains('.') {
        return value.to_owned();
    }
    let trimmed = value.trim_end_matches('0');
    match trimmed.strip_suffix('.') {
        Some(stripped) => stripped.to_owned(),
        None => trimmed.to_owned(),
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Workspace not found.")
}

fn choose_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Choose an Assets financial record or its prerequisites.",
    )
}

fn asset_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ASSET_NOT_FOUND",
        "Asset not found.",
    )
}

fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "ASSETS_FINANCIAL_REQUEST_INVALID",
        "Use one unambiguous Assets financial read request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_FINANCIAL_READ_UNAVAILABLE",
        "The native Assets financial read is unavailable.",
    )
}

fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ASSETS_FINANCIAL_SOURCE_CHANGED",
        "The original Asset financial/physical owner relationship requires review.",
    )
}

fn chart_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ASSETS_FINANCIAL_SOURCE_CHANGED",
        "The original Asset chart identity is unavailable.",
    )
}

pub type FinancialAssetsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug)]
pub struct FinancialAssetsReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned read port. Implementations mint no actor or Company;
/// the Company on the request is the registered target Company.
pub trait FinancialAssetsBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: FinancialAssetsReadRequest<'a>,
        asset_id: Option<&'a str>,
    ) -> FinancialAssetsFuture<'a, serde_json::Value>;
    fn prerequisites<'a>(
        &'a self,
        request: FinancialAssetsReadRequest<'a>,
    ) -> FinancialAssetsFuture<'a, serde_json::Value>;
}

/// PostgreSQL owner backend. Composition binds the pool, the registered
/// Company, the opaque command-context token and every capability flag from
/// the resolved authority; this type executes SQL only.
pub struct PgFinancialAssetsBackend {
    pub pool: DatabasePool,
    pub company_id: String,
    pub user_id: String,
    pub person_user_ids: Vec<String>,
    pub context_key: Option<String>,
    pub workspace_reason: Option<&'static str>,
    pub prerequisites_reason: Option<&'static str>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub can_create: bool,
    pub can_read_physical_register: bool,
    pub can_register_physical: bool,
    pub can_write: bool,
    pub can_approve: bool,
    pub independent: bool,
    pub recognition_settled: bool,
    pub disposal_settled: bool,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
}

/// Composition-resolved authority/purchase predicates for one target actor.
/// Each flag is the exact equivalent of the predicate the retained TS
/// handlers derive per request (`finance.write`/`finance.approve`,
/// purchased `newWork`/`settleExisting`, and the same-person pre-check);
/// none is ever taken from the request. `independent` arms the per-asset
/// `created_by != user_id` recognition gate checked in the detail read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PgFinancialAssetsCapabilities {
    pub can_create: bool,
    pub can_read_physical_register: bool,
    pub can_register_physical: bool,
    pub can_write: bool,
    pub can_approve: bool,
    pub independent: bool,
    pub recognition_settled: bool,
    pub disposal_settled: bool,
    pub can_create_chart: bool,
    pub can_create_account: bool,
    pub can_create_period: bool,
    pub can_confirm_rate: bool,
}

impl PgFinancialAssetsBackend {
    /// Bind the Holding pool, registered Company and actor user id. Every
    /// capability starts denied, both unavailable reasons start `None` (the
    /// live SQL reads run) and no scope node is bound; composition opts in
    /// through the `with_*` constructors. Opens no connection.
    pub fn new(
        pool: DatabasePool,
        company_id: impl Into<String>,
        user_id: impl Into<String>,
    ) -> Self {
        Self {
            pool,
            company_id: company_id.into(),
            user_id: user_id.into(),
            person_user_ids: Vec::new(),
            context_key: None,
            workspace_reason: None,
            prerequisites_reason: None,
            branch_id: None,
            department_id: None,
            can_create: false,
            can_read_physical_register: false,
            can_register_physical: false,
            can_write: false,
            can_approve: false,
            independent: false,
            recognition_settled: false,
            disposal_settled: false,
            can_create_chart: false,
            can_create_account: false,
            can_create_period: false,
            can_confirm_rate: false,
        }
    }

    /// Apply the composition-resolved predicates for this target actor.
    pub fn with_capabilities(mut self, capabilities: PgFinancialAssetsCapabilities) -> Self {
        self.can_create = capabilities.can_create;
        self.can_read_physical_register = capabilities.can_read_physical_register;
        self.can_register_physical = capabilities.can_register_physical;
        self.can_write = capabilities.can_write;
        self.can_approve = capabilities.can_approve;
        self.independent = capabilities.independent;
        self.recognition_settled = capabilities.recognition_settled;
        self.disposal_settled = capabilities.disposal_settled;
        self.can_create_chart = capabilities.can_create_chart;
        self.can_create_account = capabilities.can_create_account;
        self.can_create_period = capabilities.can_create_period;
        self.can_confirm_rate = capabilities.can_confirm_rate;
        self
    }

    /// Bind the opaque command-context token echoed in live replies.
    pub fn with_context_key(mut self, context_key: Option<String>) -> Self {
        self.context_key = context_key;
        self
    }

    /// Fail one read family closed with its retained unavailable reason
    /// (`Some`) or run its live SQL (`None`).
    pub fn with_unavailable_reasons(
        mut self,
        workspace_reason: Option<&'static str>,
        prerequisites_reason: Option<&'static str>,
    ) -> Self {
        self.workspace_reason = workspace_reason;
        self.prerequisites_reason = prerequisites_reason;
        self
    }

    /// Bind the nullable physical-link scope nodes (`None` binds SQL NULL).
    pub fn with_physical_scope(
        mut self,
        branch_id: Option<String>,
        department_id: Option<String>,
    ) -> Self {
        self.branch_id = branch_id;
        self.department_id = department_id;
        self
    }

    /// Bind the other user ids of the same person (TS `iam.personUserIds`)
    /// for the recognition/disposal same-person gates.
    pub fn with_person_user_ids(mut self, person_user_ids: Vec<String>) -> Self {
        self.person_user_ids = person_user_ids;
        self
    }

    fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id || self.person_user_ids.iter().any(|id| id == user_id)
    }
}

fn text(row: &sqlx::postgres::PgRow, name: &str) -> String {
    row.try_get::<String, _>(name).unwrap_or_default()
}

fn opt_text(row: &sqlx::postgres::PgRow, name: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(name).unwrap_or(None)
}

fn int(row: &sqlx::postgres::PgRow, name: &str) -> i64 {
    row.try_get::<i64, _>(name).unwrap_or_default()
}

fn summary(row: &sqlx::postgres::PgRow) -> serde_json::Value {
    json!({
        "id": text(row, "id"),
        "assetNumber": text(row, "asset_number"),
        "name": text(row, "name"),
        "status": text(row, "status"),
        "version": int(row, "version"),
        "currency": text(row, "currency"),
        "costMinor": int(row, "cost_minor"),
        "bookValueMinor": int(row, "cost_minor") - int(row, "accumulated_depreciation_minor"),
    })
}

impl PgFinancialAssetsBackend {
    async fn detail(
        &self,
        asset_id: &str,
    ) -> Result<serde_json::Value, BusinessError> {
        let company = self.company_id.as_str();
        // Retained order: a missing asset is ASSET_NOT_FOUND before any
        // source-relationship check; a present asset without its account
        // is the owner-relationship conflict.
        let row = sqlx::query(ASSET_DETAIL_SQL)
            .bind(asset_id)
            .bind(company)
            .fetch_optional(self.pool.raw())
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(asset_not_found)?;
        if !row.try_get::<bool, _>("has_account").unwrap_or(false) {
            return Err(source_changed());
        }
        let invalid_row = sqlx::query(SOURCE_INVALID_SQL)
            .bind(asset_id)
            .bind(company)
            .fetch_one(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        if invalid_row.try_get::<bool, _>("invalid").unwrap_or(false) {
            return Err(source_changed());
        }
        if text(&row, "chart_id").is_empty() {
            return Err(chart_unavailable());
        }
        let status = text(&row, "status");
        let version = int(&row, "version");
        let draft = status == "draft";
        let activation = opt_text(&row, "activation_journal_id");
        let has_accounts = opt_text(&row, "depreciation_account_id").is_some()
            && opt_text(&row, "depreciation_expense_account_id").is_some();
        let disposal_rows = sqlx::query(DISPOSALS_SQL)
            .bind(asset_id)
            .bind(company)
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        let has_draft_disposal = disposal_rows
            .iter()
            .any(|item| text(item, "status") == "draft");
        let disposals: Vec<serde_json::Value> = disposal_rows
            .iter()
            .map(|item| {
                let is_draft = text(item, "status") == "draft"
                    && int(item, "asset_version") == version;
                json!({
                    "id": text(item, "id"),
                    "assetId": asset_id,
                    "status": text(item, "status"),
                    "version": int(item, "version"),
                    "assetVersion": int(item, "asset_version"),
                    "entryDate": text(item, "entry_date"),
                    "proceedsMinor": int(item, "proceeds_minor"),
                    "periodId": text(item, "period_id"),
                    "proceedsAccountId": opt_text(item, "proceeds_account_id"),
                    "evidenceRef": text(item, "evidence_ref"),
                    "createdBy": text(item, "created_by"),
                    "decidedBy": opt_text(item, "decided_by"),
                    "journalId": opt_text(item, "journal_id"),
                    "canPost": is_draft && self.can_approve && self.disposal_settled
                        && !self.same_person(&text(item, "created_by")),
                    "canCancel": is_draft && self.can_write && self.disposal_settled,
                })
            })
            .collect();
        let event_rows = sqlx::query(EVENTS_SQL)
            .bind(asset_id)
            .bind(company)
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        let events: Vec<serde_json::Value> = event_rows
            .iter()
            .map(|item| {
                json!({
                    "id": text(item, "id"),
                    "action": text(item, "event_type"),
                    "assetVersion": int(item, "asset_version"),
                    "createdAt": int(item, "created_at"),
                })
            })
            .collect();
        let depreciation_rows = sqlx::query(DEPRECIATIONS_SQL)
            .bind(asset_id)
            .bind(company)
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        let depreciations: Vec<serde_json::Value> = depreciation_rows
            .iter()
            .map(|item| {
                json!({
                    "id": text(item, "id"),
                    "month": text(item, "depreciation_month"),
                    "entryDate": text(item, "entry_date"),
                    "amountMinor": int(item, "amount_minor"),
                    "journalId": text(item, "journal_id"),
                })
            })
            .collect();
        let link_rows = if self.can_read_physical_register {
            sqlx::query(PHYSICAL_LINKS_SQL)
                .bind(company)
                .bind(asset_id)
                .bind(self.branch_id.as_deref())
                .bind(self.department_id.as_deref())
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?
        } else {
            Vec::new()
        };
        let physical_links: Vec<serde_json::Value> = link_rows
            .iter()
            .map(|item| {
                json!({
                    "id": text(item, "id"),
                    "code": text(item, "code"),
                    "name": text(item, "name"),
                    "status": text(item, "status"),
                    "version": int(item, "version"),
                })
            })
            .collect();
        let can_recognize = draft
            && activation.is_none()
            && has_accounts
            && self.can_approve
            && self.recognition_settled
            && self.independent
            && !self.same_person(&text(&row, "created_by"));
        Ok(json!({
            "asset": {
                "id": text(&row, "id"),
                "assetNumber": text(&row, "asset_number"),
                "name": text(&row, "name"),
                "status": status,
                "version": version,
                "currency": text(&row, "currency"),
                "costMinor": int(&row, "cost_minor"),
                "bookValueMinor": int(&row, "cost_minor") - int(&row, "accumulated_depreciation_minor"),
                "chartId": text(&row, "chart_id"),
                "accountId": text(&row, "account_id"),
                "depreciationAccountId": opt_text(&row, "depreciation_account_id"),
                "depreciationExpenseAccountId": opt_text(&row, "depreciation_expense_account_id"),
                "residualMinor": int(&row, "residual_minor"),
                "usefulLifeMonths": int(&row, "useful_life_months"),
                "inServiceDate": text(&row, "in_service_date"),
                "accumulatedDepreciationMinor": int(&row, "accumulated_depreciation_minor"),
                "activationJournalId": activation,
                "canEdit": draft && self.can_write && self.can_create,
                "canCancel": draft && self.can_write && self.recognition_settled,
                "canRecognize": can_recognize,
                "canPrepareDisposal": status == "in_service"
                    && opt_text(&row, "activation_journal_id").is_some()
                    && self.can_write && self.disposal_settled && !has_draft_disposal,
            },
            "disposals": disposals,
            "events": events,
            "depreciations": depreciations,
            "physicalLinks": physical_links,
        }))
    }
}

impl FinancialAssetsBackend for PgFinancialAssetsBackend {
    fn workspace<'a>(
        &'a self,
        _request: FinancialAssetsReadRequest<'a>,
        asset_id: Option<&'a str>,
    ) -> FinancialAssetsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let company = self.company_id.as_str();
            if let Some(reason) = self.workspace_reason {
                return Ok(json!({
                    "companyId": company, "available": false, "contextKey": serde_json::Value::Null,
                    "canCreate": false, "canReadPhysicalRegister": false, "canRegisterPhysical": false,
                    "assets": [], "detail": serde_json::Value::Null, "accounts": [], "periods": [],
                    "dimensions": [], "dimensionValues": [], "unavailableReason": reason,
                }));
            }
            // Retained detail reads replace the list with an empty one.
            let assets: Vec<serde_json::Value> = if asset_id.is_some() {
                Vec::new()
            } else {
                let rows = sqlx::query(ASSET_LIST_SQL)
                    .bind(company)
                    .fetch_all(self.pool.raw())
                    .await
                    .map_err(|_| unavailable())?;
                rows.iter().map(summary).collect()
            };
            let detail = match asset_id {
                Some(id) => Some(self.detail(id).await?),
                None => None,
            };
            let account_rows = sqlx::query(ACCOUNT_OPTIONS_SQL)
                .bind(company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let accounts: Vec<serde_json::Value> = account_rows
                .iter()
                .map(|item| {
                    json!({
                        "id": text(item, "id"), "chartId": text(item, "chart_id"),
                        "code": text(item, "code"), "name": text(item, "name"),
                        "category": text(item, "category"), "status": text(item, "status"),
                        "currency": opt_text(item, "currency"),
                    })
                })
                .collect();
            let period_rows = sqlx::query(PERIOD_OPTIONS_SQL)
                .bind(company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let periods: Vec<serde_json::Value> = period_rows
                .iter()
                .map(|item| {
                    json!({
                        "id": text(item, "id"), "name": text(item, "name"),
                        "startDate": text(item, "start_date"), "endDate": text(item, "end_date"),
                        "state": text(item, "state"),
                    })
                })
                .collect();
            let dimension_rows = sqlx::query(DIMENSIONS_SQL)
                .bind(company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let dimensions: Vec<serde_json::Value> = dimension_rows
                .iter()
                .map(|item| {
                    json!({
                        "id": text(item, "id"), "code": text(item, "code"),
                        "name": text(item, "name"),
                        "required": int(item, "required") != 0,
                    })
                })
                .collect();
            let value_rows = sqlx::query(DIMENSION_VALUES_SQL)
                .bind(company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let dimension_values: Vec<serde_json::Value> = value_rows
                .iter()
                .map(|item| {
                    json!({
                        "dimensionId": text(item, "dimension_id"), "code": text(item, "code"),
                        "name": text(item, "name"),
                    })
                })
                .collect();
            Ok(json!({
                "companyId": company, "available": true, "contextKey": self.context_key,
                "canCreate": self.can_create,
                "canReadPhysicalRegister": self.can_read_physical_register,
                "canRegisterPhysical": self.can_register_physical,
                "assets": assets, "detail": detail, "accounts": accounts, "periods": periods,
                "dimensions": dimensions, "dimensionValues": dimension_values,
                "unavailableReason": serde_json::Value::Null,
            }))
        })
    }

    fn prerequisites<'a>(
        &'a self,
        _request: FinancialAssetsReadRequest<'a>,
    ) -> FinancialAssetsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let company = self.company_id.as_str();
            if let Some(reason) = self.prerequisites_reason {
                return Ok(json!({
                    "companyId": company, "available": false, "contextKey": serde_json::Value::Null,
                    "canCreateChart": false, "canCreateAccount": false, "canCreatePeriod": false,
                    "canConfirmRate": false, "charts": [], "accounts": [], "periods": [], "rates": [],
                    "unavailableReason": reason,
                }));
            }
            let chart_rows = sqlx::query(PREREQ_CHARTS_SQL)
                .bind(company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let charts: Vec<serde_json::Value> = chart_rows
                .iter()
                .map(|item| {
                    json!({
                        "id": text(item, "id"), "name": text(item, "name"),
                        "baseCurrency": text(item, "base_currency"),
                    })
                })
                .collect();
            let account_rows = sqlx::query(PREREQ_ACCOUNTS_SQL)
                .bind(company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let accounts: Vec<serde_json::Value> = account_rows
                .iter()
                .map(|item| {
                    json!({
                        "id": text(item, "id"), "chartId": text(item, "chart_id"),
                        "code": text(item, "code"), "name": text(item, "name"),
                        "category": text(item, "category"), "currency": opt_text(item, "currency"),
                        "controlKind": text(item, "control_kind"),
                    })
                })
                .collect();
            let period_rows = sqlx::query(PREREQ_PERIODS_SQL)
                .bind(company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let periods: Vec<serde_json::Value> = period_rows
                .iter()
                .map(|item| {
                    json!({
                        "id": text(item, "id"), "name": text(item, "name"),
                        "startDate": text(item, "start_date"), "endDate": text(item, "end_date"),
                        "state": text(item, "state"), "version": int(item, "version"),
                    })
                })
                .collect();
            let rate_rows = sqlx::query(PREREQ_RATES_SQL)
                .bind(company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let rates: Vec<serde_json::Value> = rate_rows
                .iter()
                .map(|item| {
                    json!({
                        "id": text(item, "id"), "currency": text(item, "currency"),
                        "effectiveDate": text(item, "effective_date"),
                        "currencyPerUsd": strip_rate_trailing_zeros(&text(item, "currency_per_usd")),
                        "confirmedAt": int(item, "confirmed_at"),
                    })
                })
                .collect();
            // Retained availability depends on the authority/purchase
            // gates above, never on the money image being non-empty.
            Ok(json!({
                "companyId": company, "available": true,
                "contextKey": self.context_key,
                "canCreateChart": self.can_create_chart,
                "canCreateAccount": self.can_create_account,
                "canCreatePeriod": self.can_create_period,
                "canConfirmRate": self.can_confirm_rate,
                "charts": charts, "accounts": accounts, "periods": periods, "rates": rates,
                "unavailableReason": serde_json::Value::Null,
            }))
        })
    }
}

/// One registered Holding target. Host, path slug and Company must all match
/// the registered triple; no suffix or fallback match is made.
pub struct FinancialAssetsTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    pub backend: Arc<dyn FinancialAssetsBackend>,
}

impl FinancialAssetsTarget {
    /// Register one exact `(host, holding_slug, company)` triple. Router
    /// construction still rejects empty or duplicate registrations.
    pub fn new(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        company_id: impl Into<String>,
        backend: Arc<dyn FinancialAssetsBackend>,
    ) -> Self {
        Self {
            host: host.into(),
            holding_slug: holding_slug.into(),
            company_id: company_id.into(),
            backend,
        }
    }
}

struct FinancialAssetsState {
    targets: BTreeMap<(String, String), FinancialAssetsTarget>,
}

pub fn financial_assets_router(
    targets: Vec<FinancialAssetsTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if !domain::valid_host(&target.host)
            || !domain::valid_slug(&target.holding_slug)
            || target.company_id.is_empty()
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(invalid_request());
        }
    }
    if configured.is_empty() {
        return Err(invalid_request());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/assets/financial-assets",
            get(root),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/assets/financial-assets/{*path}",
            get(wildcard),
        )
        .with_state(Arc::new(FinancialAssetsState { targets: configured })))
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

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
        .transpose()
}

fn lookup<'a>(
    state: &'a FinancialAssetsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(&'a FinancialAssetsTarget, String), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| domain::valid_host(host))
        .ok_or_else(not_found)?
        .to_owned();
    let target = state
        .targets
        .get(&(host.clone(), slug.to_owned()))
        .ok_or_else(not_found)?;
    Ok((target, host))
}

async fn read_workspace(
    state: &FinancialAssetsState,
    slug: &str,
    headers: &HeaderMap,
    asset_id: Option<String>,
) -> Result<serde_json::Value, BusinessError> {
    let (target, host) = lookup(state, headers, slug)?;
    let request = FinancialAssetsReadRequest {
        host: &host,
        holding_slug: slug,
        company: &target.company_id,
        headers,
    };
    let workspace = target
        .backend
        .workspace(request, asset_id.as_deref())
        .await?;
    let prerequisites = target.backend.prerequisites(request).await?;
    Ok(json!({"data":{"workspace":workspace,"prerequisites":prerequisites}}))
}

async fn root(
    State(state): State<Arc<FinancialAssetsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    match read_workspace(&state, &slug, &headers, None).await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn wildcard(
    State(state): State<Arc<FinancialAssetsState>>,
    Path((slug, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let state = state.as_ref();
        match parse_subpath(&path).ok_or_else(choose_not_found)? {
            Subpath::Root => read_workspace(state, &slug, &headers, None).await,
            Subpath::Prerequisites => {
                let (target, host) = lookup(state, &headers, &slug)?;
                let request = FinancialAssetsReadRequest {
                    host: &host,
                    holding_slug: &slug,
                    company: &target.company_id,
                    headers: &headers,
                };
                let prerequisites = target.backend.prerequisites(request).await?;
                Ok(json!({"data":prerequisites}))
            }
            Subpath::Asset(id) => read_workspace(state, &slug, &headers, Some(id)).await,
        }
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_segment_parses_as_asset_detail() {
        assert_eq!(
            parse_subpath("unknown"),
            Some(Subpath::Asset("unknown".to_owned()))
        );
        assert_eq!(parse_subpath(""), Some(Subpath::Root));
        assert_eq!(
            parse_subpath("prerequisites"),
            Some(Subpath::Prerequisites)
        );
        assert_eq!(parse_subpath("charts"), None);
        assert_eq!(parse_subpath("asset-1/edit"), None);
    }

    #[test]
    fn disposal_sql_binds_record_evidence_columns() {
        for column in ["period_id", "proceeds_account_id", "evidence_ref", "decided_by"] {
            assert!(DISPOSALS_SQL.contains(column), "column: {column}");
        }
        assert!(DISPOSALS_SQL.contains("asset_id=$1 AND company_id=$2"));
        assert!(DISPOSALS_SQL.contains("ORDER BY created_at,id"));
    }

    #[test]
    fn missing_asset_error_is_not_found() {
        let error = asset_not_found();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ASSET_NOT_FOUND");
        assert_eq!(error.message, "Asset not found.");
        assert_eq!(status(error.kind), StatusCode::NOT_FOUND);
    }
}
