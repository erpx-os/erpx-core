use crate::business_http::BusinessScopeSlugs;
use crate::records_command::SuggestionOperation;
use crate::records_request_ai::{QueueRequestAiInput, RequestAiService};

#[path = "records_read.rs"]
pub mod records_read;

#[path = "records_preview.rs"]
pub mod records_preview;

use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    control_read_plan::{
        QueuedPermissionAuthority, QueuedWorkAuthority, queued_assignment_version,
        require_queued_permission_authority_pre_version,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    queued_iam_authority::{
        CapturedIamAuthority, QueuedIamAuthority, require_queued_iam_authority,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_records_server::public::record_context::{
    PgRecordContext, RecordContextActor, RecordContextGuard, RecordRow, record_context,
};
use erpx_records_server::public::record_context_http::{
    RecordsContextHttpBackend, RecordsContextHttpCommand, RecordsContextHttpFuture,
    RecordsContextHttpRequest, RecordsContextHttpResponse,
};
use erpx_records_server::public::record_details::{RecordDetailsQuery, record_details};
use erpx_records_server::public::record_details_http::{
    RecordsDetailsHttpBackend, RecordsDetailsHttpCommand, RecordsDetailsHttpFuture,
    RecordsDetailsHttpRequest, RecordsDetailsHttpResponse,
};
use erpx_records_server::public::record_registry::{
    PgRecordRegistry, RecordRegistryGuard, RecordView, RegistryQuery, record_registry_list,
    record_registry_page,
};
use erpx_records_server::public::record_registry_http::{
    RecordsRegistryHttpBackend, RecordsRegistryHttpCommand,
    RecordsRegistryHttpFuture, RecordsRegistryHttpRequest, RecordsRegistryHttpResponse,
};
#[cfg(feature = "private-field-api")]
use erpx_records_server::public::record_registry_http::{RecordPointActor, RecordPointGatePort};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_field_service_server::public::record_purchases::{
    PgFieldRecordPurchases, is_native_module, native_unit_required, record_probe_unavailable,
    require_service_workspace_record_read,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis,
};
use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchases::{CapabilityPurpose, PackageEnforcementMode, current_package_catalogue},
};
use serde_json::Value;
use sqlx::{PgConnection, Row};
#[cfg(feature = "private-field-api")]
use std::collections::BTreeMap;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RECORDS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn module_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RECORDS_MODULE_FORBIDDEN",
        "Change to a role with access to this module.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_UNAVAILABLE",
        "The Records workspace is unavailable.",
    )
}

/// TS threw 500 `NATIVE_LEGAL_READ_PLAN_INVALID` for unmatched
/// scheduled shapes and planner rejections. No 500 FailureKind exists
/// (calendar precedent), so the code/message ride on Unavailable 503.
fn legal_plan_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_LEGAL_READ_PLAN_INVALID",
        "The native Legal read plan was invalid.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// One queued-authority step outcome for a point gate: `Some(Deny)`
/// is the owner's authoritative refusal, `Err` is probe failure.
fn queued_step(
    result: Result<(), PgTransactionError<BusinessError>>,
) -> Result<Option<PointGate>, BusinessError> {
    match result {
        Ok(()) => Ok(None),
        Err(PgTransactionError::Business(error)) => Ok(Some(PointGate::Deny(error))),
        Err(PgTransactionError::Persistence(_)) => Err(record_probe_unavailable()),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RecordsSources;

impl HoldingWorkSourcePreparation for RecordsSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct RecordsConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl RecordsConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }

    pub fn holding_id(&self) -> &HoldingId {
        &self.holding
    }
}

const MODULE_REGISTRY_JSON: &str = include_str!("../../catalogue/src/module-registry.json");

/// Known-module check against the platform catalogue registry — the Rust
/// counterpart of TS `findModule` (`platform-catalogue/module-registry`).
/// TS `assertModule` rejects unknown modules with 404 before any
/// permission or module-access check; the guards below mirror that order.
pub(crate) fn known_module(module_id: &str) -> bool {
    static IDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        serde_json::from_str::<Value>(MODULE_REGISTRY_JSON)
            .ok()
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|module| module.get("id").and_then(Value::as_str).map(ToOwned::to_owned))
            .collect()
    })
    .iter()
    .any(|id| id == module_id)
}

/// Field-service point-read gate (NV014 A21): the native module always
/// fails closed with the retained 503 (no unit exists in this guard
/// context); any other module runs the owner workspace probe once.
/// Without a pool (read paths that cannot supply one yet, e.g.
/// collaboration record resolution) only the native branch is decidable
/// and the probe is skipped — the pre-1b behavior, documented at the
/// construction site.
async fn field_record_gate(
    pool: &Option<DatabasePool>,
    module_id: &str,
    id: &str,
) -> Result<(), BusinessError> {
    if is_native_module(module_id) {
        return Err(native_unit_required());
    }
    let Some(pool) = pool else {
        return Ok(());
    };
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let mut repository = PgFieldRecordPurchases::new(&mut connection);
    require_service_workspace_record_read(&mut repository, module_id, id).await
}

pub(crate) fn package_mode(key: &str) -> Result<PackageEnforcementMode, BusinessError> {
    let raw = std::env::var(key).unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

pub(crate) fn finance_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    package_mode("ERPX_FINANCE_PACKAGE_ENFORCEMENT")
}

/// Company-level `finance.accounting` history decision shared by search
/// and the records point/registry guards (NV014 A0 / NV015).
pub(crate) struct FinanceHistoryOutcome {
    pub allowed: bool,
    pub code: Option<&'static str>,
}

pub(crate) async fn finance_accounting_history(
    connection: &mut PgConnection,
    company: &CompanyId,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<FinanceHistoryOutcome, PgTransactionError<BusinessError>> {
    capability_history(connection, company, "finance.accounting", mode, now).await
}

/// Company-level capability `history` decision on an open connection,
/// shared by the finance guard and search-time owner gates.
pub(crate) async fn capability_history(
    connection: &mut PgConnection,
    company: &CompanyId,
    capability: &str,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<FinanceHistoryOutcome, PgTransactionError<BusinessError>> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(FinanceHistoryOutcome {
            allowed: true,
            code: None,
        });
    }
    let catalogue = current_package_catalogue()?;
    let check = PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue)
        .check(capability, CapabilityPurpose::History, mode, now)
        .await?;
    if mode == PackageEnforcementMode::Shadow {
        eprintln!(
            "{}",
            serde_json::json!({
                "event": "commercial.purchase.shadow",
                "phase": "read",
                "companyId": company.as_str(),
                "capability": capability,
                "purpose": "history",
                "code": check.decision.as_ref().map(|decision| decision.code),
                "purchaseRevision": check.revision,
            }),
        );
    }
    Ok(FinanceHistoryOutcome {
        allowed: check.allowed_by_mode,
        code: check
            .decision
            .as_ref()
            .map(|decision| decision.code.as_code()),
    })
}

fn finance_access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_ACCESS_CHANGED",
        "Choose a current Finance assignment.",
    )
}

/// Runs the shared `finance.accounting` history probe when the guard
/// carries a pool and clock. Returns the denial code when purchase is
/// denied; `None` admits (disabled mode, allowed, or probe-less guard —
/// the field-gate precedent for sites without a pool handle).
async fn finance_purchase_denial(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
) -> Result<Option<&'static str>, BusinessError> {
    if module_id != "finance" {
        return Ok(None);
    }
    let mode = finance_enforcement_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(None);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let outcome = finance_accounting_history(&mut connection, &company, mode, clock.now())
        .await
        .map_err(|_| record_probe_unavailable())?;
    Ok(if outcome.allowed {
        None
    } else {
        Some(outcome.code.unwrap_or("PACKAGE_REQUIRED"))
    })
}

/// Finance point-read gate (NV014 A0 / NV015 / F1): mirrors TS
/// `requireFinanceWorkspaceHistory` → `requireFinancePurchasedRead`
/// in TS order — disabled admits; enforced `finance.accounting`
/// history denial fails closed with the decision code; then the
/// `finance.read` permission and the assignment lock-row currency
/// probe (403 `FINANCE_ACCESS_CHANGED`). The TS native-effects
/// recheck stays with the repository's current-authority recheck.
async fn finance_record_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
) -> Result<(), BusinessError> {
    use erpx_finance_server::public::native_finance_lock_sql as finance_lock;
    if module_id != "finance" {
        return Ok(());
    }
    let mode = finance_enforcement_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    if let Some(code) = finance_purchase_denial(pool, clock, actor, module_id).await? {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            code,
            "This package does not permit the requested work.",
        ));
    }
    if !actor
        .permissions
        .iter()
        .any(|permission| permission == "finance.read")
    {
        return Err(finance_access_changed());
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(());
    };
    let statement = finance_lock::lock_statement(finance_lock::FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS)
        .ok_or_else(record_probe_unavailable)?;
    let sql = renumber(statement.sql);
    let now = clock.now().get();
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let current = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.company_id.as_str())
        .bind(now)
        .bind(now)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if current {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "FINANCE_ACCESS_CHANGED",
            "Choose a current Finance assignment.",
        ))
    }
}

/// `?` → `$n` placeholder renumbering for standalone kind execution on a
/// `PgConnection` (attachment_dispatcher_ports precedent).
fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Point-gate outcome: `Admit` passes, `Deny` carries the owner error
/// (404/403 — hidden by `target_visible`/`row_visible`, propagated by
/// `authorize_source`), `Err` is a 503-class probe failure that always
/// propagates (NV028 slice-1c-0 mapping).
enum PointGate {
    Admit,
    Deny(BusinessError),
}

/// Talent point-read gate (NV014 A18 / NV028 slice-1c-1): mirrors TS
/// `requireTalentWorkspaceRecordRead` — talent module + talent-package
/// mode not disabled; actual-source probe miss admits; scoped read miss
/// denies 404 `TALENT_SOURCE_NOT_FOUND`; then the source capability's
/// `history` purchase. Probe-less guards admit (field precedent).
async fn talent_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_records_server::public::talent_record_scope::{
        TalentRecordScopeActor, talent_workspace_record_read_sql, talent_workspace_record_source_sql,
    };
    if module_id != "talent" {
        return Ok(PointGate::Admit);
    }
    let mode = package_mode("ERPX_TALENT_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let probe_sql = renumber(&talent_workspace_record_source_sql());
    let row = sqlx::query(sqlx::AssertSqlSafe(probe_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let Some(row) = row else {
        return Ok(PointGate::Admit);
    };
    let capability: String = row
        .try_get("capability")
        .map_err(|_| record_probe_unavailable())?;
    let permitted = actor.modules.iter().any(|value| value == "talent")
        && actor
            .permissions
            .iter()
            .any(|permission| permission == "records.read")
        && actor
            .permissions
            .iter()
            .any(|permission| permission == "records.review");
    let scope_actor = TalentRecordScopeActor {
        company_id: Some(actor.company_id.as_str()),
        branch_id: actor.branch_id.as_deref(),
        department_id: actor.department_id.as_deref(),
        assignment_id: actor.assignment_id.as_str(),
        user_id: actor.user_id.as_str(),
        role: actor.role.as_str(),
    };
    let read_sql = renumber(&talent_workspace_record_read_sql(&scope_actor, permitted));
    let allowed = sqlx::query(sqlx::AssertSqlSafe(read_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "TALENT_SOURCE_NOT_FOUND",
            "The actual Recruitment source is unavailable in this workspace.",
        )));
    }
    let outcome = capability_history(&mut connection, &company, &capability, mode, clock.now())
        .await
        .map_err(|_| record_probe_unavailable())?;
    if outcome.allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            outcome.code.unwrap_or("PACKAGE_REQUIRED"),
            "This package does not permit the requested work.",
        )))
    }
}

/// Projects point-read gate (NV014 A8 / NV028 slice-1c-2): mirrors TS
/// `requireProjectWorkspaceRecordRead` — projects mode disabled admits;
/// module `projects` without `projects.wbs` history denies 403
/// `PACKAGE_REQUIRED`; native-source identity miss admits; shadow
/// observes and admits; visibility miss denies 403
/// `PROJECT_SOURCE_FORBIDDEN`. Probe-less guards admit.
async fn projects_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_projects_server::public::native_read_sql as projects_read;
    let mode = package_mode("ERPX_PROJECTS_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    if module_id == "projects" {
        let outcome =
            capability_history(&mut connection, &company, "projects.wbs", mode, clock.now())
                .await
                .map_err(|_| record_probe_unavailable())?;
        if !outcome.allowed {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "Projects history is unavailable.",
            )));
        }
    }
    let identity = projects_read::read_statement(projects_read::RD_NATIVE_SOURCE_IDENTITY)
        .ok_or_else(record_probe_unavailable)?;
    let identity_sql = renumber(identity.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(identity_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !exists {
        return Ok(PointGate::Admit);
    }
    if mode == PackageEnforcementMode::Shadow {
        let _ = capability_history(&mut connection, &company, "projects.wbs", mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
        return Ok(PointGate::Admit);
    }
    let visibility = projects_read::read_statement(projects_read::RD_RECORD_SOURCE_VISIBILITY)
        .ok_or_else(record_probe_unavailable)?;
    let visibility_sql = renumber(visibility.sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(visibility_sql.as_str()))
        .bind(actor.user_id.as_str())
        .bind(actor.assignment_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let allowed: bool = row
        .map(|row| row.try_get(0))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "PROJECT_SOURCE_FORBIDDEN",
            "This Project source is unavailable in the current assignment.",
        )))
    }
}

/// Procurement point-read gate (NV014 A7 / NV028 slice-1c-3): mirrors TS
/// `requireProcurementWorkspaceRecordRead` — non-procurement module or
/// commerce-disabled admits; both exists probes miss admits; scoped
/// probe (purchased=false; denied kind without the per-source
/// permission) miss denies 404 `SUPPLIER_BILL_NOT_FOUND`/`RFQ_NOT_FOUND`;
/// then `supply.purchasing` history. Probe-less guards admit.
async fn procurement_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_procurement_server::public::native_procurement_read as procurement_read;
    if module_id != "procurement" {
        return Ok(PointGate::Admit);
    }
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let bill = {
        let statement = procurement_read::read_statement(
            procurement_read::RD_RECORD_BILL_MATCH_EXISTS,
        )
        .ok_or_else(record_probe_unavailable)?;
        let sql = renumber(statement.sql);
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some()
    };
    let rfq = if bill {
        false
    } else {
        let statement = procurement_read::read_statement(
            procurement_read::RD_RECORD_RFQ_EXISTS,
        )
        .ok_or_else(record_probe_unavailable)?;
        let sql = renumber(statement.sql);
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some()
    };
    if !bill && !rfq {
        return Ok(PointGate::Admit);
    }
    let permission = if bill { "finance.read" } else { "commerce.read" };
    let permitted = actor
        .permissions
        .iter()
        .any(|value| value == permission);
    let kind = match (bill, permitted) {
        (true, true) => procurement_read::RD_RECORD_BILL_SCOPED,
        (true, false) => procurement_read::RD_RECORD_BILL_DENIED,
        (false, true) => procurement_read::RD_RECORD_RFQ_SCOPED,
        (false, false) => procurement_read::RD_RECORD_RFQ_DENIED,
    };
    let statement =
        procurement_read::read_statement(kind).ok_or_else(record_probe_unavailable)?;
    let sql = renumber(statement.sql);
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str())).bind(id);
    if permitted {
        query = query
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.assignment_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.role.as_str());
    }
    let allowed = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            if bill {
                "SUPPLIER_BILL_NOT_FOUND"
            } else {
                "RFQ_NOT_FOUND"
            },
            "The actual Procurement source was not found in this workspace.",
        )));
    }
    let outcome =
        capability_history(&mut connection, &company, "supply.purchasing", mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
    if outcome.allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            outcome.code.unwrap_or("PACKAGE_REQUIRED"),
            "This package does not permit the requested work.",
        )))
    }
}

/// Learning point-read gate (NV014 A10 / NV028 slice-1c-5): mirrors TS
/// `requireLearningWorkspaceRecordRead` — learning-package disabled
/// admits; module `learning` without `learn.assignments` history
/// denies 403 `PACKAGE_REQUIRED`; native-source identity miss admits;
/// shadow observes and admits; otherwise the scheduled-render kind
/// (dev/prod fixed, or eng template with the segment spliced) scoped
/// read miss denies 403 `LEARNING_SOURCE_FORBIDDEN`. Probe-less guards
/// admit.
async fn learning_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_learning_server::public::native_plan_sql as learning_read;
    let mode = package_mode("ERPX_LEARNING_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    if module_id == "learning" {
        let outcome =
            capability_history(&mut connection, &company, "learn.assignments", mode, clock.now())
                .await
                .map_err(|_| record_probe_unavailable())?;
        if !outcome.allowed {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "Learning history is unavailable.",
            )));
        }
    }
    let identity =
        learning_read::read_statement(learning_read::LEARNING_RD_NATIVE_SOURCE_IDENTITY)
            .ok_or_else(record_probe_unavailable)?;
    let identity_sql = renumber(identity);
    let exists = sqlx::query(sqlx::AssertSqlSafe(identity_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !exists {
        return Ok(PointGate::Admit);
    }
    if mode == PackageEnforcementMode::Shadow {
        let _ =
            capability_history(&mut connection, &company, "learn.assignments", mode, clock.now())
                .await
                .map_err(|_| record_probe_unavailable())?;
        return Ok(PointGate::Admit);
    }
    let permitted = actor.modules.iter().any(|value| value == "learning")
        && actor
            .permissions
            .iter()
            .any(|permission| permission == "records.read");
    let scheduled = erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
        "learning_source.company_id",
        "learning",
    );
    let forbidden = || {
        PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "LEARNING_SOURCE_FORBIDDEN",
            "This Learning source is unavailable in the current assignment.",
        ))
    };
    let (kind, eng) = if scheduled == "TRUE" {
        (
            if permitted {
                learning_read::LEARNING_RD_RECORD_READ_DEV_PERMITTED
            } else {
                learning_read::LEARNING_RD_RECORD_READ_DEV_DENIED
            },
            false,
        )
    } else if scheduled == "FALSE" {
        (
            if permitted {
                learning_read::LEARNING_RD_RECORD_READ_PROD_PERMITTED
            } else {
                learning_read::LEARNING_RD_RECORD_READ_PROD_DENIED
            },
            false,
        )
    } else if scheduled.starts_with("(SELECT (FALSE OR (") {
        (
            if permitted {
                learning_read::LEARNING_RD_RECORD_READ_SCHEDULED_ENG_PERMITTED
            } else {
                learning_read::LEARNING_RD_RECORD_READ_SCHEDULED_ENG_DENIED
            },
            true,
        )
    } else {
        return Ok(forbidden());
    };
    let statement = learning_read::read_statement(kind).ok_or_else(record_probe_unavailable)?;
    let spliced = if eng {
        statement.replace("__LEARNING_SCHEDULED__", &scheduled)
    } else {
        statement.to_owned()
    };
    let sql = renumber(&spliced);
    let allowed = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(forbidden())
    }
}

/// Commerce point-read gate (NV014 A1 / NV028 slice-1c-6): mirrors TS
/// `requireCommerceWorkspaceRecordRead` → `requireCommerceOrderRead` —
/// module outside `sales`/`procurement` or commerce-disabled admits;
/// workspace-order exists probe miss admits; otherwise the purchase
/// source row must be unique (409 `COMMERCE_SOURCE_AMBIGUOUS`), in
/// company/branch/department scope (404 `ORDER_NOT_FOUND`), pass the
/// kind capability's `history` purchase, and pass the
/// `commerce_rd_purchase_scope_allowed` identity gate (403
/// `COMMERCE_ACCESS_CHANGED`). Probe-less guards admit.
async fn commerce_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_commerce_server::public::native_commerce_read_sql as commerce_read;
    if module_id != "sales" && module_id != "procurement" {
        return Ok(PointGate::Admit);
    }
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let exists_statement =
        commerce_read::read_statement(commerce_read::RD_WORKSPACE_ORDER_EXISTS)
            .ok_or_else(record_probe_unavailable)?;
    let exists_sql = renumber(exists_statement.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(exists_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !exists {
        return Ok(PointGate::Admit);
    }
    let source_statement =
        commerce_read::read_statement(commerce_read::RD_PURCHASE_SOURCE_ORDER)
            .ok_or_else(record_probe_unavailable)?;
    let source_sql = renumber(source_statement.sql);
    let rows = sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
        .bind(id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    if rows.len() > 1 {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Conflict,
            "COMMERCE_SOURCE_AMBIGUOUS",
            "Reconcile this invoice's actual Commerce sources.",
        )));
    }
    let Some(row) = rows.into_iter().next() else {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "ORDER_NOT_FOUND",
            "Order not found.",
        )));
    };
    let row_company: String = row
        .try_get("company_id")
        .map_err(|_| record_probe_unavailable())?;
    let row_branch: Option<String> = row
        .try_get("branch_id")
        .map_err(|_| record_probe_unavailable())?;
    let row_department: Option<String> = row
        .try_get("department_id")
        .map_err(|_| record_probe_unavailable())?;
    let row_kind: String = row
        .try_get("kind")
        .map_err(|_| record_probe_unavailable())?;
    if row_company != actor.company_id
        || (actor.branch_id.is_some() && row_branch != actor.branch_id)
        || (actor.department_id.is_some() && row_department != actor.department_id)
    {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "ORDER_NOT_FOUND",
            "Order not found in this workspace.",
        )));
    }
    let capability = match row_kind.as_str() {
        "quote" => "sales.quotes",
        "sales" => "sales.orders",
        _ => "supply.purchasing",
    };
    let outcome = capability_history(&mut connection, &company, capability, mode, clock.now())
        .await
        .map_err(|_| record_probe_unavailable())?;
    if !outcome.allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            outcome.code.unwrap_or("PACKAGE_REQUIRED"),
            "This package does not permit the requested work.",
        )));
    }
    let scope_statement =
        commerce_read::read_statement(commerce_read::RD_PURCHASE_SCOPE_ALLOWED)
            .ok_or_else(record_probe_unavailable)?;
    let scope_sql = renumber(scope_statement.sql);
    let allowed = sqlx::query(sqlx::AssertSqlSafe(scope_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind("commerce.read")
        .bind(row_company.as_str())
        .bind(row_branch.as_deref())
        .bind(row_department.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "COMMERCE_ACCESS_CHANGED",
            "Choose a current authorized Commerce work role.",
        )))
    }
}

/// Assets point-read gate (NV014 A11 / NV028 slice-1c-4): mirrors TS
/// `requireAssetWorkspaceRecordRead` — assets-package disabled or a
/// module outside `assets`/`maintenance` admits; per matching source
/// definition (asset / maintenance work / preventive plan) an exists
/// hit with an open-predicate denial (`records.read` or the definition
/// module missing) or a scoped record-read miss denies 404
/// `ASSETS_SOURCE_NOT_FOUND`; then the definition capability's
/// `history` purchase. Probe-less guards admit.
async fn assets_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_assets_server::public::native_read as assets_read;
    if module_id != "assets" && module_id != "maintenance" {
        return Ok(PointGate::Admit);
    }
    let mode = package_mode("ERPX_ASSETS_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let not_found = || {
        PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "ASSETS_SOURCE_NOT_FOUND",
            "The actual Assets or Maintenance source is unavailable in this workspace.",
        ))
    };
    let definitions: [(&str, &str, &str, &str); 3] = [
        (
            "assets",
            assets_read::RD_ASSET_EXISTS,
            assets_read::RD_RECORD_ASSET_SOURCE,
            "assets.register",
        ),
        (
            "maintenance",
            assets_read::RD_WORK_EXISTS,
            assets_read::RD_RECORD_WORK_SOURCE,
            "assets.maintenance",
        ),
        (
            "maintenance",
            assets_read::RD_PLAN_EXISTS,
            assets_read::RD_RECORD_PLAN_SOURCE,
            "assets.preventive",
        ),
    ];
    for (def_module, exists_kind, record_kind, capability) in definitions {
        if def_module != module_id {
            continue;
        }
        let exists_plan =
            assets_read::plan(exists_kind).ok_or_else(record_probe_unavailable)?;
        let exists_sql = renumber(exists_plan.sql);
        let exists = sqlx::query(sqlx::AssertSqlSafe(exists_sql.as_str()))
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        if !exists {
            continue;
        }
        let denied = !actor
            .permissions
            .iter()
            .any(|permission| permission == "records.read")
            || !actor.modules.iter().any(|value| value == def_module);
        if denied {
            return Ok(not_found());
        }
        let record_plan =
            assets_read::plan(record_kind).ok_or_else(record_probe_unavailable)?;
        let record_sql = renumber(record_plan.sql);
        let visible = sqlx::query(sqlx::AssertSqlSafe(record_sql.as_str()))
            .bind(id)
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.assignment_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.role.as_str())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        if !visible {
            return Ok(not_found());
        }
        let outcome = capability_history(&mut connection, &company, capability, mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
        if !outcome.allowed {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                outcome.code.unwrap_or("PACKAGE_REQUIRED"),
                "This package does not permit the requested work.",
            )));
        }
    }
    Ok(PointGate::Admit)
}

/// Followup point-read gate (NV014 A14 / NV028 slice-1c-8): mirrors TS
/// `requireFollowupWorkspaceRecordRead` (Sales owner) — commerce
/// disabled or a followup-guard miss admits; otherwise the scoped
/// source read (404 `CUSTOMER_FOLLOWUP_SOURCE_NOT_FOUND`), the
/// `commerce.read` authority probe (403 `FOLLOWUP_ACCESS_CHANGED`),
/// and the source-kind capability's `history` purchase (403
/// `PACKAGE_REQUIRED`). Probe-less guards admit.
async fn followup_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_sales_server::public::native_sales_read_sql as sales_read;
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let guard = sales_read::read_statement(sales_read::RD_FOLLOWUP_GUARD)
        .ok_or_else(record_probe_unavailable)?;
    let guard_sql = renumber(guard.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(guard_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !exists {
        return Ok(PointGate::Admit);
    }
    let source = sales_read::read_statement(sales_read::RD_FOLLOWUP_SOURCE_FOLLOWUP)
        .ok_or_else(record_probe_unavailable)?;
    let source_sql = renumber(source.sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let Some(row) = row else {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "CUSTOMER_FOLLOWUP_SOURCE_NOT_FOUND",
            "The actual customer quotation or Sales source is unavailable in this workspace.",
        )));
    };
    let row_branch: String = row
        .try_get("branch_id")
        .map_err(|_| record_probe_unavailable())?;
    let row_department: Option<String> = row
        .try_get("department_id")
        .map_err(|_| record_probe_unavailable())?;
    let order_kind: String = row
        .try_get("order_kind")
        .map_err(|_| record_probe_unavailable())?;
    if !actor
        .permissions
        .iter()
        .any(|permission| permission == "commerce.read")
    {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "FOLLOWUP_ACCESS_CHANGED",
            "Choose a current authorized Sales role.",
        )));
    }
    let authority_statement =
        sales_read::read_statement(sales_read::RD_FOLLOWUP_AUTHORITY)
            .ok_or_else(record_probe_unavailable)?;
    let authority_sql = renumber(authority_statement.sql);
    let allowed = sqlx::query(sqlx::AssertSqlSafe(authority_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.company_id.as_str())
        .bind(row_branch.as_str())
        .bind(row_department.as_deref().or(actor.department_id.as_deref()))
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "FOLLOWUP_ACCESS_CHANGED",
            "The original customer follow-up assignment is no longer current.",
        )));
    }
    let capability = if order_kind == "quote" {
        "sales.quotes"
    } else {
        "sales.orders"
    };
    let outcome = capability_history(&mut connection, &company, capability, mode, clock.now())
        .await
        .map_err(|_| record_probe_unavailable())?;
    if outcome.allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "The actual quotation or Sales package history is required.",
        )))
    }
}

/// Marketing point-read gate (NV014 A13 / NV028 slice-1c-7): mirrors TS
/// `requireMarketingWorkspaceRecordRead` — commerce-disabled admits;
/// record-point hit runs the current-authority chain (marketing
/// module 403 `MODULE_FORBIDDEN`, `records.read` + assignment +
/// module-member probes 403 `MARKETING_ACCESS_CHANGED`), the scoped
/// purchase source (404 `MARKETING_SOURCE_NOT_FOUND`), and the
/// `sales.marketing` history purchase (403 `PACKAGE_REQUIRED`);
/// record-point miss with a source-exists hit denies the same 404.
/// Probe-less guards admit.
async fn marketing_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_marketing_server::public::native_read as marketing_read;
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let not_found = || {
        PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "MARKETING_SOURCE_NOT_FOUND",
            "The original Marketing source is unavailable in this workspace.",
        ))
    };
    let point_sql = renumber(marketing_read::RECORD_POINT_READ.sql);
    let point_row = sqlx::query(sqlx::AssertSqlSafe(point_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let Some(point_row) = point_row else {
        let exists_sql = renumber(marketing_read::SOURCE_EXISTS_READ.sql);
        let exists = sqlx::query(sqlx::AssertSqlSafe(exists_sql.as_str()))
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        return Ok(if exists {
            not_found()
        } else {
            PointGate::Admit
        });
    };
    let kind: String = point_row
        .try_get("kind")
        .map_err(|_| record_probe_unavailable())?;
    if !actor.modules.iter().any(|value| value == "marketing") {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "MODULE_FORBIDDEN",
            "Your current role cannot access Marketing.",
        )));
    }
    if !actor
        .permissions
        .iter()
        .any(|permission| permission == "records.read")
    {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "MARKETING_ACCESS_CHANGED",
            "Choose a current Marketing work role.",
        )));
    }
    let scope_sql = renumber(marketing_read::SCOPE_RECORDS_READ_READ.sql);
    let scope_allowed = sqlx::query(sqlx::AssertSqlSafe(scope_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !scope_allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "MARKETING_ACCESS_CHANGED",
            "The original Marketing assignment is no longer current.",
        )));
    }
    let member_sql = renumber(marketing_read::MODULE_MEMBER_ALLOWED_READ.sql);
    let member_allowed = sqlx::query(sqlx::AssertSqlSafe(member_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !member_allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "MARKETING_ACCESS_CHANGED",
            "The original Marketing module is no longer selected.",
        )));
    }
    let source_plan = match kind.as_str() {
        "asset" => &marketing_read::PURCHASE_SOURCE_ASSET_READ,
        "candidate" => &marketing_read::PURCHASE_SOURCE_CANDIDATE_READ,
        "campaign" => &marketing_read::PURCHASE_SOURCE_CAMPAIGN_READ,
        "campaign-cost" => &marketing_read::PURCHASE_SOURCE_CAMPAIGN_COST_READ,
        _ => return Err(record_probe_unavailable()),
    };
    let source_sql = renumber(source_plan.sql);
    let visible = sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !visible {
        return Ok(not_found());
    }
    let outcome = capability_history(&mut connection, &company, "sales.marketing", mode, clock.now())
        .await
        .map_err(|_| record_probe_unavailable())?;
    if outcome.allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "The Marketing addon or retained history is required.",
        )))
    }
}

/// Manufacturing point-read gate (NV014 A19 / NV028 slice-1c-9):
/// mirrors TS `requireManufacturingWorkspaceRecordRead` — manufacturing
/// disabled admits; purchase-workspace-record hit runs the
/// current-authority chain (row module membership, `records.read`
/// assignment guard, production-module-current; 403
/// `MANUFACTURING_ACCESS_CHANGED`), takes the source witness
/// best-effort for the advanced-MRP scope, and requires every
/// base/advanced capability's `history` (403 `PACKAGE_REQUIRED`);
/// workspace miss with a production-probe hit denies 404
/// `PRODUCTION_SOURCE_NOT_FOUND`. Probe-less guards admit.
const MANUFACTURING_WORKSPACE_RECORD_SQL: &str = "SELECT kind,module_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) production_record WHERE id=? AND company_id=?";
const MANUFACTURING_PRODUCTION_PROBE_SQL: &str = "SELECT 1 FROM (SELECT id FROM manufacturing_specifications UNION ALL SELECT id FROM manufacturing_orders UNION ALL SELECT id FROM planning_scenarios UNION ALL SELECT id FROM planning_recommendations) native_production WHERE id=?";

async fn manufacturing_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_manufacturing_server::public::native_command as manufacturing_read;
    let mode = package_mode("ERPX_MANUFACTURING_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let not_found = || {
        PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "PRODUCTION_SOURCE_NOT_FOUND",
            "The original production source is unavailable in this workspace.",
        ))
    };
    let workspace_sql = renumber(MANUFACTURING_WORKSPACE_RECORD_SQL);
    let row = sqlx::query(sqlx::AssertSqlSafe(workspace_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let Some(row) = row else {
        let probe_sql = renumber(MANUFACTURING_PRODUCTION_PROBE_SQL);
        let exists = sqlx::query(sqlx::AssertSqlSafe(probe_sql.as_str()))
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        return Ok(if exists {
            not_found()
        } else {
            PointGate::Admit
        });
    };
    let kind: String = row
        .try_get("kind")
        .map_err(|_| record_probe_unavailable())?;
    let row_module: String = row
        .try_get("module_id")
        .map_err(|_| record_probe_unavailable())?;
    let choose_assignment = || {
        PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "MANUFACTURING_ACCESS_CHANGED",
            "Choose a current original production assignment.",
        ))
    };
    if !actor.modules.iter().any(|value| value == &row_module) {
        return Ok(choose_assignment());
    }
    if !actor
        .permissions
        .iter()
        .any(|permission| permission == "records.read")
    {
        return Ok(choose_assignment());
    }
    let assignment_plan =
        manufacturing_read::plan(manufacturing_read::RD_PURCHASE_ASSIGNMENT_READ)
            .ok_or_else(record_probe_unavailable)?;
    let assignment_sql = renumber(assignment_plan.sql);
    let assignment_allowed = sqlx::query(sqlx::AssertSqlSafe(assignment_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !assignment_allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "MANUFACTURING_ACCESS_CHANGED",
            "The original production assignment is no longer current.",
        )));
    }
    let module_plan =
        manufacturing_read::plan(manufacturing_read::RD_PRODUCTION_MODULE_CURRENT)
            .ok_or_else(record_probe_unavailable)?;
    let module_sql = renumber(module_plan.sql);
    let module_allowed = sqlx::query(sqlx::AssertSqlSafe(module_sql.as_str()))
        .bind(row_module.as_str())
        .bind(actor.assignment_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !module_allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "MANUFACTURING_ACCESS_CHANGED",
            "The current assignment no longer selects the original production module.",
        )));
    }
    let source_kind = match kind.as_str() {
        "specification" => manufacturing_read::RD_PURCHASE_SOURCE_SPECIFICATION,
        "scenario" => manufacturing_read::RD_PURCHASE_SOURCE_SCENARIO,
        "recommendation" => manufacturing_read::RD_PURCHASE_SOURCE_RECOMMENDATION,
        "order" => manufacturing_read::RD_PURCHASE_SOURCE_ORDER,
        "resource" => manufacturing_read::RD_PURCHASE_SOURCE_RESOURCE,
        _ => manufacturing_read::RD_PURCHASE_SOURCE_ACCOUNTING,
    };
    let advanced = {
        let source_plan =
            manufacturing_read::plan(source_kind).ok_or_else(record_probe_unavailable)?;
        let source_sql = renumber(source_plan.sql);
        sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
            .bind(id)
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .map(|row| row.try_get::<bool, _>("advanced"))
            .transpose()
            .map_err(|_| record_probe_unavailable())?
            .unwrap_or(false)
    };
    let base: &[&str] = match kind.as_str() {
        "specification" => &["manufacturing.bom"],
        "accounting" => &["manufacturing.costs", "finance.production-costing"],
        "order" => &["manufacturing.execution"],
        _ => &["planning.basic"],
    };
    let mut capabilities: Vec<&str> = base.to_vec();
    if advanced {
        capabilities.push("planning.advanced-mrp");
    }
    for capability in capabilities {
        let outcome =
            capability_history(&mut connection, &company, capability, mode, clock.now())
                .await
                .map_err(|_| record_probe_unavailable())?;
        if !outcome.allowed {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "The original production capability or retained history is required.",
            )));
        }
    }
    Ok(PointGate::Admit)
}

/// CRM point-read gate (NV014 A20 / NV028 slice-1c-10): mirrors TS
/// `requireCRMWorkspaceRecordRead` — commerce-disabled admits;
/// workspace-row hit runs the purchased read on the row target
/// (scoped source 404 `CRM_SOURCE_NOT_FOUND`, lead opportunity probes
/// 404, `commerce.read` assignment authority 403
/// `CRM_ACCESS_CHANGED`, `sales.crm` history 403 `PACKAGE_REQUIRED`)
/// plus the guest-link PMS reference-history check (404
/// `CRM_SOURCE_NOT_FOUND`); workspace miss with an identity hit
/// denies the same 404. Probe-less guards admit.
async fn crm_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_crm_server::public::native_read_workspace_sql as crm_read;
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let not_found = || {
        PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "CRM_SOURCE_NOT_FOUND",
            "The original CRM source is unavailable in this workspace.",
        ))
    };
    let workspace = crm_read::read_statement(crm_read::CRM_RD_WORKSPACE_RECORD_SOURCE)
        .ok_or_else(record_probe_unavailable)?;
    let workspace_sql = renumber(workspace.sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(workspace_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let Some(row) = row else {
        let identity = crm_read::read_statement(crm_read::CRM_RD_NATIVE_IDENTITY_EXISTS)
            .ok_or_else(record_probe_unavailable)?;
        let identity_sql = renumber(identity.sql);
        let exists = sqlx::query(sqlx::AssertSqlSafe(identity_sql.as_str()))
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        return Ok(if exists {
            not_found()
        } else {
            PointGate::Admit
        });
    };
    let kind: String = row
        .try_get("kind")
        .map_err(|_| record_probe_unavailable())?;
    let target_id: String = row
        .try_get("target_id")
        .map_err(|_| record_probe_unavailable())?;
    let source_kind = match kind.as_str() {
        "lead" => crm_read::CRM_RD_PURCHASE_SOURCE_LEAD,
        "activity" => crm_read::CRM_RD_PURCHASE_SOURCE_ACTIVITY,
        "account" => crm_read::CRM_RD_PURCHASE_SOURCE_ACCOUNT,
        "contact" => crm_read::CRM_RD_PURCHASE_SOURCE_CONTACT,
        "guest-link" => crm_read::CRM_RD_PURCHASE_SOURCE_GUEST_LINK,
        _ => return Err(record_probe_unavailable()),
    };
    let source_statement =
        crm_read::read_statement(source_kind).ok_or_else(record_probe_unavailable)?;
    let source_sql = renumber(source_statement.sql);
    let source_query = sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
        .bind(target_id.as_str())
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref());
    let source_row = if kind == "lead" || kind == "activity" {
        source_query
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
    } else {
        source_query
            .bind(actor.user_id.as_str())
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
    }
    .map_err(|_| record_probe_unavailable())?;
    let Some(source_row) = source_row else {
        return Ok(not_found());
    };
    let row_company: String = source_row
        .try_get("company_id")
        .map_err(|_| record_probe_unavailable())?;
    let row_branch: Option<String> = source_row
        .try_get("branch_id")
        .map_err(|_| record_probe_unavailable())?;
    let row_department: Option<String> = source_row
        .try_get("department_id")
        .map_err(|_| record_probe_unavailable())?;
    if kind == "guest-link"
        && actor.branch_id.is_some()
        && row_branch.as_deref() != actor.branch_id.as_deref()
    {
        return Ok(not_found());
    }
    if kind == "lead" {
        let lead_exists =
            crm_read::read_statement(crm_read::CRM_RD_OPPORTUNITY_LEAD_EXISTS)
                .ok_or_else(record_probe_unavailable)?;
        let lead_exists_sql = renumber(lead_exists.sql);
        let opportunity_lead = sqlx::query(sqlx::AssertSqlSafe(lead_exists_sql.as_str()))
            .bind(target_id.as_str())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        if opportunity_lead {
            let opportunity =
                crm_read::read_statement(crm_read::CRM_RD_PURCHASE_OPPORTUNITY_EXISTS)
                    .ok_or_else(record_probe_unavailable)?;
            let opportunity_sql = renumber(opportunity.sql);
            let visible = sqlx::query(sqlx::AssertSqlSafe(opportunity_sql.as_str()))
                .bind(target_id.as_str())
                .bind(actor.company_id.as_str())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| record_probe_unavailable())?
                .is_some();
            if !visible {
                return Ok(PointGate::Deny(BusinessError::new(
                    FailureKind::NotFound,
                    "CRM_SOURCE_NOT_FOUND",
                    "The actual original opportunity source is unavailable.",
                )));
            }
        }
    }
    if !actor
        .permissions
        .iter()
        .any(|permission| permission == "commerce.read")
    {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "CRM_ACCESS_CHANGED",
            "Choose a current authorized sales role.",
        )));
    }
    let authority =
        crm_read::read_statement(crm_read::CRM_RD_ASSIGNMENT_ALLOWED_COMMERCE_READ)
            .ok_or_else(record_probe_unavailable)?;
    let authority_sql = renumber(authority.sql);
    let allowed = sqlx::query(sqlx::AssertSqlSafe(authority_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(row_company.as_str())
        .bind(row_branch.as_deref())
        .bind(row_department.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "CRM_ACCESS_CHANGED",
            "The original sales assignment is no longer current.",
        )));
    }
    let outcome = capability_history(&mut connection, &company, "sales.crm", mode, clock.now())
        .await
        .map_err(|_| record_probe_unavailable())?;
    if !outcome.allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "Sales CRM or retained history is required.",
        )));
    }
    if kind == "guest-link" {
        let hotel_denied = || {
            PointGate::Deny(BusinessError::new(
                FailureKind::NotFound,
                "CRM_SOURCE_NOT_FOUND",
                "The original Hotel identity source is unavailable.",
            ))
        };
        if !actor
            .permissions
            .iter()
            .any(|permission| permission == "pms.read")
        {
            return Ok(hotel_denied());
        }
        let reference =
            crm_read::read_statement(crm_read::CRM_RD_REFERENCE_ALLOWED_PMS_READ)
                .ok_or_else(record_probe_unavailable)?;
        let reference_sql = renumber(reference.sql);
        let reference_allowed = sqlx::query(sqlx::AssertSqlSafe(reference_sql.as_str()))
            .bind(actor.assignment_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.role.as_str())
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .map(|row| row.try_get::<bool, _>("allowed"))
            .transpose()
            .map_err(|_| record_probe_unavailable())?
            .unwrap_or(false);
        if !reference_allowed {
            return Ok(hotel_denied());
        }
        let hotel = capability_history(
            &mut connection,
            &company,
            "pms.reservations",
            mode,
            clock.now(),
        )
        .await
        .map_err(|_| record_probe_unavailable())?;
        if !hotel.allowed {
            return Ok(hotel_denied());
        }
    }
    Ok(PointGate::Admit)
}

/// Quality point-read gate (NV014 A3 / NV028 slice-1c-11): mirrors TS
/// `requireQualityWorkspaceRecordRead` — commerce-disabled admits;
/// alert→hold, hold-exists, and spec-exists probes select the
/// purchased-read target (resolved hold id, record id, or none);
/// the current-scope chain denies 403 `QUALITY_ACCESS_CHANGED`, the
/// hold/root/origin source chain denies 404 `QUALITY_HOLD_NOT_FOUND`,
/// and every required capability's `history` must pass (403
/// `PACKAGE_REQUIRED`). Probe-less guards admit.
async fn quality_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_quality_server::public::native_quality_read as quality_read;
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    // Identity probes in TS order: alert (resolves hold id), hold, spec.
    let alert = quality_read::data_statement(quality_read::RD_ALERT_HOLD_ID)
        .ok_or_else(record_probe_unavailable)?;
    let alert_sql = renumber(alert.sql);
    let alert_row = sqlx::query(sqlx::AssertSqlSafe(alert_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let target: Option<String> = match alert_row {
        Some(row) => {
            let hold_id: Option<String> = row
                .try_get("hold_id")
                .map_err(|_| record_probe_unavailable())?;
            match hold_id {
                Some(hold_id) if !hold_id.is_empty() => Some(hold_id),
                _ => None,
            }
        }
        None => None,
    };
    let target = match target {
        Some(hold_id) => Some(hold_id),
        None => {
            let hold_exists = quality_read::data_statement(quality_read::RD_HOLD_EXISTS)
                .ok_or_else(record_probe_unavailable)?;
            let hold_sql = renumber(hold_exists.sql);
            let hold_hit = sqlx::query(sqlx::AssertSqlSafe(hold_sql.as_str()))
                .bind(id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| record_probe_unavailable())?
                .is_some();
            if hold_hit {
                Some(id.to_owned())
            } else {
                let spec_exists = quality_read::data_statement(quality_read::RD_SPEC_EXISTS)
                    .ok_or_else(record_probe_unavailable)?;
                let spec_sql = renumber(spec_exists.sql);
                let spec_hit = sqlx::query(sqlx::AssertSqlSafe(spec_sql.as_str()))
                    .bind(id)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| record_probe_unavailable())?
                    .is_some();
                if spec_hit {
                    None
                } else {
                    return Ok(PointGate::Admit);
                }
            }
        }
    };
    // current(): department-scoped actors and missing quality.read deny
    // before the scope probe (TS order).
    if actor.department_id.is_some() {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "QUALITY_ACCESS_CHANGED",
            "Choose a current Company or Branch Quality assignment.",
        )));
    }
    if !actor
        .permissions
        .iter()
        .any(|permission| permission == "quality.read")
    {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "QUALITY_ACCESS_CHANGED",
            "Choose a current authorized Quality assignment.",
        )));
    }
    let scope_statement = quality_read::plan_statement("quality_rd_current_scope")
        .ok_or_else(record_probe_unavailable)?;
    let scope_sql = renumber(scope_statement.sql);
    let scope_allowed = sqlx::query(sqlx::AssertSqlSafe(scope_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !scope_allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "QUALITY_ACCESS_CHANGED",
            "The original Quality assignment is no longer current.",
        )));
    }
    let mut capabilities: Vec<&str> = vec!["supply.quality"];
    if let Some(target_id) = &target {
        let hold_statement = quality_read::plan_statement("quality_rd_hold_source")
            .ok_or_else(record_probe_unavailable)?;
        let hold_sql = renumber(hold_statement.sql);
        let hold_hit = sqlx::query(sqlx::AssertSqlSafe(hold_sql.as_str()))
            .bind(target_id.as_str())
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        if !hold_hit {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::NotFound,
                "QUALITY_HOLD_NOT_FOUND",
                "Quality hold not found in the current workspace.",
            )));
        }
        let root_statement = quality_read::plan_statement("quality_rd_hold_source_root")
            .ok_or_else(record_probe_unavailable)?;
        let root_sql = renumber(root_statement.sql);
        let root_row = sqlx::query(sqlx::AssertSqlSafe(root_sql.as_str()))
            .bind(target_id.as_str())
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?;
        let Some(root_row) = root_row else {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::NotFound,
                "QUALITY_HOLD_NOT_FOUND",
                "The original Quality source is unavailable.",
            )));
        };
        let root_spec: Option<String> = root_row
            .try_get("spec_id")
            .map_err(|_| record_probe_unavailable())?;
        if root_spec.is_none() {
            let root_id: String = root_row
                .try_get("id")
                .map_err(|_| record_probe_unavailable())?;
            let root_company: String = root_row
                .try_get("company_id")
                .map_err(|_| record_probe_unavailable())?;
            let root_branch: Option<String> = root_row
                .try_get("branch_id")
                .map_err(|_| record_probe_unavailable())?;
            let root_warehouse: String = root_row
                .try_get("warehouse_id")
                .map_err(|_| record_probe_unavailable())?;
            let root_product: String = root_row
                .try_get("product_id")
                .map_err(|_| record_probe_unavailable())?;
            let root_lot: Option<String> = root_row
                .try_get("lot_id")
                .map_err(|_| record_probe_unavailable())?;
            let root_source_type: Option<String> = root_row
                .try_get("source_type")
                .map_err(|_| record_probe_unavailable())?;
            let root_source_id: Option<String> = root_row
                .try_get("source_id")
                .map_err(|_| record_probe_unavailable())?;
            let root_created_by: String = root_row
                .try_get("created_by")
                .map_err(|_| record_probe_unavailable())?;
            let root_quantity: i64 = root_row
                .try_get("held_quantity_milli")
                .map_err(|_| record_probe_unavailable())?;
            let origin_kind = match root_source_type.as_deref() {
                Some("goods_receipt") => Some("receipt"),
                Some("customer_return") => Some("customer-return"),
                _ => None,
            };
            if let Some(origin_kind) = origin_kind {
                use erpx_commerce_server::public::native_commerce_read_sql as commerce_read;
                let origin = commerce_read::read_statement("commerce_rd_quality_origin_row")
                    .ok_or_else(record_probe_unavailable)?;
                let origin_sql = renumber(origin.sql);
                let origin_row = sqlx::query(sqlx::AssertSqlSafe(origin_sql.as_str()))
                    .bind(origin_kind)
                    .bind(root_id.as_str())
                    .bind(root_company.as_str())
                    .bind(root_branch.as_deref())
                    .bind(root_warehouse.as_str())
                    .bind(root_product.as_str())
                    .bind(root_lot.as_deref())
                    .bind(root_quantity)
                    .bind(root_source_id.as_deref())
                    .bind(root_created_by.as_str())
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| record_probe_unavailable())?;
                if let Some(origin_row) = origin_row {
                    let found_kind: String = origin_row
                        .try_get("kind")
                        .map_err(|_| record_probe_unavailable())?;
                    capabilities = if found_kind == "receipt" {
                        vec!["supply.receiving", "supply.stock"]
                    } else {
                        vec!["sales.orders", "inventory.stock-core"]
                    };
                }
            }
        }
    }
    for capability in capabilities {
        let outcome =
            capability_history(&mut connection, &company, capability, mode, clock.now())
                .await
                .map_err(|_| record_probe_unavailable())?;
        if !outcome.allowed {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "This Quality source requires its original purchase or retained history.",
            )));
        }
    }
    Ok(PointGate::Admit)
}

/// Inventory transfer/transit point-read gate (NV014 A5 / NV028
/// slice-1c-12): mirrors TS `requireTransferWorkspaceRecordRead` —
/// module outside `inventory` or commerce-disabled admits; transfer
/// then transit exists probes select the target kind; the scope chain
/// denies 403 `TRANSFER_ACCESS_CHANGED`; `supply.transfers` history
/// denies 403 `PACKAGE_REQUIRED`; the scoped purchase source denies
/// 404 `TRANSFER_NOT_FOUND`/`TRANSIT_NOT_FOUND`. Probe-less guards
/// admit.
async fn transfer_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_inventory_server::public::native_command as inventory_read;
    if module_id != "inventory" {
        return Ok(PointGate::Admit);
    }
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let transfer_exists = inventory_read::read_statement("inventory_rd_record_exists_transfer")
        .ok_or_else(record_probe_unavailable)?;
    let transfer_sql = renumber(transfer_exists.sql);
    let is_transfer = sqlx::query(sqlx::AssertSqlSafe(transfer_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    let transit = if is_transfer {
        false
    } else {
        let transit_exists = inventory_read::read_statement("inventory_rd_record_exists_transit")
            .ok_or_else(record_probe_unavailable)?;
        let transit_sql = renumber(transit_exists.sql);
        sqlx::query(sqlx::AssertSqlSafe(transit_sql.as_str()))
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some()
    };
    if !is_transfer && !transit {
        return Ok(PointGate::Admit);
    }
    if actor.department_id.is_some() {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "TRANSFER_ACCESS_CHANGED",
            "Choose a current inventory assignment.",
        )));
    }
    if !actor
        .permissions
        .iter()
        .any(|permission| permission == "inventory.read")
    {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "TRANSFER_ACCESS_CHANGED",
            "Choose a current authorized warehouse assignment.",
        )));
    }
    let scope_statement =
        inventory_read::read_statement("inventory_rd_transfer_scope_allowed")
            .ok_or_else(record_probe_unavailable)?;
    let scope_sql = renumber(scope_statement.sql);
    let scope_allowed = sqlx::query(sqlx::AssertSqlSafe(scope_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind("inventory.read")
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !scope_allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "TRANSFER_ACCESS_CHANGED",
            "The original warehouse assignment is no longer current.",
        )));
    }
    let outcome =
        capability_history(&mut connection, &company, "supply.transfers", mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
    if !outcome.allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "Warehouse transfers require the Supply purchase or retained history.",
        )));
    }
    let source_kind = if transit {
        "inventory_rd_transit_purchase_source"
    } else {
        "inventory_rd_transfer_purchase_source"
    };
    let source_statement =
        inventory_read::read_statement(source_kind).ok_or_else(record_probe_unavailable)?;
    let source_sql = renumber(source_statement.sql);
    let visible = sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if visible {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            if transit {
                "TRANSIT_NOT_FOUND"
            } else {
                "TRANSFER_NOT_FOUND"
            },
            "This warehouse movement is unavailable in the current workspace.",
        )))
    }
}

/// Landed-cost point-read gate (NV014 A6 / NV028 slice-1c-13): mirrors
/// TS `requireLandedCostWorkspaceRecordRead` — commerce-disabled
/// admits (no module filter); landed-cost exists miss admits;
/// finance scope chain denies 403 `LANDED_COST_ACCESS_CHANGED`; the
/// scoped source denies 404 `LANDED_COST_NOT_FOUND` before history;
/// all of `supply.advanced-inventory`, `supply.receiving`,
/// `supply.stock` history required (403 `PACKAGE_REQUIRED`).
/// Probe-less guards admit.
async fn landed_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_inventory_server::public::native_command as inventory_read;
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let exists_statement =
        inventory_read::read_statement("inventory_rd_record_exists_landed_cost")
            .ok_or_else(record_probe_unavailable)?;
    let exists_sql = renumber(exists_statement.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(exists_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !exists {
        return Ok(PointGate::Admit);
    }
    if actor.department_id.is_some()
        || !actor
            .permissions
            .iter()
            .any(|permission| permission == "finance.read")
    {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "LANDED_COST_ACCESS_CHANGED",
            "Choose a current original Finance assignment for landed cost.",
        )));
    }
    let scope_statement =
        inventory_read::read_statement("inventory_rd_landed_cost_scope_allowed")
            .ok_or_else(record_probe_unavailable)?;
    let scope_sql = renumber(scope_statement.sql);
    let scope_allowed = sqlx::query(sqlx::AssertSqlSafe(scope_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind("finance.read")
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !scope_allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "LANDED_COST_ACCESS_CHANGED",
            "The original landed-cost assignment is no longer current.",
        )));
    }
    let source_statement = inventory_read::read_statement("inventory_rd_landed_source")
        .ok_or_else(record_probe_unavailable)?;
    let source_sql = renumber(source_statement.sql);
    let visible = sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !visible {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "LANDED_COST_NOT_FOUND",
            "The original landed-cost receipt is unavailable in this workspace.",
        )));
    }
    for capability in [
        "supply.advanced-inventory",
        "supply.receiving",
        "supply.stock",
    ] {
        let outcome =
            capability_history(&mut connection, &company, capability, mode, clock.now())
                .await
                .map_err(|_| record_probe_unavailable())?;
        if !outcome.allowed {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "The original advanced inventory addon or retained history is required.",
            )));
        }
    }
    Ok(PointGate::Admit)
}

/// Inventory count point-read gate (NV014 A4 / NV028 slice-1c-14):
/// mirrors TS `requireCountWorkspaceRecordRead` — module outside
/// `inventory` admits; count-exists miss admits; marked initial-count
/// branches (service/pos/manufacturing/initial, first marker wins)
/// run their authority + proof + enforced-history chain in every
/// mode; ordinary path: disabled admits, scope chain denies 403
/// `COUNT_ACCESS_CHANGED`, history is `supply.counts` or the quality
/// capability set (403 `PACKAGE_REQUIRED`), then the scoped source
/// row (404 `COUNT_NOT_FOUND`). Marked branches run the TS
/// queued-authority recheck: session-bound steps and captured-IAM
/// comparisons run when the actor carries the full session capture
/// (HTTP path always; bridge path when the caller forwards it),
/// production-module asserts run in full. Probe-less guards admit.
async fn count_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_inventory_server::public::native_command as inventory_read;
    if module_id != "inventory" {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let exists_statement = inventory_read::read_statement("inventory_rd_count_record_exists")
        .ok_or_else(record_probe_unavailable)?;
    let exists_sql = renumber(exists_statement.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(exists_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !exists {
        return Ok(PointGate::Admit);
    }
    // Marked initial-physical-stock branches, TS dispatch order.
    let marked_branches: [(&str, &str, &[&str], &[&str]); 4] = [
        (
            "_serviceInitialPhysicalStockCount",
            "inventory_rd_service_count_source_proof",
            &["service.orders", "service.parts-assets", "finance.service-invoice"],
            &["field_service", "inventory", "finance"],
        ),
        (
            "_posInitialPhysicalStockCount",
            "inventory_rd_pos_count_source_proof",
            &["pos.sales", "inventory.stock-core", "finance.pos-posting"],
            &["pos", "inventory", "finance"],
        ),
        (
            "_manufacturingInitialPhysicalStockCount",
            "inventory_rd_manufacturing_count_source_proof",
            &[
                "manufacturing.materials",
                "manufacturing.costs",
                "inventory.stock-core",
                "finance.production-costing",
            ],
            &["manufacturing", "inventory", "finance"],
        ),
        (
            "_initialPhysicalStockCount",
            "inventory_rd_initial_count_source_proof",
            &["sales.orders", "inventory.stock-core", "finance.sales-posting"],
            &["sales", "inventory", "finance"],
        ),
    ];
    let marked_statement = inventory_read::read_statement("inventory_rd_count_marked_exists")
        .ok_or_else(record_probe_unavailable)?;
    let marked_sql = renumber(marked_statement.sql);
    let mut marked_done = false;
    for (marker, proof_kind, capabilities, modules) in marked_branches {
        let marked = sqlx::query(sqlx::AssertSqlSafe(marked_sql.as_str()))
            .bind(marker)
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        if !marked {
            continue;
        }
        if actor.department_id.is_some() {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                "INVENTORY_SCOPE_REQUIRED",
                "Use a current Company or Branch Stock assignment.",
            )));
        }
        if !actor
            .permissions
            .iter()
            .any(|permission| permission == "inventory.read")
        {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            )));
        }
        // Retained queued-authority revalidation, TS order: queued
        // plan (revoked-session + work-context steps run only when
        // the actor carries the full session capture) → IAM load and
        // captured-field comparisons → current-permission recheck →
        // assignment-version probe → production-module asserts →
        // proof → capability history.
        let now_ms = clock.now().get();
        let queued_authority = match (
            actor.session_id.as_deref(),
            actor.authority_revision,
            actor.assignment_version,
        ) {
            (Some(session_id), Some(revision), Some(assignment_version)) => {
                Some(QueuedWorkAuthority {
                    session_id,
                    revision,
                    assignment_version,
                })
            }
            _ => None,
        };
        if let Some(gate) = queued_step(
            require_queued_permission_authority_pre_version(
                &mut connection,
                &QueuedPermissionAuthority {
                    assignment_id: &actor.assignment_id,
                    user_id: &actor.user_id,
                    role: &actor.role,
                    permission: "inventory.read",
                    queued_assignment_version: actor.assignment_version,
                    company_id: &actor.company_id,
                    branch_id: actor.branch_id.as_deref(),
                    department_id: actor.department_id.as_deref(),
                    authority: queued_authority,
                },
                now_ms,
            )
            .await,
        )? {
            return Ok(gate);
        }
        if let Some(gate) = queued_step(
            require_queued_iam_authority(
                &mut connection,
                &QueuedIamAuthority {
                    company_id: &actor.company_id,
                    user_id: &actor.user_id,
                    role: &actor.role,
                    session_id: actor.session_id.as_deref(),
                    captured: CapturedIamAuthority {
                        identity_version: actor.identity_version,
                        role_revision: actor.role_revision,
                        hr_appointment_version: actor.hr_appointment_version,
                        emergency_until: actor.emergency_until,
                    },
                    permission: Some("inventory.read"),
                    scope: Some(&actor.scope_kind),
                },
                now_ms,
            )
            .await
            .map(|_| ()),
        )? {
            return Ok(gate);
        }
        if let Some(gate) = queued_step(
            queued_assignment_version(
                &mut connection,
                &actor.assignment_id,
                &actor.company_id,
                &actor.user_id,
                &actor.role,
            )
            .await
            .map(|_| ()),
        )? {
            return Ok(gate);
        }
        for module in modules {
            if let Some(gate) = queued_step(
                erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg(
                    &mut connection,
                    &actor.company_id,
                    module,
                )
                .await,
            )? {
                return Ok(gate);
            }
        }
        let proof_statement =
            inventory_read::read_statement(proof_kind).ok_or_else(record_probe_unavailable)?;
        let proof_sql = renumber(proof_statement.sql);
        let proof = sqlx::query(sqlx::AssertSqlSafe(proof_sql.as_str()))
            .bind(id)
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .map(|row| row.try_get::<Option<String>, _>("proof"))
            .transpose()
            .map_err(|_| record_probe_unavailable())?
            .flatten();
        if proof.is_none() {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::NotFound,
                "COUNT_NOT_FOUND",
                "The original Initial Physical Stock Count is unavailable.",
            )));
        }
        for capability in capabilities {
            let outcome = capability_history(
                &mut connection,
                &company,
                capability,
                PackageEnforcementMode::Enforced,
                clock.now(),
            )
            .await
            .map_err(|_| record_probe_unavailable())?;
            if !outcome.allowed {
                return Ok(PointGate::Deny(BusinessError::new(
                    FailureKind::Forbidden,
                    outcome.code.unwrap_or("PACKAGE_REQUIRED"),
                    "This package does not permit the requested work.",
                )));
            }
        }
        marked_done = true;
        break;
    }
    if marked_done {
        let source_statement = inventory_read::read_statement("inventory_rd_count_source_row")
            .ok_or_else(record_probe_unavailable)?;
        let source_sql = renumber(source_statement.sql);
        let visible = sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
            .bind(id)
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| record_probe_unavailable())?
            .is_some();
        return Ok(if visible {
            PointGate::Admit
        } else {
            PointGate::Deny(BusinessError::new(
                FailureKind::NotFound,
                "COUNT_NOT_FOUND",
                "Stock count not found in this workspace.",
            ))
        });
    }
    let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    if actor.department_id.is_some()
        || !actor
            .permissions
            .iter()
            .any(|permission| permission == "inventory.read")
    {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "COUNT_ACCESS_CHANGED",
            "Choose a current inventory assignment.",
        )));
    }
    let scope_statement = inventory_read::read_statement("inventory_rd_count_scope_allowed")
        .ok_or_else(record_probe_unavailable)?;
    let scope_sql = renumber(scope_statement.sql);
    let scope_allowed = sqlx::query(sqlx::AssertSqlSafe(scope_sql.as_str()))
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind("inventory.read")
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if !scope_allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "COUNT_ACCESS_CHANGED",
            "Choose a current inventory assignment.",
        )));
    }
    let quality_statement = inventory_read::read_statement("inventory_rd_quality_count_source")
        .ok_or_else(record_probe_unavailable)?;
    let quality_sql = renumber(quality_statement.sql);
    let quality_present = sqlx::query(sqlx::AssertSqlSafe(quality_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    let counts_outcome =
        capability_history(&mut connection, &company, "supply.counts", mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
    let mut history = counts_outcome.allowed;
    if !history && quality_present {
        history = true;
        for capability in ["sales.orders", "inventory.stock-core"] {
            let outcome =
                capability_history(&mut connection, &company, capability, mode, clock.now())
                    .await
                    .map_err(|_| record_probe_unavailable())?;
            if !outcome.allowed {
                history = false;
                break;
            }
        }
    }
    if !history {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "Stock counts require the Supply purchase or retained history.",
        )));
    }
    let source_statement = inventory_read::read_statement("inventory_rd_count_source_row")
        .ok_or_else(record_probe_unavailable)?;
    let source_sql = renumber(source_statement.sql);
    let visible = sqlx::query(sqlx::AssertSqlSafe(source_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if visible {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "COUNT_NOT_FOUND",
            "Stock count not found in this workspace.",
        )))
    }
}

/// Legal point-read gate (NV014 A12 / NV028 slice-1c-15): mirrors TS
/// `requireLegalWorkspaceRecordRead` — legal-disabled or a module
/// outside `legal` admits; item-kind miss admits; the workspace
/// guard kind (base/prod/eng/built by scheduled render, planner
/// spliced) miss denies 404 `LEGAL_SOURCE_NOT_FOUND`; then the
/// kind capability's `history` purchase. Unmatched scheduled shapes
/// and planner rejections surface the TS code/message on 503
/// (`NATIVE_LEGAL_READ_PLAN_INVALID`; TS status was 500, no 500
/// FailureKind exists). Probe-less guards admit.
async fn legal_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_legal_server::public::legal_read_plan::{
        LEGAL_RD_ITEM_KIND, plan_legal_read,
    };
    use erpx_platform_administration_server::public::engineering_verification::{
        engineering_verification_context, engineering_verification_predicate,
    };
    if module_id != "legal" {
        return Ok(PointGate::Admit);
    }
    let mode = package_mode("ERPX_LEGAL_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let text = |value: &str| serde_json::Value::String(value.to_owned());
    let opt_text = |value: &Option<String>| match value {
        Some(value) => serde_json::Value::String(value.clone()),
        None => serde_json::Value::Null,
    };
    let run_planned = |sql: &str, values: &[serde_json::Value]| {
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
        for value in values {
            query = match value {
                serde_json::Value::Null => query.bind(Option::<String>::None),
                serde_json::Value::Bool(flag) => query.bind(flag),
                serde_json::Value::Number(number) => match number.as_i64() {
                    Some(int) => query.bind(int),
                    None => return Err(record_probe_unavailable()),
                },
                serde_json::Value::String(text) => query.bind(text.clone()),
                _ => return Err(record_probe_unavailable()),
            };
        }
        Ok(query)
    };
    let planned_kind = plan_legal_read(LEGAL_RD_ITEM_KIND, &[text(id)])
        .map_err(|_| legal_plan_invalid())?;
    let kind_sql = renumber(&planned_kind.sql);
    let kind_row = run_planned(&kind_sql, &planned_kind.values)?
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let Some(kind_row) = kind_row else {
        return Ok(PointGate::Admit);
    };
    let item_kind: String = kind_row
        .try_get("kind")
        .map_err(|_| record_probe_unavailable())?;
    let capability = match item_kind.as_str() {
        "contract" | "template" => "legal.contracts",
        "request" | "matter" | "counsel" | "ip" => "legal.matters",
        _ => "legal.obligations",
    };
    let requester = actor.role == "legal_requester";
    let vis = if requester { "r" } else { "n" };
    let perm = if actor.modules.iter().any(|value| value == "legal")
        && actor
            .permissions
            .iter()
            .any(|permission| permission == "legal.read")
    {
        "true"
    } else {
        "false"
    };
    let mgr = if actor.branch_id.is_none()
        && actor.department_id.is_none()
        && actor
            .permissions
            .iter()
            .any(|permission| permission == "legal.manage")
    {
        "mgr"
    } else {
        "enf"
    };
    let scheduled = erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
        "legal_native.company_id",
        "legal",
    );
    let production = std::env::var("NODE_ENV").ok().as_deref() == Some("production");
    let eng_pred_false =
        engineering_verification_predicate("engineering_subject.company_id") == "FALSE";
    let rollout_tail = "FROM company_feature_rollouts f WHERE f.company_id=legal_native.company_id AND f.module_id='legal'";
    let prod_guard = production
        && eng_pred_false
        && scheduled.starts_with("EXISTS(")
        && scheduled.contains(rollout_tail)
        && scheduled.contains("AND FALSE ELSE");
    let eng_guard = engineering_verification_context().is_some()
        && scheduled.contains("engineering_verification_contexts");
    let built_stamp = scheduled.contains("company_release_acceptances")
        && scheduled
            .split("release.software_version='release-")
            .nth(1)
            .is_some_and(|tail| {
                let hex: String = tail.chars().take_while(|ch| ch.is_ascii_hexdigit()).collect();
                hex.len() == 64 && tail.len() > 64 && tail[64..].starts_with('\'')
            });
    let built_guard = production
        && eng_pred_false
        && scheduled.starts_with("EXISTS(")
        && scheduled.contains(rollout_tail)
        && built_stamp;
    let mut scope_values: Vec<serde_json::Value> = vec![
        text(id),
        text(actor.company_id.as_str()),
        opt_text(&actor.branch_id),
        opt_text(&actor.branch_id),
        opt_text(&actor.department_id),
        opt_text(&actor.department_id),
        text(actor.user_id.as_str()),
    ];
    if requester {
        scope_values.push(text(actor.user_id.as_str()));
    }
    scope_values.push(text(actor.assignment_id.as_str()));
    scope_values.push(text(actor.user_id.as_str()));
    scope_values.push(text(actor.role.as_str()));
    let guard_kind = if scheduled == "TRUE" {
        format!("legal_rd_record_workspace_guard_{vis}_{perm}_{mgr}")
    } else if prod_guard {
        format!("legal_rd_record_workspace_guard_{vis}_{perm}_{mgr}_prod")
    } else if eng_guard {
        scope_values.push(text(mgr));
        scope_values.push(text(&scheduled));
        format!("legal_rd_record_workspace_guard_{vis}_{perm}_eng")
    } else if built_guard {
        scope_values.push(text(&scheduled));
        format!("legal_rd_record_workspace_guard_{vis}_{perm}_{mgr}_built")
    } else {
        return Err(legal_plan_invalid());
    };
    let planned_guard =
        plan_legal_read(&guard_kind, &scope_values).map_err(|_| legal_plan_invalid())?;
    let guard_sql = renumber(&planned_guard.sql);
    let visible = run_planned(&guard_sql, &planned_guard.values)?
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !visible {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_SOURCE_NOT_FOUND",
            "The actual Legal source is unavailable in this workspace.",
        )));
    }
    let outcome = capability_history(&mut connection, &company, capability, mode, clock.now())
        .await
        .map_err(|_| record_probe_unavailable())?;
    if outcome.allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            outcome.code.unwrap_or("PACKAGE_REQUIRED"),
            "This package does not permit the requested work.",
        )))
    }
}

/// Work point-read gate (NV014 A21 / NV028 slice-1c-16): mirrors TS
/// `requireWorkWorkspaceRecordRead` — apps-disabled admits; shadow
/// observes `work.actions` and admits; project tasks and non-work
/// misses admit; otherwise the no-task probe in the TS
/// `currentAssignmentReadScope` shape (base/auth/hr/auth_hr by the
/// actor's captured session+IAM facts) miss denies 404
/// `WORK_SOURCE_NOT_FOUND`. The collaboration handbook sub-branch
/// calls the collaboration owner's public `read_article_detail`
/// directly (NV065): Forbidden/NotFound map to the TS catch's 404
/// `ARTICLE_NOT_FOUND`; other business/persistence errors fail
/// closed as 503 probe failures. Probe-less guards admit.
async fn work_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_operations_server::public::native_operations_read as operations_read;
    let mode = package_mode("ERPX_APPS_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    if module_id == "collaboration" {
        use erpx_collaboration_server::public::handbook::{
            AuthorizedHandbookActor, read_article_detail,
        };
        use erpx_platform_runtime_server::public::postgres::PgTransactionError;
        let handbook_actor = AuthorizedHandbookActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            can_read: actor
                .permissions
                .iter()
                .any(|permission| permission == "module.collaboration.read"),
            can_edit: false,
            can_manage_editors: false,
        };
        match read_article_detail(&mut connection, &handbook_actor, &company, id, false, None)
            .await
        {
            Ok(_) => {}
            Err(PgTransactionError::Business(error))
                if error.kind == FailureKind::Forbidden
                    || error.kind == FailureKind::NotFound =>
            {
                return Ok(PointGate::Deny(BusinessError::new(
                    FailureKind::NotFound,
                    "ARTICLE_NOT_FOUND",
                    "This original handbook source is unavailable.",
                )));
            }
            Err(PgTransactionError::Business(_)) => {
                return Err(record_probe_unavailable());
            }
            Err(PgTransactionError::Persistence(_)) => {
                return Err(record_probe_unavailable());
            }
        }
    }
    let task_statement =
        operations_read::read_statement(operations_read::RD_RECORD_TASK_PROJECT)
            .ok_or_else(record_probe_unavailable)?;
    let task_sql = renumber(task_statement.sql);
    let task_row = sqlx::query(sqlx::AssertSqlSafe(task_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let project_id: Option<String> = match &task_row {
        Some(row) => Some(
            row.try_get("project_id")
                .map_err(|_| record_probe_unavailable())?,
        ),
        None => None,
    };
    if project_id.as_deref().is_some_and(|value| !value.is_empty())
        || (task_row.is_none() && module_id != "operations")
    {
        return Ok(PointGate::Admit);
    }
    if mode == PackageEnforcementMode::Shadow {
        let _ = capability_history(&mut connection, &company, "work.actions", mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
        return Ok(PointGate::Admit);
    }
    let has_auth = actor.session_id.is_some()
        && actor.authority_revision.is_some()
        && actor.assignment_version.is_some();
    let has_hr = actor.hr_appointment_version.is_some();
    let probe_kind = match (has_auth, has_hr) {
        (true, true) => "operations_rd_record_work_probe_notask_auth_hr",
        (true, false) => "operations_rd_record_work_probe_notask_auth",
        (false, true) => "operations_rd_record_work_probe_notask_hr",
        (false, false) => "operations_rd_record_work_probe_notask_base",
    };
    let probe_statement =
        operations_read::read_statement(probe_kind).ok_or_else(record_probe_unavailable)?;
    let probe_sql = renumber(probe_statement.sql);
    let mut probe_query = sqlx::query(sqlx::AssertSqlSafe(probe_sql.as_str()))
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(actor.assignment_version)
        .bind(actor.assignment_version)
        .bind(actor.role_revision)
        .bind(actor.role_revision)
        .bind(actor.session_id.as_deref())
        .bind(actor.company_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.identity_version)
        .bind(actor.company_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.identity_version)
        .bind(actor.emergency_until.flatten())
        .bind(actor.emergency_until.flatten());
    if has_auth {
        probe_query = probe_query
            .bind(actor.session_id.as_deref())
            .bind(actor.company_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.assignment_id.as_str())
            .bind(actor.authority_revision)
            .bind(actor.assignment_version);
    }
    if has_hr {
        probe_query = probe_query
            .bind(actor.company_id.as_str())
            .bind(actor.company_id.as_str())
            .bind(actor.hr_appointment_version)
            .bind(actor.user_id.as_str());
    }
    let allowed = probe_query
        .bind(id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "WORK_SOURCE_NOT_FOUND",
            "The original Work source is unavailable to this current assignment.",
        )))
    }
}

/// Benefit point-read gate (NV014 A15 / NV028 slice-1c-17): mirrors TS
/// `requireBenefitWorkspaceRecordRead` — people-disabled admits;
/// source-probe miss admits outside the `benefits` module; shadow
/// observes `people.benefits` and admits; enforced history denial
/// fails closed with the decision code; the workspace record read
/// (perm/rev dimensions, eng template spliced by the owner planner)
/// miss denies 404 `BENEFIT_SOURCE_NOT_FOUND`. The scope binds the
/// TS `currentAssignmentReadScope` shape (noauth/auth × hr variants
/// by the actor's captured session+IAM facts). Probe-less guards admit.
async fn benefit_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_benefits_server::public::native_owner_read_sql as benefits_read;
    let mode = package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let probe = benefits_read::read_statement(benefits_read::RD_NATIVE_SOURCE_PROBE)
        .ok_or_else(record_probe_unavailable)?;
    let probe_sql = renumber(probe.sql);
    let actual = sqlx::query(sqlx::AssertSqlSafe(probe_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if module_id != "benefits" && !actual {
        return Ok(PointGate::Admit);
    }
    let outcome =
        capability_history(&mut connection, &company, "people.benefits", mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
    if !outcome.allowed {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            outcome.code.unwrap_or("PACKAGE_REQUIRED"),
            "This package does not permit the requested work.",
        )));
    }
    if !actual {
        return Ok(PointGate::Admit);
    }
    let not_found = || {
        PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "BENEFIT_SOURCE_NOT_FOUND",
            "The actual Benefits source is unavailable in this current role.",
        ))
    };
    let perm = actor.modules.iter().any(|value| value == "benefits")
        && actor
            .permissions
            .iter()
            .any(|permission| permission == "records.read");
    let rev = actor
        .permissions
        .iter()
        .any(|permission| permission == "benefits.review");
    let has_auth = actor.session_id.is_some()
        && actor.authority_revision.is_some()
        && actor.assignment_version.is_some();
    let has_hr = actor.hr_appointment_version.is_some();
    let shape = match (has_auth, has_hr) {
        (true, true) => "auth_hr",
        (true, false) => "auth",
        (false, true) => "noauth_hr",
        (false, false) => "noauth_nohr",
    };
    let suffix = format!(
        "{}_{}_{shape}",
        if perm { "perm" } else { "noperm" },
        if rev { "rev" } else { "norev" }
    );
    let text = |value: &str| serde_json::Value::String(value.to_owned());
    let opt_text = |value: &Option<String>| match value {
        Some(value) => serde_json::Value::String(value.clone()),
        None => serde_json::Value::Null,
    };
    let opt_int = |value: Option<i64>| match value {
        Some(value) => serde_json::json!(value),
        None => serde_json::Value::Null,
    };
    let mut facts: Vec<serde_json::Value> = vec![
        opt_text(&actor.branch_id),
        opt_text(&actor.department_id),
        text(actor.assignment_id.as_str()),
        text(actor.user_id.as_str()),
        text(actor.role.as_str()),
        opt_int(actor.assignment_version),
        opt_int(actor.assignment_version),
        opt_int(actor.role_revision),
        opt_int(actor.role_revision),
        opt_text(&actor.session_id),
        text(actor.company_id.as_str()),
        text(actor.user_id.as_str()),
        opt_int(actor.identity_version),
        text(actor.company_id.as_str()),
        text(actor.user_id.as_str()),
        opt_int(actor.identity_version),
        opt_int(actor.emergency_until.flatten()),
        opt_int(actor.emergency_until.flatten()),
    ];
    if has_auth {
        facts.push(opt_text(&actor.session_id));
        facts.push(text(actor.company_id.as_str()));
        facts.push(text(actor.user_id.as_str()));
        facts.push(text(actor.assignment_id.as_str()));
        facts.push(opt_int(actor.authority_revision));
        facts.push(opt_int(actor.assignment_version));
    }
    if has_hr {
        facts.push(text(actor.company_id.as_str()));
        facts.push(text(actor.company_id.as_str()));
        facts.push(opt_int(actor.hr_appointment_version));
        facts.push(text(actor.user_id.as_str()));
    }
    facts.push(text(actor.role.as_str()));
    facts.push(text(actor.company_id.as_str()));
    facts.push(text(actor.assignment_id.as_str()));
    facts.push(text(actor.user_id.as_str()));
    if rev {
        facts.push(text(actor.role.as_str()));
        facts.push(text(actor.company_id.as_str()));
    }
    let scheduled = erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
        "benefit_source.company_id",
        "benefits",
    );
    let (sql_template, values) = if scheduled == "TRUE" {
        let kind = format!("benefits_rd_workspace_record_read_{suffix}");
        let statement = benefits_read::read_statement(&kind).ok_or_else(record_probe_unavailable)?;
        let mut values = facts;
        values.push(text(id));
        values.push(text(actor.company_id.as_str()));
        (statement.sql.to_owned(), values)
    } else {
        let kind = format!("benefits_rd_workspace_record_eng_{suffix}");
        let mut values = facts;
        values.push(text(id));
        values.push(text(actor.company_id.as_str()));
        values.push(text(&scheduled));
        match benefits_read::plan_eng_statement(&kind, values) {
            Some(planned) => planned,
            None => return Ok(not_found()),
        }
    };
    let sql = renumber(&sql_template);
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for value in &values {
        query = match value {
            serde_json::Value::Null => query.bind(Option::<String>::None),
            serde_json::Value::Bool(flag) => query.bind(flag),
            serde_json::Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => return Err(record_probe_unavailable()),
            },
            serde_json::Value::String(text) => query.bind(text.clone()),
            _ => return Err(record_probe_unavailable()),
        };
    }
    let allowed = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .unwrap_or(false);
    if allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(not_found())
    }
}

/// People point-read gate (NV014 A2b / NV028 slice-1c-18): mirrors TS
/// `requirePeopleWorkspaceRecordRead` — module outside
/// `people_payroll` or people-disabled admits; actual-source probe
/// miss admits; otherwise the owner fragment builder's assembled
/// read (manage/auth × enforced/other dimensions) miss denies 404
/// `PEOPLE_RECORD_NOT_FOUND`. Probe-less guards admit.
async fn people_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_people_payroll_server::public::people_record_scope::{
        PeopleRecordScopeActor, people_record_read_frag,
    };
    if module_id != "people_payroll" {
        return Ok(PointGate::Admit);
    }
    let mode = package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let _ = clock;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let exists_statement =
        erpx_people_payroll_server::public::native_read_sql::read_statement("people_payroll_rd_people_record_actual")
            .ok_or_else(record_probe_unavailable)?;
    let exists_sql = renumber(exists_statement.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(exists_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !exists {
        return Ok(PointGate::Admit);
    }
    let scope_actor = PeopleRecordScopeActor {
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        user_id: actor.user_id.clone(),
        role: actor.role.clone(),
        permissions: actor.permissions.clone(),
    };
    let (kind, values, predicate) = people_record_read_frag(
        &scope_actor,
        id,
        mode == PackageEnforcementMode::Enforced,
    );
    let statement =
        erpx_people_payroll_server::public::native_read_sql::read_statement(kind).ok_or_else(record_probe_unavailable)?;
    if statement.sql.matches("__ERPX_PURCHASE_FRAGMENT__").count() != 1 {
        return Err(record_probe_unavailable());
    }
    let assembled = renumber(&statement.sql.replace("__ERPX_PURCHASE_FRAGMENT__", &predicate));
    let mut query = sqlx::query(sqlx::AssertSqlSafe(assembled.as_str()));
    for value in &values {
        query = match value {
            serde_json::Value::Null => query.bind(Option::<String>::None),
            serde_json::Value::Bool(flag) => query.bind(flag),
            serde_json::Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => return Err(record_probe_unavailable()),
            },
            serde_json::Value::String(text) => query.bind(text.clone()),
            _ => return Err(record_probe_unavailable()),
        };
    }
    let visible = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if visible {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "PEOPLE_RECORD_NOT_FOUND",
            "The actual People source was not found in this workspace.",
        )))
    }
}

/// Payroll point-read gate (NV014 A2 / NV028 slice-1c-19): mirrors TS
/// `requirePayrollWorkspaceRecordRead` incl. its unconditional expense
/// delegate — people-disabled admits; an expense claim hit runs the
/// `people.expenses` history + authority-image probes (403
/// `EXPENSE_ACCESS_CHANGED`); module outside `people_payroll` admits;
/// payroll actual-source miss admits; otherwise the owner fragment
/// builder's assembled read miss denies 404 `PAYROLL_RECORD_NOT_FOUND`,
/// then `people.payroll` history. The expense delegate runs the
/// owner purchase-authority image plus the visible-row/current-reader
/// verdict (legacy-init write and lock/flush wrappers are not
/// replicable on this read-only gate connection).
/// Probe-less guards admit.
async fn payroll_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_people_payroll_server::public::native_read_sql as people_read;
    use erpx_people_payroll_server::public::payroll_record_scope::{
        PayrollRecordScopeActor, payroll_record_read_frag,
    };
    let mode = package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    // Expense delegate (runs for every module in TS): claim probe →
    // `people.expenses` history → purchase-authority image (context
    // kind when the actor carries the full session capture) →
    // visible-row + current-reader verdict (TS `expenseFromDatabase`
    // read verdict; legacy-init write/lock/flush wrappers are not
    // replicable on this read-only gate connection).
    let claim = people_read::read_statement(people_read::RD_EXPENSE_RECORD_CLAIM_ID)
        .ok_or_else(record_probe_unavailable)?;
    let claim_sql = renumber(claim.sql);
    let claim_id = sqlx::query(sqlx::AssertSqlSafe(claim_sql.as_str()))
        .bind(id)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .map(|row| row.try_get::<Option<String>, _>("id"))
        .transpose()
        .map_err(|_| record_probe_unavailable())?
        .flatten();
    if let Some(claim_id) = claim_id {
        let outcome =
            capability_history(&mut connection, &company, "people.expenses", mode, clock.now())
                .await
                .map_err(|_| record_probe_unavailable())?;
        if !outcome.allowed {
            return Ok(PointGate::Deny(BusinessError::new(
                FailureKind::Forbidden,
                outcome.code.unwrap_or("PACKAGE_REQUIRED"),
                "This package does not permit the requested work.",
            )));
        }
        let has_authority_context = actor.session_id.is_some()
            && actor.authority_revision.is_some()
            && actor.assignment_version.is_some();
        let purchase_actor =
            erpx_people_payroll_server::public::expense_route::ExpensePurchaseAuthorityActor {
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                company_id: actor.company_id.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                has_authority_context,
                session_id: actor.session_id.clone(),
                authority_revision: actor.authority_revision,
                assignment_version: actor.assignment_version,
                role_revision: actor.role_revision,
                identity_version: actor.identity_version,
                emergency_until: actor.emergency_until.flatten(),
            };
        if let Some(gate) = queued_step(
            erpx_people_payroll_server::public::expense_route::require_expense_purchase_authority(
                &mut connection,
                &purchase_actor,
            )
            .await
            .map(|_| ()),
        )? {
            return Ok(gate);
        }
        let workforce_actor = {
            use erpx_platform_shared_server::public::RecordId;
            erpx_people_payroll_server::public::workforce::WorkforceCommandActor {
                user_id: actor.user_id.clone(),
                holding_id: HoldingId::new(actor.holding_id.clone())
                    .map_err(|_| record_probe_unavailable())?,
                company_id: company.clone(),
                branch_id: actor
                    .branch_id
                    .as_deref()
                    .map(RecordId::new)
                    .transpose()
                    .map_err(|_| record_probe_unavailable())?,
                department_id: actor
                    .department_id
                    .as_deref()
                    .map(RecordId::new)
                    .transpose()
                    .map_err(|_| record_probe_unavailable())?,
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                permissions: actor.permissions.clone(),
                work_context: String::new(),
                expires_at: actor.expires_at,
                beta: false,
            }
        };
        let expense_not_found = || {
            PointGate::Deny(BusinessError::new(
                FailureKind::NotFound,
                "EXPENSE_NOT_FOUND",
                "Expense claim not found in your workspace.",
            ))
        };
        let visible_row = erpx_people_payroll_server::public::expense_attachment_authority::read_expense_visible_row(
            &mut connection,
            &workforce_actor,
            &claim_id,
            clock.now(),
        )
        .await
        .map_err(|_| record_probe_unavailable())?;
        let Some(visible_row) = visible_row else {
            return Ok(expense_not_found());
        };
        let current_reader = erpx_people_payroll_server::public::expense_attachment_authority::read_expense_current_reader(
            &mut connection,
            &workforce_actor,
            &visible_row,
            clock.now(),
        )
        .await
        .map_err(|_| record_probe_unavailable())?;
        if !current_reader {
            return Ok(expense_not_found());
        }
    }
    if module_id != "people_payroll" {
        return Ok(PointGate::Admit);
    }
    let exists_statement =
        people_read::read_statement("people_payroll_rd_payroll_record_actual")
            .ok_or_else(record_probe_unavailable)?;
    let exists_sql = renumber(exists_statement.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(exists_sql.as_str()))
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !exists {
        return Ok(PointGate::Admit);
    }
    let scope_actor = PayrollRecordScopeActor {
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        user_id: actor.user_id.clone(),
        role: actor.role.clone(),
        permissions: actor.permissions.clone(),
    };
    let (kind, values, predicate) = payroll_record_read_frag(&scope_actor, id);
    let statement = people_read::read_statement(kind).ok_or_else(record_probe_unavailable)?;
    if statement.sql.matches("__ERPX_PURCHASE_FRAGMENT__").count() != 1 {
        return Err(record_probe_unavailable());
    }
    let assembled = renumber(&statement.sql.replace("__ERPX_PURCHASE_FRAGMENT__", &predicate));
    let mut query = sqlx::query(sqlx::AssertSqlSafe(assembled.as_str()));
    for value in &values {
        query = match value {
            serde_json::Value::Null => query.bind(Option::<String>::None),
            serde_json::Value::Bool(flag) => query.bind(flag),
            serde_json::Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => return Err(record_probe_unavailable()),
            },
            serde_json::Value::String(text) => query.bind(text.clone()),
            _ => return Err(record_probe_unavailable()),
        };
    }
    let visible = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !visible {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "PAYROLL_RECORD_NOT_FOUND",
            "The Payroll source was not found in this workspace.",
        )));
    }
    let outcome =
        capability_history(&mut connection, &company, "people.payroll", mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
    if outcome.allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            outcome.code.unwrap_or("PACKAGE_REQUIRED"),
            "This package does not permit the requested work.",
        )))
    }
}

/// Workforce point-read gate (NV014 A16 / NV028 slice-1c-20): mirrors
/// TS `requireWorkforceWorkspaceRecordRead` — module outside
/// `people_payroll` or people-disabled admits; actual-source probe
/// (kind column time|leave|overtime) miss admits; otherwise the
/// owner builder's unpurchased fragment read miss denies 404
/// `WORKFORCE_SOURCE_NOT_FOUND`, then `people.workforce` history.
/// Probe-less guards admit.
async fn workforce_point_gate(
    pool: &Option<DatabasePool>,
    clock: &Option<Arc<dyn Clock + Send + Sync>>,
    actor: &RecordContextActor,
    module_id: &str,
    id: &str,
) -> Result<PointGate, BusinessError> {
    use erpx_people_payroll_server::public::native_read_sql as people_read;
    use erpx_people_payroll_server::public::workforce_record_scope::{
        WorkforceRecordScopeActor, WorkforceRecordScopeAuthority, workforce_record_read_frag,
        workforce_record_unpurchased_frag_kind,
    };
    if module_id != "people_payroll" {
        return Ok(PointGate::Admit);
    }
    let mode = package_mode("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(PointGate::Admit);
    }
    let (Some(pool), Some(clock)) = (pool, clock) else {
        return Ok(PointGate::Admit);
    };
    let company =
        CompanyId::new(actor.company_id.clone()).map_err(|_| record_probe_unavailable())?;
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| record_probe_unavailable())?;
    let exists_statement =
        people_read::read_statement("people_payroll_rd_workforce_record_actual")
            .ok_or_else(record_probe_unavailable)?;
    let exists_sql = renumber(exists_statement.sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(exists_sql.as_str()))
        .bind(id)
        .bind(id)
        .bind(id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?;
    let Some(row) = row else {
        return Ok(PointGate::Admit);
    };
    let kind: String = row
        .try_get("kind")
        .map_err(|_| record_probe_unavailable())?;
    let frag_kind = workforce_record_unpurchased_frag_kind(&kind)
        .ok_or_else(record_probe_unavailable)?;
    let scope_actor = WorkforceRecordScopeActor {
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        user_id: actor.user_id.clone(),
        role: actor.role.clone(),
        permissions: actor.permissions.clone(),
        authority: match (
            actor.session_id.as_ref(),
            actor.authority_revision,
            actor.assignment_version,
        ) {
            (Some(session_id), Some(revision), Some(assignment_version)) => {
                Some(WorkforceRecordScopeAuthority {
                    session_id: session_id.clone(),
                    revision,
                    assignment_version,
                })
            }
            _ => None,
        },
        queued_assignment_version: actor.assignment_version,
        role_revision: actor.role_revision,
        identity_version: actor.identity_version,
        emergency_until: actor.emergency_until.flatten(),
        hr_appointment_version: actor.hr_appointment_version,
    };
    let (mut values, predicate) = workforce_record_read_frag(&scope_actor, &kind);
    let mut all_values: Vec<serde_json::Value> = vec![
        serde_json::Value::String(id.to_owned()),
        serde_json::Value::String(actor.company_id.clone()),
    ];
    all_values.append(&mut values);
    let statement =
        people_read::read_statement(frag_kind).ok_or_else(record_probe_unavailable)?;
    if statement.sql.matches("__ERPX_PURCHASE_FRAGMENT__").count() != 1 {
        return Err(record_probe_unavailable());
    }
    let assembled = renumber(&statement.sql.replace("__ERPX_PURCHASE_FRAGMENT__", &predicate));
    let mut query = sqlx::query(sqlx::AssertSqlSafe(assembled.as_str()));
    for value in &all_values {
        query = match value {
            serde_json::Value::Null => query.bind(Option::<String>::None),
            serde_json::Value::Bool(flag) => query.bind(flag),
            serde_json::Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => return Err(record_probe_unavailable()),
            },
            serde_json::Value::String(text) => query.bind(text.clone()),
            _ => return Err(record_probe_unavailable()),
        };
    }
    let visible = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| record_probe_unavailable())?
        .is_some();
    if !visible {
        return Ok(PointGate::Deny(BusinessError::new(
            FailureKind::NotFound,
            "WORKFORCE_SOURCE_NOT_FOUND",
            "The actual Workforce source is unavailable in the current role.",
        )));
    }
    let outcome =
        capability_history(&mut connection, &company, "people.workforce", mode, clock.now())
            .await
            .map_err(|_| record_probe_unavailable())?;
    if outcome.allowed {
        Ok(PointGate::Admit)
    } else {
        Ok(PointGate::Deny(BusinessError::new(
            FailureKind::Forbidden,
            outcome.code.unwrap_or("PACKAGE_REQUIRED"),
            "This package does not permit the requested work.",
        )))
    }
}

/// Connection-carrying context guard: known-module 404 first (slice-1a),
/// then module access, then per-owner point-read gates on the holding
/// pool (slice-1b, field first).
#[derive(Clone)]
pub(crate) struct RecordsContextGuardImpl {
    pool: Option<DatabasePool>,
    clock: Option<Arc<dyn Clock + Send + Sync>>,
}

impl RecordsContextGuardImpl {
    pub(crate) fn new(
        pool: Option<DatabasePool>,
        clock: Option<Arc<dyn Clock + Send + Sync>>,
    ) -> Self {
        Self { pool, clock }
    }

    pub(crate) fn probe_less() -> Self {
        Self {
            pool: None,
            clock: None,
        }
    }
}

impl RecordContextGuard for RecordsContextGuardImpl {
    type Error = BusinessError;

    fn authorize_source<'a>(
        &'a mut self,
        actor: &'a RecordContextActor,
        module_id: &'a str,
        id: &'a str,
    ) -> erpx_records_server::public::record_context::RecordContextFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if !known_module(module_id) {
                return Err(not_found());
            }
            if !actor.permits_module(module_id) {
                return Err(module_forbidden());
            }
            field_record_gate(&self.pool, module_id, id).await?;
            finance_record_gate(&self.pool, &self.clock, actor, module_id).await?;
            match talent_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match projects_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match procurement_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match learning_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match commerce_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match assets_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match followup_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match marketing_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match manufacturing_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match crm_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match quality_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match transfer_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match landed_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match count_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match legal_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match work_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match benefit_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match people_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match payroll_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(error) => return Err(error),
            }
            match workforce_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => Ok(()),
                PointGate::Deny(error) => Err(error),
            }
        })
    }

    fn target_visible<'a>(
        &'a mut self,
        actor: &'a RecordContextActor,
        module_id: &'a str,
        id: &'a str,
    ) -> erpx_records_server::public::record_context::RecordContextFuture<'a, bool, Self::Error>
    {
        Box::pin(async move {
            if !known_module(module_id) || !actor.permits_module(module_id) {
                return Ok(false);
            }
            field_record_gate(&self.pool, module_id, id).await?;
            finance_record_gate(&self.pool, &self.clock, actor, module_id).await?;
            match talent_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match projects_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match procurement_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match learning_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match commerce_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match assets_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match followup_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match marketing_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match manufacturing_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match crm_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match quality_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match transfer_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match landed_point_gate(&self.pool, &self.clock, actor, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match count_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match legal_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match work_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match benefit_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match people_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match payroll_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match workforce_point_gate(&self.pool, &self.clock, actor, module_id, id).await? {
                PointGate::Admit => Ok(true),
                PointGate::Deny(_) => Ok(false),
            }
        })
    }
}

/// Point-read gate port for the Records command-plan row kinds: resolves
/// the holding pool/clock by slug from the same per-Holding pools mounted
/// for `records_registry_targets`, then delegates to
/// [`RecordsContextGuardImpl::authorize_source`]. An unknown slug fails
/// closed. All probes stay read-only, so running the gate after the
/// retained TypeScript chain is idempotent-safe (double-gate slice).
#[cfg(feature = "private-field-api")]
pub(crate) struct RecordsPointGateImpl {
    holdings: BTreeMap<String, RecordsPointHolding>,
}

#[cfg(feature = "private-field-api")]
type RecordsPointHolding = (String, Option<DatabasePool>, Option<Arc<dyn Clock + Send + Sync>>);

#[cfg(feature = "private-field-api")]
impl RecordsPointGateImpl {
    pub(crate) fn new(
        holdings: Vec<(String, String, DatabasePool, Arc<dyn Clock + Send + Sync>)>,
    ) -> Self {
        Self {
            holdings: holdings
                .into_iter()
                .map(|(slug, holding_id, pool, clock)| {
                    (slug, (holding_id, Some(pool), Some(clock)))
                })
                .collect(),
        }
    }
}

#[cfg(feature = "private-field-api")]
impl RecordPointGatePort for RecordsPointGateImpl {
    fn authorize_point<'a>(
        &'a self,
        slug: &'a str,
        actor: RecordPointActor,
        module_id: &'a str,
        id: &'a str,
    ) -> RecordsRegistryHttpFuture<'a, ()> {
        Box::pin(async move {
            let (holding_id, pool, clock) =
                self.holdings.get(slug).ok_or_else(unavailable)?;
            // `scope_kind`/`expires_at` arrive only when the bridge sends
            // them; otherwise derive the scope from the selected
            // branch/department (the records_actor mapping) and use the
            // far-future expiry the guard tests use. Neither fact is read
            // by authorize_source; the owner gates decide on
            // modules/permissions/company/assignment facts.
            let scope_kind = actor.scope_kind.clone().unwrap_or_else(|| {
                if actor.department_id.is_some() {
                    "department".to_owned()
                } else if actor.branch_id.is_some() {
                    "branch".to_owned()
                } else {
                    "holding".to_owned()
                }
            });
            let context_actor = RecordContextActor {
                user_id: actor.user_id,
                holding_id: holding_id.clone(),
                company_id: actor.company_id,
                branch_id: actor.branch_id,
                department_id: actor.department_id,
                assignment_id: actor.assignment_id,
                assignment_version: actor.assignment_version,
                authority_revision: actor.authority_revision,
                role: actor.role,
                scope_kind,
                modules: actor.modules,
                permissions: actor.permissions,
                expires_at: actor.expires_at.unwrap_or(9_007_199_254_740_991),
                session_id: actor.session_id,
                identity_version: actor.identity_version,
                role_revision: actor.role_revision,
                hr_appointment_version: actor.hr_appointment_version,
                emergency_until: actor.emergency_until,
            };
            let mut guard = RecordsContextGuardImpl::new(pool.clone(), clock.clone());
            guard.authorize_source(&context_actor, module_id, id).await
        })
    }
}

#[derive(Clone)]
struct RecordsRegistryGuardImpl {
    pool: Option<DatabasePool>,
    clock: Option<Arc<dyn Clock + Send + Sync>>,
}

impl RecordsRegistryGuardImpl {
    fn new(pool: Option<DatabasePool>, clock: Option<Arc<dyn Clock + Send + Sync>>) -> Self {
        Self { pool, clock }
    }

    #[cfg(test)]
    fn probe_less() -> Self {
        Self {
            pool: None,
            clock: None,
        }
    }
}

impl RecordRegistryGuard for RecordsRegistryGuardImpl {
    type Error = BusinessError;

    fn authorize_module<'a>(
        &'a mut self,
        actor: &'a RecordContextActor,
        module_id: &'a str,
    ) -> erpx_records_server::public::record_registry::RecordRegistryFuture<'a, (), Self::Error>
    {
        Box::pin(async move {
            if !known_module(module_id) {
                Err(not_found())
            } else if actor.permits_module(module_id) {
                Ok(())
            } else {
                Err(module_forbidden())
            }
        })
    }

    fn row_visible<'a>(
        &'a mut self,
        actor: &'a RecordContextActor,
        row: &'a RecordRow,
    ) -> erpx_records_server::public::record_registry::RecordRegistryFuture<'a, bool, Self::Error>
    {
        Box::pin(async move {
            // Native-module rows have no unit in this read context: hide
            // them (the search partition exclusion) instead of failing the
            // whole page. Other rows run the field probe; a match fails
            // the read closed per the trait contract.
            if is_native_module(&row.module_id) {
                return Ok(false);
            }
            if !known_module(&row.module_id) || !actor.permits_module(&row.module_id) {
                return Ok(false);
            }
            field_record_gate(&self.pool, &row.module_id, &row.id).await?;
            if finance_purchase_denial(&self.pool, &self.clock, actor, &row.module_id).await?.is_some() {
                return Ok(false);
            }
            match talent_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match projects_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match procurement_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match learning_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match commerce_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match assets_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match followup_point_gate(&self.pool, &self.clock, actor, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match marketing_point_gate(&self.pool, &self.clock, actor, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match manufacturing_point_gate(&self.pool, &self.clock, actor, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match crm_point_gate(&self.pool, &self.clock, actor, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match quality_point_gate(&self.pool, &self.clock, actor, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match transfer_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match landed_point_gate(&self.pool, &self.clock, actor, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match count_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match legal_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match work_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match benefit_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match people_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match payroll_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => {}
                PointGate::Deny(_) => return Ok(false),
            }
            match workforce_point_gate(&self.pool, &self.clock, actor, &row.module_id, &row.id).await?
            {
                PointGate::Admit => Ok(true),
                PointGate::Deny(_) => Ok(false),
            }
        })
    }
}

pub(crate) fn records_actor(
    current: &AuthorizedWorkContext,
) -> Result<RecordContextActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(RecordContextActor {
        user_id: current.user_id().as_str().to_owned(),
        holding_id: current.holding_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        assignment_id: assignment.id.as_str().to_owned(),
        assignment_version: Some(assignment.version),
        authority_revision: Some(selected.revision()),
        role: assignment.role.clone(),
        scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding".to_owned(),
            WorkScopeKind::Branch => "branch".to_owned(),
            WorkScopeKind::Department => "department".to_owned(),
        },
        modules: current.modules().to_vec(),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: current.expires_at(),
        session_id: Some(current.session_id().as_str().to_owned()),
        identity_version: Some(current.command_iam_metadata().identity_version),
        role_revision: Some(current.command_iam_metadata().role_revision),
        hr_appointment_version: current.command_iam_metadata().hr_appointment_version,
        emergency_until: Some(current.command_iam_metadata().emergency_until),
    })
}

pub(crate) fn context_value(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "scopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

pub struct RecordsService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: RecordsConfiguration,
    clock: Arc<C>,
    pool: Option<DatabasePool>,
}

impl<C: Clock + Send + Sync + 'static> RecordsService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: RecordsConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            pool: None,
        }
    }

    /// Holding pool for guard owner probes (slice-1b plumbing; without it
    /// guards decide only the no-DB native-module branch).
    pub fn with_holding_pool(mut self, pool: DatabasePool) -> Self {
        self.pool = Some(pool);
        self
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: Some("records".into()),
            destination: "records".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        move || {
            let mut request = input()?;
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn context<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        module_id: String,
        record_id: String,
    ) -> Result<RecordsContextHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        let module_id_task = module_id.clone();
        let record_id_task = record_id.clone();
        let pool = self.pool.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let pool = pool.clone();
                    let module_id = module_id_task.clone();
                    let record_id = record_id_task.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = records_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgRecordContext::new(connection);
                        let mut guard = RecordsContextGuardImpl::new(pool, Some(clock.clone()));
                        let data = record_context(
                            &mut repository,
                            &mut guard,
                            &actor,
                            &module_id,
                            &record_id,
                            now,
                        )
                        .await?;
                        Ok(RecordsContextHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn details<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        module_id: String,
        record_id: String,
        page: u32,
    ) -> Result<RecordsDetailsHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        let pool = self.pool.clone();
        let page_text = page.to_string();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let pool = pool.clone();
                    let module_id = module_id.clone();
                    let record_id = record_id.clone();
                    let page_text = page_text.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = records_actor(current)?;
                        let now = clock.now().get();
                        let query =
                            RecordDetailsQuery::new(&module_id, &record_id, Some(&page_text))?;
                        let mut repository = PgRecordContext::new(connection);
                        let mut guard = RecordsContextGuardImpl::new(pool, Some(clock.clone()));
                        let data = record_details(&mut repository, &mut guard, &actor, &query, now)
                            .await?;
                        Ok(RecordsDetailsHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn registry<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: RecordsRegistryHttpCommand,
    ) -> Result<RecordsRegistryHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        let pool = self.pool.clone();
        let (is_page, module_id, section_id, q, cursor) = match command {
            RecordsRegistryHttpCommand::List {
                module_id,
                section_id,
            } => (false, module_id, section_id, None, None),
            RecordsRegistryHttpCommand::Page {
                module_id,
                section_id,
                q,
                cursor,
            } => (true, module_id, section_id, q, cursor),
            RecordsRegistryHttpCommand::Create { .. } => {
                return Err(unavailable().into());
            }
            RecordsRegistryHttpCommand::Update { .. } => {
                return Err(unavailable().into());
            }
            RecordsRegistryHttpCommand::Archive { .. } => {
                return Err(unavailable().into());
            }
            RecordsRegistryHttpCommand::Reference { .. } => {
                return Err(unavailable().into());
            }
            RecordsRegistryHttpCommand::Mention { .. }
            | RecordsRegistryHttpCommand::RequestSuggestion { .. }
            | RecordsRegistryHttpCommand::DecideSuggestion { .. } => {
                return Err(unavailable().into());
            }
            RecordsRegistryHttpCommand::Transition { .. } => {
                return Err(unavailable().into());
            }
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let pool = pool.clone();
                    let module_id = module_id.clone();
                    let section_id = section_id.clone();
                    let q = q.clone();
                    let cursor = cursor.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = records_actor(current)?;
                        let now = clock.now().get();
                        let mut repository = PgRecordRegistry::in_authorized_work(connection);
                        let mut guard =
                            RecordsRegistryGuardImpl::new(pool, Some(clock.clone()));
                        let data = if is_page {
                            let query = RegistryQuery::page(
                                &module_id,
                                &section_id,
                                q.as_deref(),
                                cursor.as_deref(),
                            )?;
                            let page = record_registry_page(
                                &mut repository,
                                &mut guard,
                                &actor,
                                &query,
                                now,
                            )
                            .await?;
                            page.to_wire()
                        } else {
                            let query = RegistryQuery::list(&module_id, &section_id)?;
                            let items = record_registry_list(
                                &mut repository,
                                &mut guard,
                                &actor,
                                &query,
                                now,
                            )
                            .await?;
                            Value::Array(items.iter().map(RecordView::to_wire).collect())
                        };
                        Ok(RecordsRegistryHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct RecordsBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    control: DatabasePool,
    service: Arc<RecordsService<C>>,
    command: Arc<crate::records_command::RecordsCommandService<C>>,
    read: Arc<records_read::RecordsReadService<C>>,
    preview: Arc<records_preview::RecordsPreviewService<C>>,
    ai: Arc<RequestAiService<C>>,
}

impl<C: Clock + Send + Sync + 'static> RecordsBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        control: DatabasePool,
        service: Arc<RecordsService<C>>,
        command: Arc<crate::records_command::RecordsCommandService<C>>,
        ai: Arc<RequestAiService<C>>,
    ) -> Self {
        let read = Arc::new(records_read::RecordsReadService::new(
            service.authorizer.clone(),
            service.configuration.clone(),
            service.clock.clone(),
        ));
        let preview = Arc::new(records_preview::RecordsPreviewService::new(
            service.authorizer.clone(),
            service.configuration.clone(),
            service.clock.clone(),
        ));
        Self {
            policy,
            scopes,
            control,
            service,
            command,
            read,
            preview,
            ai,
        }
    }

    /// Native employee-request draft save (create without an id, edit with one).
    /// The Account session and current context headers are verified here; the
    /// owner use case owns validation, policy, SQL and the command ledger.
    pub async fn save_employee_request(
        &self,
        headers: &HeaderMap,
        host: &str,
        request_id: Option<String>,
        input: erpx_records_server::public::employee_request_save::SaveEmployeeRequestInput,
    ) -> Result<(Value, Value), BusinessError> {
        let (proof, selection) = self.write_request(headers)?;
        let key = unique_request_header(headers, "idempotency-key")?
            .ok_or_else(|| {
                BusinessError::invalid(
                    "COMMAND_KEY_REQUIRED",
                    "Idempotency-Key is required.",
                )
            })?;
        let key = CommandKey::new(key).map_err(|_| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })?;
        let (data, context, _) = self
            .command
            .save_employee_request_with_context(
                host,
                proof,
                move || Ok(selection),
                request_id,
                input,
                key,
            )
            .await
            .map_err(business)?;
        let data = serde_json::from_str(data.as_str()).unwrap_or(Value::Null);
        Ok((data, context))
    }

    /// Apply one simple employee-request action on the native route.
    pub async fn act_employee_request(
        &self,
        headers: &HeaderMap,
        host: &str,
        request_id: String,
        input: crate::records_command::ActEmployeeRequestInput,
    ) -> Result<(Value, Value), BusinessError> {
        let (proof, selection) = self.write_request(headers)?;
        let key = unique_request_header(headers, "idempotency-key")?
            .ok_or_else(|| {
                BusinessError::invalid(
                    "COMMAND_KEY_REQUIRED",
                    "Idempotency-Key is required.",
                )
            })?;
        let key = CommandKey::new(key).map_err(|_| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })?;
        let (data, context, _) = if input.action == "repair" {
            self.command
                .repair_employee_request_with_context(
                    host,
                    proof,
                    move || Ok(selection),
                    request_id,
                    input,
                    key,
                )
                .await
                .map_err(business)?
        } else if crate::records_command::EMPLOYEE_REQUEST_DECISION_ACTIONS
            .contains(&input.action.as_str())
        {
            self.command
                .decide_employee_request_with_context(
                    host,
                    proof,
                    move || Ok(selection),
                    request_id,
                    input,
                    key,
                )
                .await
                .map_err(business)?
        } else if input.action == "submit" {
            self.command
                .submit_employee_request_with_context(
                    host,
                    proof,
                    move || Ok(selection),
                    request_id,
                    input,
                    key,
                )
                .await
                .map_err(business)?
        } else {
            self.command
                .act_employee_request_with_context(
                    host,
                    proof,
                    move || Ok(selection),
                    request_id,
                    input,
                    key,
                )
                .await
                .map_err(business)?
        };
        let data = serde_json::from_str(data.as_str()).unwrap_or(Value::Null);
        Ok((data, context))
    }

    /// Native employee-request detail read. The Account session and current
    /// workspace are verified here; the read slice owns visibility and SQL.
    pub async fn read_employee_request(
        &self,
        headers: &HeaderMap,
        host: &str,
        request_id: String,
    ) -> Result<(Value, Value), BusinessError> {
        let (proof, selection) = self.context_request(headers)?;
        self.read
            .detail(host, proof, move || Ok(selection), request_id)
            .await
            .map_err(business)
            .map(|response| (response.data, response.context))
    }

    /// Typed detail variant with explicit evidence/upload-policy options.
    pub async fn read_employee_request_variant(
        &self,
        headers: &HeaderMap,
        host: &str,
        request_id: String,
        options: crate::records_requests_http::DetailVariantInput,
    ) -> Result<(Value, Value), BusinessError> {
        let (proof, selection) = self.context_request(headers)?;
        self.read
            .detail_with_options(
                host,
                proof,
                move || Ok(selection),
                request_id,
                options.include_evidence,
                options.upload_policy,
            )
            .await
            .map_err(business)
            .map(|response| (response.data, response.context))
    }

    /// Native employee-request list read for the current authorized workspace.
    pub async fn list_employee_requests(
        &self,
        headers: &HeaderMap,
        host: &str,
    ) -> Result<(Value, Value), BusinessError> {
        let (proof, selection) = self.context_request(headers)?;
        self.read
            .list(host, proof, move || Ok(selection))
            .await
            .map_err(business)
            .map(|response| (response.data, response.context))
    }

    /// `POST /requests/{id}/override`. Deliberately un-gated: the caller holds
    /// only a Company scope and an id. The owner slice runs its own sqlx row
    /// read and reuses the act path's department-override port.
    pub async fn read_employee_request_override(
        &self,
        request_id: String,
        input: crate::records_override::EmployeeRequestOverrideInput,
    ) -> Result<(Value, Value), BusinessError> {
        let data = crate::records_override::read_override(self.control.clone(), &request_id, input)
            .await?;
        Ok((data, Value::Null))
    }

    /// `POST /requests/preview`. Read-only authority and the caller's current
    /// workspace are verified here; the preview slice composes the same owner
    /// facts as submit without writing a request or an approval route.
    pub async fn preview_employee_request(
        &self,
        headers: &HeaderMap,
        host: &str,
        request_id: Option<String>,
        input: erpx_records_server::public::employee_request_save::SaveEmployeeRequestInput,
    ) -> Result<(Value, Value), BusinessError> {
        let (proof, selection) = self.context_request(headers)?;
        self.preview
            .preview(
                host,
                proof,
                move || Ok(selection),
                request_id,
                input,
            )
            .await
            .map_err(business)
            .map(|response| (response.data, response.context))
    }

    /// `POST /requests/{id}/ai`. The Account session and current workspace are
    /// verified by the same mutating selector as draft save/act; the owner
    /// use case owns validation, IAM recheck and the command ledger.
    pub async fn queue_request_ai(
        &self,
        headers: &HeaderMap,
        host: &str,
        request_id: String,
        input: QueueRequestAiInput,
        key: String,
    ) -> Result<(Value, Value), BusinessError> {
        let (proof, selection) = self.write_request(headers)?;
        let key = CommandKey::new(key).map_err(|_| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })?;
        let (data, context, _) = self
            .ai
            .queue_request_ai_with_context(
                host,
                proof,
                move || Ok(selection),
                request_id.clone(),
                input,
                key,
            )
            .await
            .map_err(business)?;
        // The retained route ran runRequestAi inline for the Thai-hotel
        // simulation. The native drain is gated to the same resolved
        // deterministic provider; a failed drain is recorded on the proposal
        // by Records and never fails the already-accepted queue command.
        let _ = self.ai.drain_request_ai_for(&request_id).await;
        Ok((data, context))
    }

    /// `GET /requests/{id}/ai`. Read-only authority on the caller's Holding
    /// unit; the owner projection keeps the retained status response shape.
    pub async fn request_ai_status(
        &self,
        headers: &HeaderMap,
        host: &str,
        request_id: String,
    ) -> Result<(Value, Value), BusinessError> {
        let (proof, selection) = self.context_request(headers)?;
        self.ai
            .request_ai_status_with_context(host, proof, move || Ok(selection), request_id)
            .await
            .map_err(business)
    }

    fn write_request(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let company =
            unique_request_header(headers, "x-erpx-context-company")?.ok_or_else(scope)?;
        if company != self.service.company().as_str() {
            return Err(scope());
        }
        let assignment =
            unique_request_header(headers, "x-erpx-context-assignment")?.ok_or_else(scope)?;
        let revision: i64 = unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(scope)?
            .parse()
            .map_err(|_| scope())?;
        let assignment_version: i64 =
            unique_request_header(headers, "x-erpx-context-assignment-version")?
                .ok_or_else(scope)?
                .parse()
                .map_err(|_| scope())?;
        if !(1..=9_007_199_254_740_991).contains(&revision)
            || !(1..=9_007_199_254_740_991).contains(&assignment_version)
        {
            return Err(scope());
        }
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: Some(ExpectedWorkSelection {
                    revision,
                    assignment_id: AssignmentId::new(assignment)?,
                    assignment_version,
                }),
                mutation: true,
            },
        ))
    }

    fn captured_mutation(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, CapturedHoldingMutation), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            CapturedHoldingMutation::capture(headers, branch, department),
        ))
    }

    async fn execute_suggestion(
        &self,
        host: &str,
        headers: &HeaderMap,
        module_id: String,
        record_id: String,
        operation: SuggestionOperation,
        key: Option<CommandKey>,
    ) -> Result<RecordsRegistryHttpResponse, BusinessError> {
        let (proof, selected) = self.captured_mutation(headers)?;
        let (data, context) = self
            .command
            .suggestion_with_context(
                host,
                proof,
                move || selected.resolve(),
                crate::records_command::SuggestionRecordCommand {
                    module_id,
                    record_id,
                    operation,
                    key,
                },
            )
            .await
            .map_err(business)?;
        Ok(RecordsRegistryHttpResponse { data, context })
    }

    fn context_request(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let company =
            unique_request_header(headers, "x-erpx-context-company")?.ok_or_else(scope)?;
        let company_id = CompanyId::new(company).map_err(|_| scope())?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id,
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> RecordsContextHttpBackend for RecordsBackend<C> {
    fn execute<'a>(
        &'a self,
        request: RecordsContextHttpRequest<'a>,
    ) -> RecordsContextHttpFuture<'a, RecordsContextHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context_request(request.headers)?;
            let (module_id, record_id) = match &request.command {
                RecordsContextHttpCommand::Context {
                    module_id,
                    record_id,
                } => (module_id.clone(), record_id.clone()),
            };
            self.service
                .context(
                    request.host,
                    proof,
                    move || Ok(selection),
                    module_id,
                    record_id,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> RecordsDetailsHttpBackend for RecordsBackend<C> {
    fn execute<'a>(
        &'a self,
        request: RecordsDetailsHttpRequest<'a>,
    ) -> RecordsDetailsHttpFuture<'a, RecordsDetailsHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context_request(request.headers)?;
            let (module_id, record_id, page) = match &request.command {
                RecordsDetailsHttpCommand::Supplement {
                    module_id,
                    record_id,
                    page,
                } => (module_id.clone(), record_id.clone(), *page),
            };
            self.service
                .details(
                    request.host,
                    proof,
                    move || Ok(selection),
                    module_id,
                    record_id,
                    page,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> RecordsRegistryHttpBackend for RecordsBackend<C> {
    fn execute<'a>(
        &'a self,
        request: RecordsRegistryHttpRequest<'a>,
    ) -> RecordsRegistryHttpFuture<'a, RecordsRegistryHttpResponse> {
        Box::pin(async move {
            let command = match request.command {
                RecordsRegistryHttpCommand::RequestSuggestion {
                    module_id,
                    record_id,
                    input,
                    key,
                } => {
                    return self
                        .execute_suggestion(
                            request.host,
                            request.headers,
                            module_id,
                            record_id,
                            SuggestionOperation::Request {
                                field_key: input.field_key,
                            },
                            key,
                        )
                        .await;
                }
                RecordsRegistryHttpCommand::DecideSuggestion {
                    module_id,
                    record_id,
                    suggestion_id,
                    input,
                    key,
                } => {
                    return self.execute_suggestion(request.host, request.headers, module_id, record_id,
                        SuggestionOperation::Decide { suggestion_id, expected_version: input.expected_version, apply: input.action == erpx_records_server::public::record_social::SuggestionDecision::Apply }, key).await;
                }
                command => command,
            };
            if let RecordsRegistryHttpCommand::Mention {
                module_id,
                record_id,
                input,
                key,
            } = command
            {
                let (proof, selected) = self.captured_mutation(request.headers)?;
                let (data, context) = self
                    .command
                    .mention_with_context(
                        request.host,
                        proof,
                        move || selected.resolve(),
                        crate::records_command::MentionRecordCommand {
                            control: self.control.clone(),
                            module_id,
                            record_id,
                            mention: input,
                            key,
                        },
                    )
                    .await
                    .map_err(business)?;
                return Ok(RecordsRegistryHttpResponse { data, context });
            }
            let create = matches!(
                command,
                RecordsRegistryHttpCommand::Create { .. }
                    | RecordsRegistryHttpCommand::Update { .. }
                    | RecordsRegistryHttpCommand::Archive { .. }
                    | RecordsRegistryHttpCommand::Reference { .. }
                    | RecordsRegistryHttpCommand::Transition { .. }
            );
            let (proof, selection) = if create {
                self.write_request(request.headers)?
            } else {
                self.context_request(request.headers)?
            };
            match command {
                RecordsRegistryHttpCommand::Create {
                    module_id,
                    input,
                    key,
                } => {
                    let (_, context, view) = self
                        .command
                        .create_with_context(
                            request.host,
                            proof,
                            move || Ok(selection),
                            module_id,
                            input,
                            erpx_platform_shared_server::public::CommandKey::new(key)?,
                        )
                        .await
                        .map_err(business)?;
                    Ok(RecordsRegistryHttpResponse {
                        data: view,
                        context,
                    })
                }
                RecordsRegistryHttpCommand::Update {
                    module_id,
                    record_id,
                    input,
                    key,
                } => {
                    let (_, context, view) = self
                        .command
                        .update_with_context(
                            request.host,
                            proof,
                            move || Ok(selection),
                            crate::records_command::UpdateRecordCommand {
                                module_id,
                                record_id,
                                update: input,
                                key: erpx_platform_shared_server::public::CommandKey::new(key)?,
                            },
                        )
                        .await
                        .map_err(business)?;
                    Ok(RecordsRegistryHttpResponse {
                        data: view,
                        context,
                    })
                }
                RecordsRegistryHttpCommand::Archive {
                    module_id,
                    record_id,
                    input,
                    key,
                } => {
                    let (_, context, archived) = self
                        .command
                        .archive_with_context(
                            request.host,
                            proof,
                            move || Ok(selection),
                            crate::records_command::ArchiveRecordCommand {
                                module_id,
                                record_id,
                                archive: input,
                                key: erpx_platform_shared_server::public::CommandKey::new(key)?,
                            },
                        )
                        .await
                        .map_err(business)?;
                    Ok(RecordsRegistryHttpResponse {
                        data: archived,
                        context,
                    })
                }
                RecordsRegistryHttpCommand::Reference {
                    module_id,
                    record_id,
                    input,
                    key,
                } => {
                    let (_, context, reference) = self
                        .command
                        .reference_with_context(
                            request.host,
                            proof,
                            move || Ok(selection),
                            crate::records_command::ReferenceRecordCommand {
                                module_id,
                                record_id,
                                reference: input,
                                key: erpx_platform_shared_server::public::CommandKey::new(key)?,
                            },
                        )
                        .await
                        .map_err(business)?;
                    Ok(RecordsRegistryHttpResponse {
                        data: reference,
                        context,
                    })
                }
                RecordsRegistryHttpCommand::Transition {
                    module_id,
                    record_id,
                    input,
                    key,
                } => {
                    let (_, context, view) = self
                        .command
                        .transition_with_context(
                            request.host,
                            proof,
                            move || Ok(selection),
                            crate::records_command::TransitionRecordCommand {
                                module_id,
                                record_id,
                                transition: input,
                                key: erpx_platform_shared_server::public::CommandKey::new(key)?,
                            },
                        )
                        .await
                        .map_err(business)?;
                    Ok(RecordsRegistryHttpResponse {
                        data: view,
                        context,
                    })
                }
                command => self
                    .service
                    .registry(request.host, proof, move || Ok(selection), command)
                    .await
                    .map_err(business),
            }
        })
    }
}
impl<C: Clock + Send + Sync + 'static> crate::records_requests_http::RecordsRequestsBackend
    for RecordsBackend<C>
{
    fn save<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: Option<String>,
        input: erpx_records_server::public::employee_request_save::SaveEmployeeRequestInput,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move {
            self.save_employee_request(headers, host, request_id, input)
                .await
        })
    }

    fn act<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
        input: crate::records_command::ActEmployeeRequestInput,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move {
            self.act_employee_request(headers, host, request_id, input)
                .await
        })
    }

    fn detail<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move { self.read_employee_request(headers, host, request_id).await })
    }

    fn list<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move { self.list_employee_requests(headers, host).await })
    }

    fn preview<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: Option<String>,
        input: erpx_records_server::public::employee_request_save::SaveEmployeeRequestInput,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move {
            self.preview_employee_request(headers, host, request_id, input)
                .await
        })
    }

    fn ai_status<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move { self.request_ai_status(headers, host, request_id).await })
    }

    fn ai_queue<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
        input: QueueRequestAiInput,
        key: String,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move {
            self.queue_request_ai(headers, host, request_id, input, key)
                .await
        })
    }

    fn override_read<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a HeaderMap,
        request_id: String,
        input: crate::records_override::EmployeeRequestOverrideInput,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move { self.read_employee_request_override(request_id, input).await })
    }

    fn detail_variant<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        request_id: String,
        input: crate::records_requests_http::DetailVariantInput,
    ) -> crate::records_requests_http::RecordsRequestsFuture<'a> {
        Box::pin(async move {
            self.read_employee_request_variant(headers, host, request_id, input)
                .await
        })
    }
}

#[cfg(test)]
mod guard_tests {
    use super::*;
    use erpx_records_server::public::record_context::RecordContextGuard;
    use erpx_records_server::public::record_registry::RecordRegistryGuard;

    fn block<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    fn actor(modules: &[&str]) -> RecordContextActor {
        RecordContextActor {
            user_id: "user-1".into(),
            holding_id: "company".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-1".into(),
            assignment_version: Some(1),
            authority_revision: Some(1),
            role: "member".into(),
            scope_kind: "holding".into(),
            modules: modules.iter().map(|value| (*value).into()).collect(),
            permissions: vec!["records.read".into()],
            expires_at: 9_007_199_254_740_991,
            session_id: None,
            identity_version: None,
            role_revision: None,
            hr_appointment_version: None,
            emergency_until: None,
        }
    }

    fn row(module_id: &str) -> RecordRow {
        RecordRow {
            module_id: module_id.into(),
            id: "record-1".into(),
            section_id: "main".into(),
            title: "Record".into(),
            description: String::new(),
            status: "active".into(),
            fields_json: "[]".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            version: 1,
            created_by: "user-1".into(),
            updated_at: 1,
        }
    }

    #[test]
    fn owner_module_guards_hide_foreign_references_and_rows() {
        let member = actor(&["projects"]);
        let mut context = RecordsContextGuardImpl::probe_less();
        assert!(block(context.authorize_source(&member, "projects", "record-1")).is_ok());
        assert!(block(context.authorize_source(&member, "finance", "record-1")).is_err());
        assert!(block(context.target_visible(&member, "projects", "record-1")).unwrap());
        assert!(!block(context.target_visible(&member, "finance", "record-1")).unwrap());
        let mut registry = RecordsRegistryGuardImpl::probe_less();
        assert!(block(registry.authorize_module(&member, "projects")).is_ok());
        assert!(block(registry.authorize_module(&member, "finance")).is_err());
        assert!(block(registry.row_visible(&member, &row("projects"))).unwrap());
        assert!(!block(registry.row_visible(&member, &row("finance"))).unwrap());

        // Unknown module: 404 even when the actor lists it (TS assertModule
        // order — known-module check precedes permission/module access),
        // and unknown targets/rows stay hidden.
        let stranger = actor(&["nope-not-a-module"]);
        assert_eq!(
            block(context.authorize_source(&stranger, "nope-not-a-module", "record-1"))
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
        assert!(!block(context.target_visible(&stranger, "nope-not-a-module", "record-1")).unwrap());
        assert_eq!(
            block(registry.authorize_module(&stranger, "nope-not-a-module"))
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
        assert!(!block(registry.row_visible(&stranger, &row("nope-not-a-module"))).unwrap());

        // Field-service native module (slice-1b): direct reads fail closed
        // with the retained 503 even without a pool; registry rows for the
        // native module are hidden instead of failing the page.
        let field_actor = actor(&["field_service"]);
        assert_eq!(
            block(context.authorize_source(&field_actor, "field_service", "record-1"))
                .unwrap_err()
                .code,
            "FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED"
        );
        assert_eq!(
            block(context.target_visible(&field_actor, "field_service", "record-1"))
                .unwrap_err()
                .code,
            "FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED"
        );
        assert!(!block(registry.row_visible(&field_actor, &row("field_service"))).unwrap());
    }
}
