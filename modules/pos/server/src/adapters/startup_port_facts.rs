//! Production PostgreSQL port facts for the POS startup triple (D5).
//!
//! Owner-local successor of every retained TS port the three startup
//! assemblers still lacked a production binding for: read leases, the
//! queued-command authority re-read, the production-module gate, the
//! enforced Commercial purchases, one [`PgStartupWorkspacePorts`] impl
//! of the workspace trait, and the Finance/Commerce posting-state fact
//! groups (POS-local mirrors; composition binds the finance/commerce
//! traits onto these functions and copies the mirror fields 1:1 — see
//! the lane report for the exact lines).
//!
//! SQL provenance (byte twins, `?` renumbered to `$n` in order):
//! lock kinds from the Commerce/Inventory lock-plan JSON registries,
//! the Finance lock registry, the POS lock plans, the Identity queued
//! lock plan plus the Organization/People queued lock texts, the PMS
//! scheduled-feature lock and the Platform Administration release lock;
//! purchase facts from the Commercial `purchase.facts` owner read;
//! queued-authority plans and the IAM load from the Identity control
//! read registry; rollout-active fragments from the PMS dynamic read
//! registry; document/history/settings-image/approved-defaults texts
//! from the Finance/Commerce read registries (the verified $n twins
//! already carried by composition); the POS source state through this
//! owner's `read_tail_r34_reads::sql` catalogue entry;
//! the mapping row reuses `MAPPING_SQL` from
//! [`super::startup_workspace_facts`].
//!
//! Divergences recorded (same classes the assemblers already accept):
//! nested `authority`/`iam` objects serialize via `serde_json` map
//! order; the purchase revision tuple sort is byte order on the
//! rendered JSON strings instead of TS `localeCompare`/ICU collation;
//! the production-module engineering attestation predicate is not
//! rebuilt here — when the attestation env shape is present the gate
//! fails closed as unavailable instead of evaluating it.

use crate::adapters::native_pos_lock_sql::{STARTUP_SOURCES, lock_plan};
use crate::adapters::read_tail_r34_reads::{STARTUP_SOURCE_STATE, sql as registry_sql};
use crate::adapters::startup_workspace_facts::{
    EFFECTIVE_SALES_DEFAULTS_SQL, EFFECTIVE_SETTINGS_IMAGE_SQL, MAPPING_SQL, bootstrap_refs,
    finance_master_source, master_choices, organization_nodes, row_value, startup_facts,
};
use crate::application::startup_workspace::{
    CAPABILITIES, MasterChoices, PurchasedAccess, PurchasedAccesses, StartupRole,
    StartupWorkspaceActor, StartupWorkspaceFuture, StartupWorkspacePorts, WorkspaceFacts,
};
use crate::domain::startup::PostingConfiguration;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_FACTS_UNAVAILABLE",
        "The native POS startup reader is unavailable.",
    )
}

fn queued_changed(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED", message)
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

/// Renumber registry `?` markers to `$1..$n` in placeholder order (the
/// PMS/Identity precedent). Registry texts carry no literal `?`.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn boolean(row: &sqlx::postgres::PgRow, column: &str) -> Result<bool, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get(column).map_err(|_| unavailable())
}

/// `packageWriterFence` (`companyPurchaseReadLocks[0]`, read branch).
pub const WRITER_FENCE_SQL: &str = "LOCK TABLE company_package_grants IN ROW EXCLUSIVE MODE";
/// `commerce_lock_setup_share` (workspace master-choice leases).
pub const COMMERCE_SETUP_SHARE_SQL: &str =
    "LOCK TABLE commerce_settings,commerce_products,commerce_warehouses IN SHARE MODE";
/// `commerce_lock_posting_sources_share` (finance/commerce POS leases).
pub const COMMERCE_POSTING_SHARE_SQL: &str = "LOCK TABLE commerce_settings,commerce_orders,commerce_order_lines,commerce_fulfillments,commerce_fulfillment_lines,commerce_goods_valuations,commerce_stock_moves,commerce_stock,commerce_warehouses,commerce_products IN SHARE MODE";
/// `inventory_lock_posting_stock_sources`.
pub const INVENTORY_POSTING_SHARE_SQL: &str =
    "LOCK TABLE inventory_counts,inventory_ledger,inventory_lot_balances IN SHARE MODE";
/// `finance_lock_posting_setup_read_share`.
pub const FINANCE_POSTING_READ_SQL: &str = "LOCK TABLE finance_charts,finance_accounts,finance_sales_defaults,finance_periods,finance_book_postings,finance_invoices,finance_invoice_line_versions,finance_allocations,finance_payments,finance_payment_reversals,finance_customer_receipts,finance_journals,finance_journal_lines,finance_financial_events,company_money_settings,company_currency_scales,company_fx_rates,money_transaction_snapshots IN SHARE MODE";
/// `pc_lock_queued_authority_share` (Identity).
pub const QUEUED_IDENTITY_SHARE_SQL: &str = "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,active_work_contexts,iam_access_subjects,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE";
/// Organization legacy-authority lock (queued step 2).
pub const QUEUED_ORG_SHARE_SQL: &str =
    "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE";
/// People queued-authority lock (queued step 3).
pub const QUEUED_PEOPLE_SHARE_SQL: &str = "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE";
/// `pms_lock_scheduled_feature_sources` (production only).
pub const SCHEDULED_ROLLOUT_SQL: &str = "LOCK TABLE company_feature_rollouts IN SHARE MODE";
/// `pl_lock_scheduled_release_sources` (production only).
pub const SCHEDULED_RELEASE_SQL: &str = "LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_revisions,company_legal_release_revisions,engineering_verification_contexts IN SHARE MODE";

async fn lock_all(c: &mut PgConnection, statements: &[&str]) -> Result<(), BusinessError> {
    for statement in statements {
        sqlx::query(sqlx::AssertSqlSafe(*statement))
            .execute(&mut *c)
            .await
            .map_err(|_| unavailable())?;
    }
    Ok(())
}

fn pos_sources_sql() -> Result<&'static str, BusinessError> {
    lock_plan(STARTUP_SOURCES).ok_or_else(unavailable)
}

/// TS `lockQueuedCommandAuthority`: identity, organization, people.
async fn lock_queued(c: &mut PgConnection) -> Result<(), BusinessError> {
    lock_all(
        c,
        &[
            QUEUED_IDENTITY_SHARE_SQL,
            QUEUED_ORG_SHARE_SQL,
            QUEUED_PEOPLE_SHARE_SQL,
        ],
    )
    .await
}

/// TS `lockScheduledFeatureSources`: no-op outside production.
async fn lock_scheduled(c: &mut PgConnection, production: bool) -> Result<(), BusinessError> {
    if production {
        lock_all(c, &[SCHEDULED_ROLLOUT_SQL, SCHEDULED_RELEASE_SQL]).await?;
    }
    Ok(())
}

fn in_production() -> bool {
    std::env::var("NODE_ENV").ok().as_deref() == Some("production")
}

/// Workspace read leases in TS order (`startup.ts:35-36`): purchase
/// fence, Commerce setup share, POS startup sources, Finance posting
/// read share, then queued-authority and scheduled-feature locks.
pub async fn acquire_workspace_leases(c: &mut PgConnection) -> Result<(), BusinessError> {
    let mode = finance_facts_mode()?;
    let pos = pos_sources_sql()?;
    let mut statements = vec![WRITER_FENCE_SQL, COMMERCE_SETUP_SHARE_SQL, pos];
    if mode == FinanceFactsMode::LegacySharedDb {
        statements.push(FINANCE_POSTING_READ_SQL);
    }
    lock_all(c, &statements).await?;
    lock_queued(c).await?;
    lock_scheduled(c, in_production()).await
}

/// Finance/Commerce POS read leases in TS order
/// (`leases(database, companyId)`, no kind): purchase fence, Commerce
/// posting share, POS startup sources, Inventory posting share,
/// Finance posting read share, then queued/scheduled locks. The
/// Company bind only scopes the unused purchase lock tail in TS.
pub async fn acquire_read_leases(c: &mut PgConnection) -> Result<(), BusinessError> {
    let mode = finance_facts_mode()?;
    let pos = pos_sources_sql()?;
    lock_all(c, &[WRITER_FENCE_SQL]).await?;
    let mut statements = vec![
        COMMERCE_POSTING_SHARE_SQL,
        pos,
        INVENTORY_POSTING_SHARE_SQL,
    ];
    if mode == FinanceFactsMode::LegacySharedDb {
        statements.push(FINANCE_POSTING_READ_SQL);
    }
    lock_all(c, &statements).await?;
    lock_queued(c).await?;
    lock_scheduled(c, in_production()).await
}

// ---------------------------------------------------------------------------
// Production-module gate (PMS `assertProductionModuleEnabled` mirror
// for the closed `pos`/`inventory`/`finance` set).
// ---------------------------------------------------------------------------

/// Built-artifact rollout-active fragment (`__PMS_RELEASE__` slot),
/// verbatim from the PMS dynamic read registry.
pub const ROLLOUT_ACTIVE_SQL: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;
/// Unbuilt-artifact rollout-active fragment (this checkout's shape).
pub const ROLLOUT_ACTIVE_UNBUILT_SQL: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)"#;

/// `pms_rd_rollout_active` head; the fragment follows verbatim.
pub const ROLLOUT_ACTIVE_HEAD_SQL: &str =
    "SELECT 1 FROM company_feature_rollouts f WHERE company_id=$1 AND module_id=$2 AND ";

fn release_version() -> String {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .clone()
}

fn rollout_fragment() -> String {
    let version = release_version();
    if version == "unbuilt" {
        ROLLOUT_ACTIVE_UNBUILT_SQL.to_owned()
    } else {
        ROLLOUT_ACTIVE_SQL.replace("__PMS_RELEASE__", &version)
    }
}

/// Release-scope membership (`productionScope.modules` + legal):
/// the three startup features are all release modules.
fn is_release_module(module: &str) -> bool {
    matches!(
        module,
        "organization"
            | "identity_access"
            | "people_payroll"
            | "operations"
            | "procurement"
            | "inventory"
            | "finance"
            | "pos"
            | "pms"
            | "crm"
            | "marketing"
            | "collaboration"
            | "legal"
    )
}

/// Engineering-attestation env presence gates (Platform
/// Administration `engineering_verification_context` first block):
/// a 12-hex run token, local environment, the 3104 simulation port,
/// and the gateway or child-service shape. The sealed predicate
/// itself is owner machinery this mirror does not rebuild.
fn attestation_present() -> bool {
    let run = std::env::var("ERPX_ENGINEERING_VERIFICATION_RUN").unwrap_or_default();
    let hex12 = run.chars().count() == 12 && run.bytes().all(|b| b.is_ascii_hexdigit());
    let gateway = std::env::var("PORT").ok().as_deref() == Some("3104");
    let child = std::env::var("NODE_ENV").ok().as_deref() == Some("production")
        && std::env::var("ERPX_PRODUCT_ENVIRONMENT").ok().as_deref() == Some("development")
        && std::env::var("PORT").ok().as_deref() == Some("3213")
        && std::env::var("ERPX_APP_ID").ok().as_deref() == Some("service")
        && std::env::var("ERPX_APP_PORT").ok().as_deref() == Some("3213")
        && std::env::var("HOSTNAME").ok().as_deref() == Some("127.0.0.1");
    hex12
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() == Some("local")
        && std::env::var("ERPX_BROWSER_SIMULATION_PORT")
            .ok()
            .as_deref()
            == Some("3104")
        && (gateway || child)
}

fn feature_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

/// PMS production gate for `pos`, `inventory`, `finance` in order:
/// non-production passes without SQL; production requires the
/// rollout-active row per feature (403 `FEATURE_COMING_SOON`).
/// The attestation-present profile fails closed (see module doc).
pub async fn assert_production_modules(
    c: &mut PgConnection,
    company: &str,
) -> Result<(), BusinessError> {
    if !in_production() {
        return Ok(());
    }
    if attestation_present() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PMS_NATIVE_READ_UNAVAILABLE",
            "The native PMS read service is unavailable.",
        ));
    }
    let head = format!("{ROLLOUT_ACTIVE_HEAD_SQL}{}", rollout_fragment());
    for module in ["pos", "inventory", "finance"] {
        if !is_release_module(module) {
            return Err(feature_error(
                "FEATURE_COMING_SOON",
                "This feature is outside the approved release scopes",
            ));
        }
        let active = sqlx::query(sqlx::AssertSqlSafe(head.clone()))
            .bind(company)
            .bind(module)
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| unavailable())?;
        if active.is_none() {
            return Err(feature_error(
                "FEATURE_COMING_SOON",
                "This company has not activated this workflow for the pilot",
            ));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Enforced Commercial purchases (TS `readPurchasedAccesses` /
// `checkPurchasedCapability`, mode `enforced`, over the
// `purchase.facts` owner read).
// ---------------------------------------------------------------------------

/// `purchase.facts` owner read, `?` renumbered: binds
/// `[company_id, company_id]`, returns `grants`/`history` JSON text.
pub const PURCHASE_FACTS_SQL: &str = "SELECT COALESCE((SELECT jsonb_agg(to_jsonb(g) ORDER BY package_id) FROM company_package_grants g WHERE company_id=$1),'[]'::jsonb)::text grants,COALESCE((SELECT jsonb_agg(to_jsonb(h) ORDER BY package_id,package_version) FROM company_package_history_rights h WHERE company_id=$2),'[]'::jsonb)::text history";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct GrantFacts {
    pub company_id: String,
    pub package_id: String,
    pub package_version: i64,
    pub state: String,
    pub starts_at: i64,
    pub ends_at: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct HistoryFacts {
    pub company_id: String,
    pub package_id: String,
    pub package_version: i64,
    pub source_grant_version: i64,
    pub source_event_id: String,
    pub retained_at: i64,
}

/// One enforced access verdict over the three startup capabilities.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PurchasedAccessFull {
    pub history: bool,
    pub new_work: bool,
    pub settle_existing: bool,
    pub revision: String,
    pub history_code: &'static str,
    pub new_work_code: &'static str,
    pub settle_code: &'static str,
}

const FOUNDATION: [&str; 6] = [
    "foundation.identity",
    "foundation.organization",
    "foundation.files",
    "foundation.audit",
    "foundation.approvals",
    "foundation.notifications",
];

struct PkgDef {
    visible: &'static [&'static str],
    included: &'static [&'static str],
    /// Single dependency package id (`""` = none; addons carry one).
    dep: &'static str,
}

/// Retained package catalogue (`domain/packages.ts`), closed copy:
/// every base package (foundation included) and addon at version 1.
fn package_definition(id: &str, version: i64) -> Option<PkgDef> {
    if version != 1 {
        return None;
    }
    let base = |visible: &'static [&'static str], included: &'static [&'static str]| -> PkgDef {
        PkgDef {
            visible,
            included,
            dep: "",
        }
    };
    let addon = |visible: &'static [&'static str], dep: &'static str| PkgDef {
        visible,
        included: &[],
        dep,
    };
    Some(match id {
        "work" => base(
            &[
                "work.today",
                "work.actions",
                "work.calendar",
                "work.handbook",
            ],
            &FOUNDATION,
        ),
        "pos" => base(
            &["pos.sales", "pos.payments", "pos.refunds", "pos.shifts"],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "inventory.stock-core",
                "finance.pos-posting",
            ],
        ),
        "pms" => base(
            &[
                "pms.reservations",
                "pms.front-desk",
                "pms.rooms",
                "pms.housekeeping",
                "pms.guest-accounts",
                "pms.night-audit",
            ],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "inventory.stock-core",
                "finance.hotel-posting",
            ],
        ),
        "finance" => base(
            &[
                "finance.accounting",
                "finance.receivables",
                "finance.payables",
                "finance.banking",
                "finance.tax",
                "finance.close",
            ],
            &FOUNDATION,
        ),
        "people" => base(&["people.directory", "people.lifecycle"], &FOUNDATION),
        "sales" => base(
            &[
                "sales.crm",
                "sales.customers",
                "sales.quotes",
                "sales.orders",
            ],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "inventory.stock-core",
                "finance.sales-posting",
            ],
        ),
        "supply" => base(
            &[
                "supply.purchasing",
                "supply.receiving",
                "supply.stock",
                "supply.transfers",
                "supply.counts",
            ],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "finance.inventory-valuation",
            ],
        ),
        "assets" => base(
            &[
                "assets.register",
                "assets.custody",
                "assets.maintenance",
                "assets.downtime",
            ],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "finance.asset-recognition",
                "finance.asset-disposal",
            ],
        ),
        "projects" => base(
            &[
                "projects.wbs",
                "projects.tasks",
                "projects.board",
                "projects.time",
                "projects.handover",
            ],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "people.worker-reference",
            ],
        ),
        "recruit" => base(
            &[
                "recruit.positions",
                "recruit.candidates",
                "recruit.applications",
                "recruit.offers",
            ],
            &FOUNDATION,
        ),
        "learn" => base(
            &[
                "learn.courses",
                "learn.assignments",
                "learn.results",
                "learn.certificates",
            ],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "people.learner-reference",
            ],
        ),
        "support" => base(
            &[
                "support.tickets",
                "support.sla",
                "support.incidents",
                "support.evidence",
            ],
            &FOUNDATION,
        ),
        "service" => base(
            &[
                "service.agreements",
                "service.orders",
                "service.dispatch",
                "service.visits",
                "service.billing",
            ],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "support.source-ticket",
                "finance.service-invoice",
            ],
        ),
        "legal" => base(
            &[
                "legal.contracts",
                "legal.documents",
                "legal.matters",
                "legal.obligations",
                "legal.access",
            ],
            &FOUNDATION,
        ),
        "manufacturing" => base(
            &[
                "manufacturing.bom",
                "manufacturing.materials",
                "manufacturing.execution",
                "manufacturing.quality",
                "manufacturing.costs",
            ],
            &[
                "foundation.identity",
                "foundation.organization",
                "foundation.files",
                "foundation.audit",
                "foundation.approvals",
                "foundation.notifications",
                "planning.basic",
                "quality.production",
                "inventory.stock-core",
                "finance.production-costing",
            ],
        ),
        "work-social" => addon(&["work.social"], "work"),
        "work-messages" => addon(&["work.messages"], "work"),
        "work-routines" => addon(&["work.advanced-routines"], "work"),
        "pos-restaurant" => addon(&["pos.restaurant", "pos.kitchen"], "pos"),
        "pos-hotel-charge" => addon(&["pos.hotel-charge"], "pos"),
        "pms-minibar-linen" => addon(&["pms.minibar", "pms.linen"], "pms"),
        "finance-advanced" => addon(&["finance.advanced"], "finance"),
        "people-workforce" => addon(&["people.workforce"], "people"),
        "people-payroll" => addon(&["people.payroll"], "people"),
        "people-expenses" => addon(&["people.expenses"], "people"),
        "people-performance" => addon(&["people.performance"], "people"),
        "people-benefits" => addon(&["people.benefits"], "people"),
        "sales-marketing" => addon(&["sales.marketing"], "sales"),
        "sales-ecommerce" => addon(&["sales.ecommerce"], "sales"),
        "sales-portal" => addon(&["sales.portal"], "sales"),
        "supply-quality" => addon(&["supply.quality"], "supply"),
        "supply-advanced" => addon(&["supply.advanced-inventory"], "supply"),
        "assets-preventive" => addon(&["assets.preventive"], "assets"),
        "assets-parts-costs" => addon(&["assets.parts-costs"], "assets"),
        "projects-costs" => addon(&["projects.costs"], "projects"),
        "support-portal" => addon(&["support.portal"], "support"),
        "service-parts-assets" => addon(&["service.parts-assets"], "service"),
        "manufacturing-mrp" => addon(&["planning.advanced-mrp"], "manufacturing"),
        _ => return None,
    })
}

fn provides(def: &PkgDef, capability: &str) -> bool {
    def.visible.contains(&capability) || def.included.contains(&capability)
}

const PURPOSES: [&str; 3] = ["new-work", "settle-existing", "history"];

/// TS `purchasedCapability` (enforced decisions; `now` = `Date.now()`).
/// Returns `(allowed, code)` exactly as the retained domain decides.
fn purchased_capability(
    grants: &[GrantFacts],
    company: &str,
    capability: &str,
    purpose: &str,
    now: i64,
    history: &[HistoryFacts],
) -> (bool, &'static str) {
    let scoped: Vec<&GrantFacts> = grants
        .iter()
        .filter(|g| g.company_id == company && g.starts_at <= now)
        .collect();
    if purpose == "history" {
        let retained: Vec<&HistoryFacts> = history
            .iter()
            .filter(|r| {
                r.company_id == company
                    && r.retained_at <= now
                    && (0..=9_007_199_254_740_991).contains(&r.retained_at)
                    && r.source_grant_version > 0
                    && r.source_grant_version <= 9_007_199_254_740_991
                    && !r.source_event_id.is_empty()
            })
            .collect();
        let mut sources: Vec<(&str, i64)> = scoped
            .iter()
            .filter(|g| g.state != "inactive")
            .map(|g| (g.package_id.as_str(), g.package_version))
            .collect();
        sources.extend(
            retained
                .iter()
                .map(|r| (r.package_id.as_str(), r.package_version)),
        );
        let mut denial = "PACKAGE_REQUIRED";
        for (package_id, version) in &sources {
            let Some(def) = package_definition(package_id, *version) else {
                continue;
            };
            if !provides(&def, capability) {
                continue;
            }
            if !def.dep.is_empty()
                && !sources.iter().any(|(parent, parent_version)| {
                    *parent == def.dep && package_definition(parent, *parent_version).is_some()
                })
            {
                denial = "DEPENDENCY_REQUIRED";
                continue;
            }
            return (true, "GRANTED");
        }
        return (false, denial);
    }
    let usable = |g: &GrantFacts| g.state == "active" && g.ends_at.is_none_or(|end| end > now);
    let mut denial = "PACKAGE_REQUIRED";
    for grant in scoped.iter().filter_map(|g| {
        let def = package_definition(&g.package_id, g.package_version)?;
        provides(&def, capability).then_some((*g, def))
    }) {
        let (grant, def) = grant;
        if !usable(grant) && purpose == "new-work" {
            denial = if grant.state == "inactive" {
                "PACKAGE_INACTIVE"
            } else {
                "PACKAGE_DRAINING"
            };
            continue;
        }
        if grant.state == "inactive" {
            denial = "PACKAGE_INACTIVE";
            continue;
        }
        if !def.dep.is_empty()
            && !scoped.iter().any(|parent| {
                parent.package_id == def.dep
                    && package_definition(&parent.package_id, parent.package_version).is_some()
                    && (if purpose == "new-work" {
                        usable(parent)
                    } else {
                        parent.state != "inactive"
                    })
            })
        {
            denial = "DEPENDENCY_REQUIRED";
            continue;
        }
        return (true, "GRANTED");
    }
    (false, denial)
}

/// TS `capabilityRevisionSource`. Tuple sort is byte order on the
/// rendered JSON strings (see module divergence note).
fn capability_revision_source(
    company: &str,
    grants: &[GrantFacts],
    history: &[HistoryFacts],
    now: i64,
) -> String {
    let mut rows: Vec<String> = grants
        .iter()
        .filter(|g| g.company_id == company)
        .map(|g| {
            let phase = if g.starts_at > now {
                "future"
            } else if g.ends_at.is_some_and(|end| end <= now) {
                "expired"
            } else {
                "current"
            };
            let ends = g
                .ends_at
                .map_or_else(|| "null".to_owned(), |v| v.to_string());
            format!(
                "[{},{},{},{},{},{},{}]",
                json_str(&g.package_id),
                g.package_version,
                g.version,
                json_str(&g.state),
                g.starts_at,
                ends,
                json_str(phase)
            )
        })
        .collect();
    rows.sort();
    let mut rights: Vec<String> = history
        .iter()
        .filter(|r| r.company_id == company)
        .map(|r| {
            let phase = if r.retained_at > now {
                "future"
            } else {
                "retained"
            };
            format!(
                "[{},{},{},{},{},{}]",
                json_str(&r.package_id),
                r.package_version,
                r.source_grant_version,
                json_str(&r.source_event_id),
                r.retained_at,
                json_str(phase)
            )
        })
        .collect();
    rights.sort();
    format!(
        "{{\"companyId\":{},\"grants\":[{}],\"history\":[{}]}}",
        json_str(company),
        rows.join(","),
        rights.join(",")
    )
}

/// SHA-256 hex of [`capability_revision_source`] (TS revision).
fn capability_revision(
    company: &str,
    grants: &[GrantFacts],
    history: &[HistoryFacts],
    now: i64,
) -> String {
    let source = capability_revision_source(company, grants, history, now);
    let digest = Sha256::digest(source.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

async fn purchase_facts(
    c: &mut PgConnection,
    company: &str,
) -> Result<(Vec<GrantFacts>, Vec<HistoryFacts>), BusinessError> {
    let row = sqlx::query(PURCHASE_FACTS_SQL)
        .bind(company)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    let grants_text = text(&row, "grants")?;
    let history_text = text(&row, "history")?;
    let grants: Vec<GrantFacts> = serde_json::from_str(&grants_text).map_err(|_| unavailable())?;
    let history: Vec<HistoryFacts> =
        serde_json::from_str(&history_text).map_err(|_| unavailable())?;
    Ok((grants, history))
}

/// Enforced `readPurchasedAccesses` for `caps` in order (binds are
/// issued once; TS shares one snapshot per call).
pub async fn read_purchased_accesses(
    c: &mut PgConnection,
    company: &str,
    caps: &[&str],
) -> Result<Vec<PurchasedAccessFull>, BusinessError> {
    let (grants, history) = purchase_facts(c, company).await?;
    let now = now_ms();
    let revision = capability_revision(company, &grants, &history, now);
    let mut out = Vec::with_capacity(caps.len());
    for capability in caps {
        let mut verdicts = [(false, "PACKAGE_REQUIRED"); 3];
        for (index, purpose) in PURPOSES.iter().enumerate() {
            verdicts[index] =
                purchased_capability(&grants, company, capability, purpose, now, &history);
        }
        out.push(PurchasedAccessFull {
            history: verdicts[2].0,
            new_work: verdicts[0].0,
            settle_existing: verdicts[1].0,
            revision: revision.clone(),
            history_code: verdicts[2].1,
            new_work_code: verdicts[0].1,
            settle_code: verdicts[1].1,
        });
    }
    Ok(out)
}

/// Enforced `checkPurchasedCapability`: re-reads facts, then throws
/// the first denial as 403 with the decision code (TS order).
pub async fn check_purchased_capability(
    c: &mut PgConnection,
    company: &str,
    capability: &str,
    purpose: &str,
) -> Result<(), BusinessError> {
    let (grants, history) = purchase_facts(c, company).await?;
    let (allowed, code) =
        purchased_capability(&grants, company, capability, purpose, now_ms(), &history);
    if allowed {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            code,
            "This package does not permit the requested work.",
        ))
    }
}

/// Workspace enforced purchase set for [`CAPABILITIES`].
pub async fn read_workspace_purchases(
    c: &mut PgConnection,
    company: &str,
) -> Result<PurchasedAccesses, BusinessError> {
    let facts = read_purchased_accesses(c, company, &CAPABILITIES).await?;
    let take = |index: usize| -> Result<PurchasedAccess, BusinessError> {
        let fact = facts.get(index).ok_or_else(unavailable)?;
        Ok(PurchasedAccess {
            history: fact.history,
            new_work: fact.new_work,
            revision: fact.revision.clone(),
        })
    };
    Ok(PurchasedAccesses {
        pos_sales: take(0)?,
        inventory_stock_core: take(1)?,
        finance_pos_posting: take(2)?,
    })
}

/// Workspace `history` drift recheck (TS order, throws on denial).
pub async fn check_workspace_purchases(
    c: &mut PgConnection,
    company: &str,
) -> Result<(), BusinessError> {
    for capability in CAPABILITIES {
        check_purchased_capability(c, company, capability, "history").await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Queued-command authority (TS `requireQueuedCommandAuthority`
// permission branch; Identity control-read plans, renumbered).
// ---------------------------------------------------------------------------

/// `pc_queued_permission_authority` binds `[assignment, user, role,
/// permission, user, session?, queued_version?, assignment,
/// queued_version?, company, branch?, department?]`.
pub const QUEUED_PERMISSION_SQL: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=queued_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,?)
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=queued_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=queued_scope.department_id)) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.company_id=queued_scope.company_id AND r.user_id=? AND r.session_id=?) AND (?::bigint IS NULL OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=?)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) queued_scope"#;
/// `pc_workflow_active_context` binds `[session_id, company_id]`.
pub const WORKFLOW_ACTIVE_CONTEXT_SQL: &str = "SELECT revision,assignment_id,assignment_version FROM active_work_contexts WHERE session_id=? AND company_id=?";
/// `pc_workflow_active_grant` binds `[session, company, user, assignment,
/// user, role, assignment_version, now, now, now]`.
pub const WORKFLOW_ACTIVE_GRANT_SQL: &str = "SELECT 1 FROM assignments a JOIN active_work_contexts c ON c.assignment_id=a.id WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND a.id=? AND a.user_id=? AND a.role=? AND a.version=? AND a.revoked_at IS NULL AND a.valid_from<=? AND a.valid_until>? AND c.expires_at>?";
/// `pc_queued_assignment_version` binds `[assignment, company, user, role]`.
pub const QUEUED_ASSIGNMENT_VERSION_SQL: &str =
    "SELECT version FROM assignments WHERE id=? AND company_id=? AND user_id=? AND role=?";
/// `pc_iam_authority_company` binds `[company, user, role, session?, now]`.
pub const IAM_AUTHORITY_COMPANY_SQL: &str = r#"WITH requested AS (
        SELECT ?::text company_id, ?::text user_id, ?::text role_id, ?::text session_id, ?::bigint observed_now
    ), member AS (
        SELECT m.*,i.enabled,i.observed_at,c.status connection_status FROM requested q
        JOIN iam_members m ON m.company_id=q.company_id AND m.user_id=q.user_id
        LEFT JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id
        LEFT JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id
    ), person AS (
        SELECT COALESCE((SELECT person_id FROM member), CASE WHEN q.company_id <> 'platform' THEN
            (SELECT id FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) hr_people
             WHERE company_id=q.company_id AND user_id=q.user_id AND merged_into_id IS NULL LIMIT 1)
        END) id FROM requested q
    ) SELECT
        (SELECT jsonb_build_object('id',r.id,'name',r.name,'companyId',r.company_id,
            'revision',r.published_revision,'builtIn',r.built_in,'permissions',v.permissions_json::jsonb,
            'grantablePermissions',v.grantable_json::jsonb,'scopes',v.scopes_json::jsonb,'status',r.status)
         FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id
            AND v.role_id=r.id AND v.revision=r.published_revision
         WHERE r.company_id IN ('*',q.company_id) AND r.id=q.role_id AND r.status='active' LIMIT 1) role,
        (SELECT to_jsonb(m) FROM member m) member,
        (SELECT id FROM person) person_id,
        COALESCE((SELECT jsonb_agg(m.user_id) FROM iam_members m
            WHERE m.company_id=q.company_id AND m.person_id=(SELECT id FROM person)), '[]'::jsonb) aliases,
        (SELECT jsonb_build_object('expires_at',expires_at) FROM iam_emergency_sessions
            WHERE session_id=q.session_id AND user_id=q.user_id AND company_id=q.company_id) emergency,
        (SELECT jsonb_build_object('version',s.version)
            FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s
            JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p
                ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL
            JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e
                ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'
            WHERE q.company_id <> 'platform' AND s.company_id=q.company_id AND s.kind='hr'
                AND s.scope_id=q.company_id AND s.effective_at<=q.observed_now
                AND iam_same_person(p.user_id,q.user_id,s.company_id) LIMIT 1) hr_appointment
        FROM requested q"#;
/// `pc_iam_authority_platform` (selected iff company is `platform`).
pub const IAM_AUTHORITY_PLATFORM_SQL: &str = r#"WITH requested AS (
        SELECT ?::text company_id, ?::text user_id, ?::text role_id, ?::text session_id, ?::bigint observed_now
    ), member AS (
        SELECT m.*,i.enabled,i.observed_at,c.status connection_status FROM requested q
        JOIN iam_members m ON m.company_id=q.company_id AND m.user_id=q.user_id
        LEFT JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id
        LEFT JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id
    ), person AS (
        SELECT COALESCE((SELECT person_id FROM member), NULL::text) id FROM requested q
    ) SELECT
        (SELECT jsonb_build_object('id',r.id,'name',r.name,'companyId',r.company_id,
            'revision',r.published_revision,'builtIn',r.built_in,'permissions',v.permissions_json::jsonb,
            'grantablePermissions',v.grantable_json::jsonb,'scopes',v.scopes_json::jsonb,'status',r.status)
         FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id
            AND v.role_id=r.id AND v.revision=r.published_revision
         WHERE r.company_id IN ('*',q.company_id) AND r.id=q.role_id AND r.status='active' LIMIT 1) role,
        (SELECT to_jsonb(m) FROM member m) member,
        (SELECT id FROM person) person_id,
        COALESCE((SELECT jsonb_agg(m.user_id) FROM iam_members m
            WHERE m.company_id=q.company_id AND m.person_id=(SELECT id FROM person)), '[]'::jsonb) aliases,
        (SELECT jsonb_build_object('expires_at',expires_at) FROM iam_emergency_sessions
            WHERE session_id=q.session_id AND user_id=q.user_id AND company_id=q.company_id) emergency,
        NULL::jsonb hr_appointment
        FROM requested q"#;

fn iam_field<'a>(value: &'a serde_json::Value, field: &str) -> Option<&'a serde_json::Value> {
    value.get(field)
}

fn iam_text<'a>(value: &'a serde_json::Value, field: &str) -> Option<&'a str> {
    iam_field(value, field).and_then(serde_json::Value::as_str)
}

fn iam_int(value: &serde_json::Value, field: &str) -> Option<i64> {
    iam_field(value, field).and_then(serde_json::Value::as_i64)
}

fn iam_list(value: Option<&serde_json::Value>) -> Vec<String> {
    match value {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(serde_json::Value::String(encoded)) => {
            serde_json::from_str::<Vec<String>>(encoded).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// TS `effectiveAuthorityPermissions`: hr_admin appointment filter,
/// then HR appointment grant (Set-deduped when an appointment holds).
fn effective_permissions(role: &str, permissions: &[String], hr: bool) -> Vec<String> {
    const APPOINTMENT: [&str; 4] = [
        "people.read",
        "people.manage",
        "leave.policy.manage",
        "module.people_payroll.read",
    ];
    let base: Vec<String> = if role == "hr_admin" && !hr {
        permissions
            .iter()
            .filter(|p| !APPOINTMENT.contains(&p.as_str()))
            .cloned()
            .collect()
    } else {
        permissions.to_vec()
    };
    if hr {
        let mut out: Vec<String> = Vec::new();
        for permission in &base {
            if !out.contains(permission) {
                out.push(permission.clone());
            }
        }
        for permission in APPOINTMENT {
            if !out.iter().any(|held| held == permission) {
                out.push(permission.to_owned());
            }
        }
        out
    } else {
        base
    }
}

/// Step 7 catalog gate for the closed startup permission set
/// (`permission-catalog.generated.json`: all live, none
/// identity-based; scopes per definition). `None` = no scope list.
fn permitted_scopes(permission: &str) -> Option<&'static [&'static str]> {
    match permission {
        "inventory.prepare" | "pos.configure" => Some(&["holding", "branch"]),
        "pos.accounting.prepare" | "pos.accounting.approve" => Some(&["holding"]),
        "finance.read" | "finance.write" | "finance.approve" => None,
        _ => Some(&[]),
    }
}

fn scope_kind(actor: &StartupWorkspaceActor) -> &'static str {
    if actor.department_id.is_some() {
        "department"
    } else if actor.branch_id.is_some() {
        "branch"
    } else {
        "holding"
    }
}

fn has_queued_permission(
    current_permissions: &[String],
    permission: &str,
    actor: &StartupWorkspaceActor,
) -> bool {
    if let Some(scopes) = permitted_scopes(permission)
        && !scopes.contains(&scope_kind(actor))
    {
        return false;
    }
    current_permissions.iter().any(|held| held == permission)
}

struct CurrentIam {
    identity_version: i64,
    role_revision: i64,
    hr_appointment_version: Option<i64>,
    emergency_until: Option<i64>,
    permissions: Vec<String>,
    grantable_permissions: Vec<String>,
    principal_id: String,
    person_id: Option<String>,
    person_user_ids: Vec<String>,
    fresh_until: Option<i64>,
}

fn denied(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

/// TS `loadIamAuthority` + `createIamAuthority` denials over the
/// IAM plan row (Identity steps 6–7 load half, retained order).
async fn load_current_iam(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    session_id: Option<&str>,
    now: i64,
) -> Result<CurrentIam, BusinessError> {
    let plan = if actor.company_id == "platform" {
        IAM_AUTHORITY_PLATFORM_SQL
    } else {
        IAM_AUTHORITY_COMPANY_SQL
    };
    let row = sqlx::query(sqlx::AssertSqlSafe(positional(plan)))
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(&actor.role)
        .bind(session_id)
        .bind(now)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unavailable,
                "IAM_AUTHORITY_UNAVAILABLE",
                "Unable to read current authority.",
            )
        })?;
    let role: Option<serde_json::Value> = row.try_get("role").map_err(|_| unavailable())?;
    let member: Option<serde_json::Value> = row.try_get("member").map_err(|_| unavailable())?;
    let person_id: Option<String> = row.try_get("person_id").map_err(|_| unavailable())?;
    let aliases: Option<serde_json::Value> = row.try_get("aliases").map_err(|_| unavailable())?;
    let emergency: Option<serde_json::Value> =
        row.try_get("emergency").map_err(|_| unavailable())?;
    let hr_appointment: Option<serde_json::Value> =
        row.try_get("hr_appointment").map_err(|_| unavailable())?;
    let Some(role) = role.filter(|value| !value.is_null()) else {
        return Err(denied("ROLE_UNAVAILABLE", "This role is unavailable."));
    };
    if let Some(member) = &member {
        if iam_text(member, "status") != Some("active") {
            return Err(denied(
                "IDENTITY_SUSPENDED",
                "This identity no longer has access to this company.",
            ));
        }
        if iam_text(member, "login_policy") == Some("directory")
            && (iam_field(member, "enabled").and_then(serde_json::Value::as_bool) != Some(true)
                || iam_text(member, "connection_status") != Some("active")
                || iam_int(member, "observed_at").is_none_or(|at| at <= now - 300_000))
        {
            return Err(denied(
                "DIRECTORY_ACCESS_UNAVAILABLE",
                "Your directory access needs a successful refresh. Contact your administrator.",
            ));
        }
    }
    let mut emergency_until: Option<i64> = None;
    if member
        .as_ref()
        .is_some_and(|m| iam_text(m, "login_policy") == Some("emergency"))
    {
        let elevation = emergency
            .as_ref()
            .filter(|value| !value.is_null())
            .and_then(|value| iam_int(value, "expires_at"))
            .filter(|expires_at| *expires_at > now);
        let Some(expires_at) = elevation else {
            return Err(denied(
                "EMERGENCY_ACCESS_REQUIRED",
                "Verify MFA and activate a temporary emergency session in account security.",
            ));
        };
        emergency_until = Some(expires_at);
    }
    let hr_version = if actor.company_id == "platform" {
        None
    } else {
        hr_appointment
            .as_ref()
            .filter(|value| !value.is_null())
            .and_then(|value| iam_int(value, "version"))
    };
    let fresh_until = if member
        .as_ref()
        .is_some_and(|m| iam_text(m, "login_policy") == Some("directory"))
    {
        Some(
            member
                .as_ref()
                .and_then(|m| iam_int(m, "observed_at"))
                .unwrap_or(0)
                + 300_000,
        )
    } else {
        None
    };
    let mut person_user_ids = vec![actor.user_id.clone()];
    for alias in iam_list(aliases.as_ref()) {
        if !person_user_ids.contains(&alias) {
            person_user_ids.push(alias);
        }
    }
    Ok(CurrentIam {
        identity_version: member
            .as_ref()
            .and_then(|m| iam_int(m, "version"))
            .unwrap_or(0),
        role_revision: iam_int(&role, "revision").unwrap_or(0),
        hr_appointment_version: hr_version,
        emergency_until,
        permissions: effective_permissions(
            &actor.role,
            &iam_list(iam_field(&role, "permissions")),
            hr_version.is_some(),
        ),
        grantable_permissions: iam_list(iam_field(&role, "grantablePermissions")),
        principal_id: member
            .as_ref()
            .and_then(|m| iam_text(m, "principal_id"))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("local:{}", actor.user_id)),
        person_id,
        person_user_ids,
        fresh_until,
    })
}

/// Step 6 captured-field comparison (present fields only) + step 7
/// permission re-check against the freshly loaded authority.
fn check_captured(
    actor: &StartupWorkspaceActor,
    current: &CurrentIam,
    permission: &str,
) -> Result<(), BusinessError> {
    let changed_iam = || queued_changed("The original queued IAM authority changed.");
    let captured = actor.iam.as_ref();
    let get = |field: &str| captured.and_then(|iam| iam_field(iam, field));
    if let Some(value) = get("identityVersion").and_then(serde_json::Value::as_i64)
        && value != current.identity_version
    {
        return Err(changed_iam());
    }
    if let Some(value) = get("roleRevision").and_then(serde_json::Value::as_i64)
        && value != current.role_revision
    {
        return Err(changed_iam());
    }
    if let Some(value) = get("hrAppointmentVersion").and_then(serde_json::Value::as_i64)
        && Some(value) != current.hr_appointment_version
    {
        return Err(changed_iam());
    }
    if let Some(value) = get("emergencyUntil")
        && (value.is_null() || value.as_i64().is_some())
        && value.as_i64() != current.emergency_until
    {
        return Err(changed_iam());
    }
    if !has_queued_permission(&current.permissions, permission, actor) {
        return Err(queued_changed(
            "The original queued permission is unavailable.",
        ));
    }
    Ok(())
}

fn current_iam_value(current: &CurrentIam, version: i64) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    map.insert(
        "personUserIds".into(),
        serde_json::to_value(&current.person_user_ids).unwrap_or(serde_json::Value::Null),
    );
    map.insert(
        "emergencyUntil".into(),
        current
            .emergency_until
            .map_or(serde_json::Value::Null, serde_json::Value::from),
    );
    map.insert("roleRevision".into(), current.role_revision.into());
    map.insert("identityVersion".into(), current.identity_version.into());
    map.insert(
        "permissions".into(),
        serde_json::to_value(&current.permissions).unwrap_or(serde_json::Value::Null),
    );
    if let Some(hr) = current.hr_appointment_version {
        map.insert("hrAppointmentVersion".into(), hr.into());
    }
    map.insert(
        "grantablePermissions".into(),
        serde_json::to_value(&current.grantable_permissions).unwrap_or(serde_json::Value::Null),
    );
    map.insert("principalId".into(), current.principal_id.clone().into());
    map.insert(
        "personId".into(),
        current
            .person_id
            .clone()
            .map_or(serde_json::Value::Null, serde_json::Value::String),
    );
    map.insert(
        "freshUntil".into(),
        current
            .fresh_until
            .map_or(serde_json::Value::Null, serde_json::Value::from),
    );
    map.insert("queuedAssignmentVersion".into(), version.into());
    serde_json::Value::Object(map)
}

/// Retained `requireQueuedCommandAuthority(db, actor, needed)` for
/// the POS workspace actor, in retained order: permission plan →
/// active Work context (when an authority object is carried) →
/// IAM load + captured comparisons + permission re-check →
/// assignment version stamp. Returns the actor with the fresh IAM
/// snapshot, effective permissions and queued version substituted.
pub async fn require_queued_authority(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    needed: StartupRole,
) -> Result<StartupWorkspaceActor, BusinessError> {
    require_queued_permission(c, actor, needed.as_str()).await
}

/// Permission-string core of [`require_queued_authority`] for the
/// Finance authority bindings (`finance.write` / `finance.approve`),
/// which name a permission rather than a workspace role. A null
/// `authority` value counts as absent, as in TS truthiness.
pub async fn require_queued_permission(
    c: &mut PgConnection,
    actor: &StartupWorkspaceActor,
    permission: &str,
) -> Result<StartupWorkspaceActor, BusinessError> {
    let authority = actor.authority.as_ref().filter(|value| !value.is_null());
    let session_id = authority
        .and_then(|value| iam_text(value, "sessionId"))
        .map(str::to_owned);
    let queued_version = actor
        .iam
        .as_ref()
        .and_then(|iam| iam_int(iam, "queuedAssignmentVersion"));
    let now = now_ms();
    let allowed: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(positional(QUEUED_PERMISSION_SQL)))
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(&actor.role)
        .bind(permission)
        .bind(&actor.user_id)
        .bind(session_id.as_deref())
        .bind(queued_version)
        .bind(&actor.assignment_id)
        .bind(queued_version)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    if !allowed {
        return Err(queued_changed(
            "The original queued assignment or principal is no longer current.",
        ));
    }
    if let Some(authority) = authority {
        let context = sqlx::query(sqlx::AssertSqlSafe(positional(WORKFLOW_ACTIVE_CONTEXT_SQL)))
            .bind(session_id.as_deref())
            .bind(&actor.company_id)
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| unavailable())?;
        let revision = iam_int(authority, "revision");
        let assignment_version = iam_int(authority, "assignmentVersion");
        let context_current = context.as_ref().is_some_and(|row| {
            row.try_get::<i64, _>("revision").ok() == revision
                && row.try_get::<String, _>("assignment_id").ok().as_deref()
                    == Some(actor.assignment_id.as_str())
                && row.try_get::<i64, _>("assignment_version").ok() == assignment_version
        });
        let grant: Option<i32> =
            sqlx::query_scalar(sqlx::AssertSqlSafe(positional(WORKFLOW_ACTIVE_GRANT_SQL)))
                .bind(session_id.as_deref())
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&actor.assignment_id)
                .bind(&actor.user_id)
                .bind(&actor.role)
                .bind(assignment_version)
                .bind(now)
                .bind(now)
                .bind(now)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| unavailable())?;
        if !context_current || grant.is_none() {
            return Err(queued_changed("The original queued Work context changed."));
        }
    }
    let current = load_current_iam(c, actor, session_id.as_deref(), now).await?;
    check_captured(actor, &current, permission)?;
    let version: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(positional(
        QUEUED_ASSIGNMENT_VERSION_SQL,
    )))
    .bind(&actor.assignment_id)
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .bind(&actor.role)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    let version = match version {
        Some(version) if version != 0 => version,
        _ => {
            return Err(queued_changed(
                "The original queued assignment is unavailable.",
            ));
        }
    };
    let mut next = actor.clone();
    next.permissions = current.permissions.clone();
    next.iam = Some(current_iam_value(&current, version));
    Ok(next)
}

// ---------------------------------------------------------------------------
// Posting-state fact groups (Finance prerequisites + Commerce POS
// sources; POS-local mirrors of the retained owner states).
// ---------------------------------------------------------------------------

/// `finance_rd_commerce_posting_charts` binds `[company_id]`.
pub const FIN_CHARTS_SQL: &str = "SELECT c.id,c.name,c.base_currency,c.status,c.version,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id";
/// `finance_rd_commerce_posting_accounts` binds `[company_id]`.
pub const FIN_ACCOUNTS_SQL: &str = "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id";
/// `finance_rd_approved_sales_defaults` binds `[company_id]`.
pub const FIN_APPROVED_DEFAULTS_SQL: &str = "SELECT d.id,d.version,d.status,d.chart_id,d.currency,d.receivable_account_id,d.revenue_account_id,d.tax_account_id,to_jsonb(d)::text source FROM finance_sales_defaults d WHERE d.company_id=$1 ORDER BY d.id";
/// `finance_rd_sales_goods_settings_image` binds company thrice.
pub const FIN_SETTINGS_IMAGE_SQL: &str = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency,to_jsonb(s)::text FROM company_currency_scales s WHERE s.company_id=$2 UNION ALL SELECT 'rate:'||r.id,to_jsonb(r)::text FROM company_fx_rates r WHERE r.company_id=$3 ORDER BY kind";
/// `inventory_rd_pos_startup_inventory_state` binds company twice.
pub const INVENTORY_STATE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM inventory_counts WHERE company_id=$1 AND status='posted') economics,COALESCE((SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM inventory_counts c WHERE c.company_id=$2),'[]'::jsonb)::text image";

/// Finance mapping group mirror (`posStartupMappingState`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinMappingFacts {
    pub chart_id: String,
    pub currency: String,
    pub inventory_account_id: String,
    pub image: String,
}

/// Document state (`posStartupDocumentState`): history/goods + image.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocState {
    pub history: bool,
    pub goods: bool,
    pub image: String,
}

/// POS/Inventory economics state (`{economics, image}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceState {
    pub economics: bool,
    pub image: String,
}

/// Finance retained projection (`posStartupFinanceState` reduced).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceRetainedMirror {
    pub history_invalid: bool,
    pub retained_financial_image: String,
    pub expected_sales_defaults_json: String,
    pub service_json: String,
}

/// One Finance chart reference row (unfiltered).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
}

/// One Finance account reference row (unfiltered).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub status: String,
}

/// Commerce finance source state mirror (`posStartupFinanceState`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceFinanceMirror {
    pub charts: Vec<FinChart>,
    pub accounts: Vec<FinAccount>,
    pub expected_sales_defaults: Option<(String, i64)>,
    pub has_defaults: bool,
    pub history_invalid: bool,
    pub defaults_blocked: bool,
    pub image: String,
}

/// Commerce four-owner source state mirror (`sources()`).
#[derive(Clone, Debug, PartialEq)]
pub struct CommerceSourcesMirror {
    pub finance: CommerceFinanceMirror,
    pub documents: DocState,
    pub production: SourceState,
    pub stock: SourceState,
}

impl CommerceSourcesMirror {
    /// TS `JSON.stringify([finance.image, documents.image,
    /// production.image, stock.image])`.
    pub fn image(&self) -> String {
        format!(
            "[{},{},{},{}]",
            json_str(&self.finance.image),
            json_str(&self.documents.image),
            json_str(&self.production.image),
            json_str(&self.stock.image)
        )
    }
}

/// TS `JSON.stringify(configuration)` in retained `columns` order.
fn mapping_image(row: &PostingConfiguration) -> String {
    let fields: [(&str, &String); 11] = [
        ("chartId", &row.chart_id),
        ("currency", &row.currency),
        ("receivableAccountId", &row.receivable_account_id),
        ("payableAccountId", &row.payable_account_id),
        ("revenueAccountId", &row.revenue_account_id),
        ("inventoryAccountId", &row.inventory_account_id),
        ("clearingAccountId", &row.clearing_account_id),
        ("cogsAccountId", &row.cogs_account_id),
        ("inputTaxAccountId", &row.input_tax_account_id),
        ("outputTaxAccountId", &row.output_tax_account_id),
        ("cashAccountId", &row.cash_account_id),
    ];
    let parts: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("\"{name}\":{}", json_str(value)))
        .collect();
    format!("{{{}}}", parts.join(","))
}

fn string_array(items: &[String]) -> String {
    let parts: Vec<String> = items.iter().map(|item| json_str(item)).collect();
    format!("[{}]", parts.join(","))
}

/// `[{kind, source}, ...]` in TS object key order.
fn kind_source_array(rows: &[(String, String)]) -> String {
    let parts: Vec<String> = rows
        .iter()
        .map(|(kind, source)| {
            format!(
                "{{\"kind\":{},\"source\":{}}}",
                json_str(kind),
                json_str(source)
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}

/// TS `!!` over parsed integrity values (jsonb booleans here).
fn integrity_invalid(rows: &[(String, String)]) -> bool {
    rows.iter().any(|(kind, source)| {
        kind == "integrity"
            && serde_json::from_str::<serde_json::Value>(source)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .is_some_and(|object| {
                    object.values().any(|value| {
                        !matches!(
                            value,
                            serde_json::Value::Bool(false) | serde_json::Value::Null
                        )
                    })
                })
    })
}

/// `commerce_rd_sales_goods_posting_document_state` binds `[company_id]`
/// (verified $n twin carried by composition).
pub const DOCUMENT_STATE_SQL: &str = r#"WITH scope AS(SELECT $1::text company_id),warehouses AS MATERIALIZED(SELECT w.id FROM commerce_warehouses w,scope WHERE w.company_id=scope.company_id),orders AS MATERIALIZED(SELECT o.* FROM commerce_orders o,scope WHERE o.company_id=scope.company_id),fulfillments AS MATERIALIZED(SELECT f.* FROM commerce_fulfillments f JOIN orders o ON o.id=f.order_id),lines AS MATERIALIZED(SELECT l.* FROM commerce_order_lines l JOIN orders o ON o.id=l.order_id)
  SELECT EXISTS(SELECT 1 FROM orders) history,
  (EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN fulfillments f ON f.id=fl.fulfillment_id JOIN lines l ON l.id=fl.order_line_id WHERE l.item_type='stock')
  OR EXISTS(SELECT 1 FROM commerce_goods_valuations v,scope WHERE v.company_id=scope.company_id)
  OR EXISTS(SELECT 1 FROM commerce_stock_moves m JOIN warehouses w ON w.id=m.warehouse_id)
  OR EXISTS(SELECT 1 FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN warehouses w ON w.id=s.warehouse_id WHERE s.quantity_milli<>0 OR s.value_minor<>0)
  OR EXISTS(SELECT 1 FROM (SELECT "id","warehouse_id","product_id","quantity_milli","value_minor","created_at","movement_date","source_type","source_id","source_number" FROM inventory_ledger) l JOIN warehouses w ON w.id=l.warehouse_id)
  OR EXISTS(SELECT 1 FROM (SELECT "lot_id","warehouse_id","quantity_milli","value_minor","version" FROM inventory_lot_balances) b JOIN warehouses w ON w.id=b.warehouse_id WHERE b.quantity_milli<>0 OR b.value_minor<>0)) goods,
  jsonb_build_array(
  (SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),
  (SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM lines l),
  (SELECT jsonb_agg(to_jsonb(f) ORDER BY f.id) FROM fulfillments f),
  (SELECT jsonb_agg(to_jsonb(fl) ORDER BY fl.id) FROM commerce_fulfillment_lines fl JOIN fulfillments f ON f.id=fl.fulfillment_id),
  (SELECT jsonb_agg(to_jsonb(v) ORDER BY v.fulfillment_id) FROM commerce_goods_valuations v,scope WHERE v.company_id=scope.company_id),
  (SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM commerce_stock_moves m JOIN warehouses w ON w.id=m.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(s) ORDER BY s.warehouse_id,s.product_id) FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN warehouses w ON w.id=s.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM (SELECT "id","warehouse_id","product_id","quantity_milli","value_minor","created_at","movement_date","source_type","source_id","source_number" FROM inventory_ledger) l JOIN warehouses w ON w.id=l.warehouse_id),
  (SELECT jsonb_agg(to_jsonb(b) ORDER BY b.warehouse_id,b.lot_id) FROM (SELECT "lot_id","warehouse_id","quantity_milli","value_minor","version" FROM inventory_lot_balances) b JOIN warehouses w ON w.id=b.warehouse_id WHERE b.quantity_milli<>0 OR b.value_minor<>0))::text image"#;

/// `finance_rd_sales_goods_posting_history` binds `[company_id]`
/// (verified $n twin carried by composition).
pub const SALES_HISTORY_SQL: &str = "WITH scope AS(SELECT $1::text company_id),fulfillments AS MATERIALIZED(SELECT actual.* FROM (SELECT f.id,f.invoice_id,o.company_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE o.kind='sales') actual WHERE actual.company_id=(SELECT company_id FROM scope)),invoices AS MATERIALIZED(SELECT invoice.* FROM finance_invoices invoice WHERE invoice.company_id=(SELECT company_id FROM scope) AND (EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id=invoice.id) OR invoice.source_type='commerce_fulfillment' AND EXISTS(SELECT 1 FROM fulfillments f WHERE f.id=invoice.source_id))),payments AS MATERIALIZED(SELECT p.* FROM finance_payments p WHERE p.company_id=(SELECT company_id FROM scope) AND EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id WHERE a.payment_id=p.id AND a.company_id=p.company_id)),reversals AS MATERIALIZED(SELECT r.* FROM finance_payment_reversals r JOIN payments p ON p.id=r.payment_id),primary_journals AS MATERIALIZED(SELECT journal_id id FROM invoices WHERE journal_id IS NOT NULL UNION SELECT journal_id FROM payments WHERE journal_id IS NOT NULL UNION SELECT reversal_journal_id FROM reversals UNION SELECT fx_reversal_journal_id FROM reversals WHERE fx_reversal_journal_id IS NOT NULL),journals AS MATERIALIZED(SELECT id FROM primary_journals UNION SELECT b.secondary_journal_id FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope))\n SELECT 'invoice:'||i.id kind,to_jsonb(i)::text source FROM invoices i\n UNION ALL SELECT 'invoice-line:'||l.id,to_jsonb(l)::text FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id AND i.company_id=l.company_id\n UNION ALL SELECT 'allocation:'||a.id,to_jsonb(a)::text FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id AND i.company_id=a.company_id\n UNION ALL SELECT 'payment:'||p.id,to_jsonb(p)::text FROM payments p\n UNION ALL SELECT 'reversal:'||r.id,to_jsonb(r)::text FROM reversals r\n UNION ALL SELECT 'receipt:'||r.id,to_jsonb(r)::text FROM finance_customer_receipts r JOIN payments p ON p.id=r.payment_id AND p.company_id=r.company_id\n UNION ALL SELECT 'journal:'||j.id,to_jsonb(j)::text FROM finance_journals j JOIN journals actual ON actual.id=j.id WHERE j.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'capture:'||c.id,to_jsonb(c)::text FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'book:'||b.secondary_journal_id,to_jsonb(b)::text FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id=(SELECT company_id FROM scope)\n UNION ALL SELECT 'line:'||l.id,to_jsonb(l)::text FROM finance_journal_lines l JOIN journals actual ON actual.id=l.journal_id\n UNION ALL SELECT 'money:'||m.source_type||':'||m.source_id||':'||m.amount_kind,to_jsonb(m)::text FROM money_transaction_snapshots m WHERE m.company_id=(SELECT company_id FROM scope) AND (m.source_id IN(SELECT id FROM invoices) OR m.source_id IN(SELECT id FROM payments) OR m.source_id IN(SELECT id FROM journals))\n UNION ALL SELECT 'integrity',jsonb_build_object(\n 'fulfillmentInvoice',EXISTS(SELECT 1 FROM fulfillments f WHERE f.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices i WHERE i.id=f.invoice_id AND i.company_id=f.company_id AND i.kind='receivable')),\n 'invoiceLink',EXISTS(SELECT 1 FROM invoices i JOIN fulfillments f ON i.source_type='commerce_fulfillment' AND i.source_id=f.id WHERE f.invoice_id IS DISTINCT FROM i.id),\n 'invoiceJournal',EXISTS(SELECT 1 FROM invoices i WHERE i.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=i.journal_id AND j.company_id=i.company_id)),\n 'invoiceLine',EXISTS(SELECT 1 FROM finance_invoice_line_versions l JOIN invoices i ON i.id=l.invoice_id WHERE l.company_id<>i.company_id),\n 'allocation',EXISTS(SELECT 1 FROM finance_allocations a JOIN invoices i ON i.id=a.invoice_id LEFT JOIN finance_payments p ON p.id=a.payment_id WHERE a.company_id<>i.company_id OR p.company_id IS DISTINCT FROM i.company_id),\n 'paymentJournal',EXISTS(SELECT 1 FROM payments p WHERE p.journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.journal_id AND j.company_id=p.company_id) OR p.fx_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=p.fx_journal_id AND j.company_id=p.company_id)),\n 'reversalJournal',EXISTS(SELECT 1 FROM reversals r JOIN payments p ON p.id=r.payment_id WHERE NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.reversal_journal_id AND j.company_id=p.company_id) OR r.fx_reversal_journal_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=r.fx_reversal_journal_id AND j.company_id=p.company_id)),\n 'book',EXISTS(SELECT 1 FROM finance_book_postings b JOIN primary_journals p ON p.id=b.primary_journal_id WHERE b.company_id<>(SELECT company_id FROM scope) OR NOT EXISTS(SELECT 1 FROM finance_journals j WHERE j.id=b.secondary_journal_id AND j.company_id=b.company_id)),\n 'capture',EXISTS(SELECT 1 FROM finance_financial_events c JOIN journals actual ON actual.id=c.journal_id WHERE c.company_id<>(SELECT company_id FROM scope)))::text\n ORDER BY kind,source";

struct FinanceRaw {
    charts: Vec<FinChart>,
    accounts: Vec<FinAccount>,
    expected: Option<(String, i64)>,
    has_defaults: bool,
    history_invalid: bool,
    defaults_blocked: bool,
    service_json: String,
    retained_image: String,
    image: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceFactsMode {
    LegacySharedDb,
    Isolated,
}

fn finance_facts_mode_from(value: Option<&str>) -> Result<FinanceFactsMode, BusinessError> {
    match value {
        None | Some("legacy-shared-db") => Ok(FinanceFactsMode::LegacySharedDb),
        Some("isolated") => Ok(FinanceFactsMode::Isolated),
        Some(_) => Err(BusinessError::new(
            FailureKind::Unavailable,
            "POS_FINANCE_FACTS_MODE_INVALID",
            "The native POS startup reader is unavailable.",
        )),
    }
}

pub fn finance_facts_mode() -> Result<FinanceFactsMode, BusinessError> {
    finance_facts_mode_from(
        std::env::var("ERPX_POS_FINANCE_FACTS_MODE")
            .ok()
            .as_deref(),
    )
}

fn finance_facts_unsupplied() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_FINANCE_FACTS_UNSUPPLIED",
        "The native POS startup reader is unavailable.",
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinEditionFact {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FinanceStartupFacts {
    pub company_id: String,
    pub charts: Vec<FinChart>,
    pub chart_sources: Vec<String>,
    pub accounts: Vec<FinAccount>,
    pub account_sources: Vec<String>,
    pub editions: Vec<FinEditionFact>,
    pub effective: serde_json::Value,
    pub money: Vec<(String, String)>,
    pub history: Vec<(String, String)>,
}

pub type FinanceFactsFuture<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<FinanceStartupFacts, BusinessError>> + Send + 'a>>;

pub trait FinanceStartupFactsPort {
    fn finance_startup_facts<'a>(
        &'a mut self,
        company: &'a str,
    ) -> FinanceFactsFuture<'a>;
}

fn validate_finance_facts(
    facts: &FinanceStartupFacts,
    company: &str,
) -> Result<(), BusinessError> {
    if facts.company_id != company
        || facts.chart_sources.len() != facts.charts.len()
        || facts.account_sources.len() != facts.accounts.len()
    {
        return Err(unavailable());
    }
    Ok(())
}

fn finance_raw_from_facts(
    facts: FinanceStartupFacts,
    company: &str,
) -> Result<FinanceRaw, BusinessError> {
    validate_finance_facts(&facts, company)?;
    let references_image = format!(
        "[{},{}]",
        string_array(&facts.chart_sources),
        string_array(&facts.account_sources)
    );
    let approved_id = facts
        .effective
        .get("approved_sales_defaults_id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let defaults = facts
        .editions
        .iter()
        .find(|row| approved_id.as_deref() == Some(row.id.as_str()) && row.status == "approved");
    let expected = defaults.map(|row| (row.id.clone(), row.version));
    let has_defaults = defaults.is_some();
    let service_json = service_json(&facts.effective);
    let defaults_blocked =
        defaults.is_none() && facts.editions.iter().any(|row| row.status == "approved");
    let edition_sources: Vec<String> = facts.editions.iter().map(|row| row.source.clone()).collect();
    let retained_image = format!(
        "[{},{}]",
        string_array(&edition_sources),
        kind_source_array(&facts.history)
    );
    let image = format!(
        "[{},{},{},{}]",
        json_str(&references_image),
        string_array(&edition_sources),
        kind_source_array(&facts.money),
        kind_source_array(&facts.history)
    );
    Ok(FinanceRaw {
        charts: facts.charts,
        accounts: facts.accounts,
        expected,
        has_defaults,
        history_invalid: integrity_invalid(&facts.history),
        defaults_blocked,
        service_json,
        retained_image,
        image,
    })
}

/// TS `salesGoodsPostingFinanceState` in retained read order:
/// references → editions+effective → money image → history image.
async fn finance_raw(c: &mut PgConnection, company: &str) -> Result<FinanceRaw, BusinessError> {
    match finance_facts_mode_from(
        std::env::var("ERPX_POS_FINANCE_FACTS_MODE")
            .ok()
            .as_deref(),
    )? {
        FinanceFactsMode::Isolated => Err(finance_facts_unsupplied()),
        FinanceFactsMode::LegacySharedDb => {
            finance_raw_from_facts(finance_facts_from_sql(c, company).await?, company)
        }
    }
}

async fn finance_facts_from_sql(
    c: &mut PgConnection,
    company: &str,
) -> Result<FinanceStartupFacts, BusinessError> {
    let chart_rows = sqlx::query(FIN_CHARTS_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let mut charts = Vec::with_capacity(chart_rows.len());
    let mut chart_sources = Vec::with_capacity(chart_rows.len());
    for row in &chart_rows {
        charts.push(FinChart {
            id: text(row, "id")?,
            name: text(row, "name")?,
            base_currency: text(row, "base_currency")?,
            status: text(row, "status")?,
        });
        chart_sources.push(text(row, "source")?);
    }
    let account_rows = sqlx::query(FIN_ACCOUNTS_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let mut accounts = Vec::with_capacity(account_rows.len());
    let mut account_sources = Vec::with_capacity(account_rows.len());
    for row in &account_rows {
        accounts.push(FinAccount {
            id: text(row, "id")?,
            chart_id: text(row, "chart_id")?,
            code: text(row, "code")?,
            name: text(row, "name")?,
            category: text(row, "category")?,
            currency: opt_text(row, "currency")?,
            control_kind: text(row, "control_kind")?,
            status: text(row, "status")?,
        });
        account_sources.push(text(row, "source")?);
    }
    let edition_rows = sqlx::query(FIN_APPROVED_DEFAULTS_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let mut editions: Vec<FinEditionFact> = Vec::with_capacity(edition_rows.len());
    for row in &edition_rows {
        editions.push(FinEditionFact {
            id: text(row, "id")?,
            version: integer(row, "version")?,
            status: text(row, "status")?,
            source: text(row, "source")?,
        });
    }
    let effective = sqlx::query(EFFECTIVE_SETTINGS_IMAGE_SQL)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let effective = match effective {
        Some(row) => row_value(&row),
        None => sqlx::query(EFFECTIVE_SALES_DEFAULTS_SQL)
            .bind(company)
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| unavailable())?
            .map_or(serde_json::Value::Null, |row| row_value(&row)),
    };
    let money_rows = sqlx::query(FIN_SETTINGS_IMAGE_SQL)
        .bind(company)
        .bind(company)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let mut money: Vec<(String, String)> = Vec::with_capacity(money_rows.len());
    for row in &money_rows {
        money.push((text(row, "kind")?, text(row, "source")?));
    }
    let history_rows = sqlx::query(SALES_HISTORY_SQL)
        .bind(company)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let mut history: Vec<(String, String)> = Vec::with_capacity(history_rows.len());
    for row in &history_rows {
        history.push((text(row, "kind")?, text(row, "source")?));
    }
    Ok(FinanceStartupFacts {
        company_id: company.to_owned(),
        charts,
        chart_sources,
        accounts,
        account_sources,
        editions,
        effective,
        money,
        history,
    })
}

/// TS `Object.fromEntries(serviceFields.map(...))` in field order.
fn service_json(effective: &serde_json::Value) -> String {
    if effective.is_null() {
        return "null".to_owned();
    }
    let fields = [
        "chart_id",
        "currency",
        "receivable_account_id",
        "revenue_account_id",
        "output_tax_account_id",
    ];
    let parts: Vec<String> = fields
        .iter()
        .map(|field| {
            let rendered = match effective.get(*field) {
                Some(value @ serde_json::Value::String(_)) => value.to_string(),
                _ => "null".to_owned(),
            };
            format!("\"{field}\":{rendered}")
        })
        .collect();
    format!("{{{}}}", parts.join(","))
}

/// Finance `commerce_mapping` group on the caller's unit.
pub async fn finance_commerce_mapping(
    c: &mut PgConnection,
    company: &str,
) -> Result<Option<FinMappingFacts>, BusinessError> {
    let row = sqlx::query(MAPPING_SQL)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| {
        let configuration = PostingConfiguration {
            chart_id: text(&row, "chartId")?,
            currency: text(&row, "currency")?,
            receivable_account_id: text(&row, "receivableAccountId")?,
            payable_account_id: text(&row, "payableAccountId")?,
            revenue_account_id: text(&row, "revenueAccountId")?,
            inventory_account_id: text(&row, "inventoryAccountId")?,
            clearing_account_id: text(&row, "clearingAccountId")?,
            cogs_account_id: text(&row, "cogsAccountId")?,
            input_tax_account_id: text(&row, "inputTaxAccountId")?,
            output_tax_account_id: text(&row, "outputTaxAccountId")?,
            cash_account_id: text(&row, "cashAccountId")?,
        };
        Ok(FinMappingFacts {
            chart_id: configuration.chart_id.clone(),
            currency: configuration.currency.clone(),
            inventory_account_id: configuration.inventory_account_id.clone(),
            image: mapping_image(&configuration),
        })
    })
    .transpose()
}

/// Document state on the caller's unit (missing row = TS 503 source).
pub async fn document_state(
    c: &mut PgConnection,
    company: &str,
) -> Result<DocState, BusinessError> {
    let row = sqlx::query(DOCUMENT_STATE_SQL)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unavailable,
                "SALES_GOODS_POSTING_SOURCE_UNAVAILABLE",
                "The original Sales posting source is unavailable.",
            )
        })?;
    Ok(DocState {
        history: boolean(&row, "history")?,
        goods: boolean(&row, "goods")?,
        image: text(&row, "image")?,
    })
}

/// POS source state via this owner's registry catalogue kind
/// (`pos_read_startup_source_state`, company bound 13 times).
pub async fn pos_source_state(
    c: &mut PgConnection,
    company: &str,
) -> Result<SourceState, BusinessError> {
    let plan = registry_sql(STARTUP_SOURCE_STATE).ok_or_else(unavailable)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(positional(plan)));
    for _ in 0..13 {
        query = query.bind(company);
    }
    let row = query
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    Ok(SourceState {
        economics: boolean(&row, "economics")?,
        image: text(&row, "image")?,
    })
}

/// Inventory stock state on the caller's unit.
pub async fn inventory_stock_state(
    c: &mut PgConnection,
    company: &str,
) -> Result<SourceState, BusinessError> {
    let row = sqlx::query(INVENTORY_STATE_SQL)
        .bind(company)
        .bind(company)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    Ok(SourceState {
        economics: boolean(&row, "economics")?,
        image: text(&row, "image")?,
    })
}

/// Finance retained projection on the caller's unit.
pub async fn finance_retained(
    c: &mut PgConnection,
    company: &str,
) -> Result<FinanceRetainedMirror, BusinessError> {
    let raw = finance_raw(c, company).await?;
    let expected_json = raw.expected.map_or_else(
        || "null".to_owned(),
        |(id, version)| format!("{{\"id\":{},\"version\":{version}}}", json_str(&id)),
    );
    Ok(FinanceRetainedMirror {
        history_invalid: raw.history_invalid,
        retained_financial_image: raw.retained_image,
        expected_sales_defaults_json: expected_json,
        service_json: raw.service_json,
    })
}

/// Commerce finance source state on the caller's unit.
pub async fn commerce_finance_state(
    c: &mut PgConnection,
    company: &str,
) -> Result<CommerceFinanceMirror, BusinessError> {
    let raw = finance_raw(c, company).await?;
    Ok(CommerceFinanceMirror {
        charts: raw.charts,
        accounts: raw.accounts,
        expected_sales_defaults: raw.expected,
        has_defaults: raw.has_defaults,
        history_invalid: raw.history_invalid,
        defaults_blocked: raw.defaults_blocked,
        image: raw.image,
    })
}

pub fn finance_retained_with_facts(
    company: &str,
    facts: FinanceStartupFacts,
) -> Result<FinanceRetainedMirror, BusinessError> {
    let raw = finance_raw_from_facts(facts, company)?;
    let expected_json = raw.expected.map_or_else(
        || "null".to_owned(),
        |(id, version)| format!("{{\"id\":{},\"version\":{version}}}", json_str(&id)),
    );
    Ok(FinanceRetainedMirror {
        history_invalid: raw.history_invalid,
        retained_financial_image: raw.retained_image,
        expected_sales_defaults_json: expected_json,
        service_json: raw.service_json,
    })
}

pub fn commerce_finance_state_with_facts(
    company: &str,
    facts: FinanceStartupFacts,
) -> Result<CommerceFinanceMirror, BusinessError> {
    let raw = finance_raw_from_facts(facts, company)?;
    Ok(CommerceFinanceMirror {
        charts: raw.charts,
        accounts: raw.accounts,
        expected_sales_defaults: raw.expected,
        has_defaults: raw.has_defaults,
        history_invalid: raw.history_invalid,
        defaults_blocked: raw.defaults_blocked,
        image: raw.image,
    })
}

pub async fn commerce_sources_with_facts(
    c: &mut PgConnection,
    company: &str,
    facts: FinanceStartupFacts,
) -> Result<CommerceSourcesMirror, BusinessError> {
    let finance = commerce_finance_state_with_facts(company, facts)?;
    let documents = document_state(c, company).await?;
    let production = pos_source_state(c, company).await?;
    let stock = inventory_stock_state(c, company).await?;
    Ok(CommerceSourcesMirror {
        finance,
        documents,
        production,
        stock,
    })
}

pub async fn finance_retained_from_port<P: FinanceStartupFactsPort>(
    port: &mut P,
    company: &str,
) -> Result<FinanceRetainedMirror, BusinessError> {
    finance_retained_with_facts(company, port.finance_startup_facts(company).await?)
}

pub async fn commerce_finance_state_from_port<P: FinanceStartupFactsPort>(
    port: &mut P,
    company: &str,
) -> Result<CommerceFinanceMirror, BusinessError> {
    commerce_finance_state_with_facts(company, port.finance_startup_facts(company).await?)
}

pub async fn commerce_sources_from_port<P: FinanceStartupFactsPort>(
    c: &mut PgConnection,
    port: &mut P,
    company: &str,
) -> Result<CommerceSourcesMirror, BusinessError> {
    let facts = port.finance_startup_facts(company).await?;
    commerce_sources_with_facts(c, company, facts).await
}

/// Commerce four-owner sources on the caller's unit, in TS order.
pub async fn commerce_sources(
    c: &mut PgConnection,
    company: &str,
) -> Result<CommerceSourcesMirror, BusinessError> {
    let finance = commerce_finance_state(c, company).await?;
    let documents = document_state(c, company).await?;
    let production = pos_source_state(c, company).await?;
    let stock = inventory_stock_state(c, company).await?;
    Ok(CommerceSourcesMirror {
        finance,
        documents,
        production,
        stock,
    })
}

// ---------------------------------------------------------------------------
// Workspace ports: full production binding on one Holding unit.
// ---------------------------------------------------------------------------

/// `StartupWorkspacePorts` over the caller's serializable unit:
/// the five Pg fact reads delegate to `startup_workspace_facts`;
/// leases/queued/modules/purchases run the mirrors above in the
/// assembler's retained order.
pub struct PgStartupWorkspacePorts<'c> {
    conn: &'c mut PgConnection,
}

impl<'c> PgStartupWorkspacePorts<'c> {
    pub fn new(conn: &'c mut PgConnection) -> Self {
        Self { conn }
    }
}

impl StartupWorkspacePorts for PgStartupWorkspacePorts<'_> {
    type Error = BusinessError;

    fn leases<'a>(&'a mut self, _company: &'a str) -> StartupWorkspaceFuture<'a, (), Self::Error> {
        Box::pin(async move { acquire_workspace_leases(self.conn).await })
    }

    fn require_queued_authority<'a>(
        &'a mut self,
        actor: &'a StartupWorkspaceActor,
        needed: StartupRole,
    ) -> StartupWorkspaceFuture<'a, StartupWorkspaceActor, Self::Error> {
        Box::pin(async move { require_queued_authority(self.conn, actor, needed).await })
    }

    fn assert_production_modules<'a>(
        &'a mut self,
        company: &'a str,
    ) -> StartupWorkspaceFuture<'a, (), Self::Error> {
        Box::pin(async move { assert_production_modules(self.conn, company).await })
    }

    fn read_purchases<'a>(
        &'a mut self,
        company: &'a str,
    ) -> StartupWorkspaceFuture<'a, PurchasedAccesses, Self::Error> {
        Box::pin(async move { read_workspace_purchases(self.conn, company).await })
    }

    fn check_purchases<'a>(
        &'a mut self,
        company: &'a str,
    ) -> StartupWorkspaceFuture<'a, (), Self::Error> {
        Box::pin(async move { check_workspace_purchases(self.conn, company).await })
    }

    fn master_choices<'a>(
        &'a mut self,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> StartupWorkspaceFuture<'a, MasterChoices, Self::Error> {
        Box::pin(async move { master_choices(self.conn, company, branch).await })
    }

    fn organization_nodes<'a>(
        &'a mut self,
        company: &'a str,
    ) -> StartupWorkspaceFuture<
        'a,
        Vec<crate::application::startup_workspace::RawOrgNode>,
        Self::Error,
    > {
        Box::pin(async move { organization_nodes(self.conn, company).await })
    }

    fn startup_facts<'a>(
        &'a mut self,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> StartupWorkspaceFuture<'a, WorkspaceFacts, Self::Error> {
        Box::pin(async move { startup_facts(self.conn, company, branch).await })
    }

    fn finance_master_source<'a>(
        &'a mut self,
        company: &'a str,
        chart_id: &'a str,
        currency: &'a str,
    ) -> StartupWorkspaceFuture<
        'a,
        crate::application::startup_workspace::FinanceMasterSource,
        Self::Error,
    > {
        Box::pin(async move { finance_master_source(self.conn, company, chart_id, currency).await })
    }

    fn bootstrap_refs<'a>(
        &'a mut self,
        company: &'a str,
        mapping: &'a PostingConfiguration,
    ) -> StartupWorkspaceFuture<'a, crate::application::startup_workspace::BootstrapRefs, Self::Error>
    {
        Box::pin(async move { bootstrap_refs(self.conn, company, mapping).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(state: &str, starts_at: i64, ends_at: Option<i64>) -> GrantFacts {
        GrantFacts {
            company_id: "c1".into(),
            package_id: "pos".into(),
            package_version: 1,
            state: state.into(),
            starts_at,
            ends_at,
            version: 2,
        }
    }

    #[test]
    fn positional_numbers_markers_in_order() {
        assert_eq!(positional("a=? AND b IN (?,?)"), "a=$1 AND b IN ($2,$3)");
        assert_eq!(positional("SELECT 1"), "SELECT 1");
        assert_eq!(
            positional(QUEUED_ASSIGNMENT_VERSION_SQL)
                .matches('$')
                .count(),
            4
        );
    }

    #[test]
    fn lock_texts_are_closed_share_statements() {
        for sql in [
            WRITER_FENCE_SQL,
            COMMERCE_SETUP_SHARE_SQL,
            COMMERCE_POSTING_SHARE_SQL,
            INVENTORY_POSTING_SHARE_SQL,
            FINANCE_POSTING_READ_SQL,
            QUEUED_IDENTITY_SHARE_SQL,
            QUEUED_ORG_SHARE_SQL,
            QUEUED_PEOPLE_SHARE_SQL,
            SCHEDULED_ROLLOUT_SQL,
            SCHEDULED_RELEASE_SQL,
        ] {
            assert!(sql.starts_with("LOCK TABLE "), "{sql}");
            assert!(sql.ends_with(" MODE"), "{sql}");
            assert!(!sql.contains(';'), "{sql}");
            assert!(!sql.contains('?'), "{sql}");
        }
        assert_eq!(
            pos_sources_sql().expect("startup sources lock plan"),
            "LOCK TABLE pos_settings,pos_registers,pos_catalog,pos_register_catalog,pos_sales,pos_shifts,pos_payments,pos_refunds,pos_postings IN SHARE MODE"
        );
    }

    #[test]
    fn rollout_fragment_follows_the_compiled_artifact() {
        // This checkout's artifact is `unbuilt`: pilot-only fragment.
        assert_eq!(rollout_fragment(), ROLLOUT_ACTIVE_UNBUILT_SQL);
        assert!(ROLLOUT_ACTIVE_SQL.contains("__PMS_RELEASE__"));
        assert!(
            is_release_module("pos")
                && is_release_module("inventory")
                && is_release_module("finance")
        );
        assert!(!is_release_module("executive"));
    }

    #[test]
    fn active_pos_grant_grants_history_and_new_work() {
        let grants = vec![grant("active", 100, None)];
        let now = 1_000;
        for capability in CAPABILITIES {
            assert_eq!(
                purchased_capability(&grants, "c1", capability, "history", now, &[]),
                (true, "GRANTED")
            );
            assert_eq!(
                purchased_capability(&grants, "c1", capability, "new-work", now, &[]),
                (true, "GRANTED")
            );
        }
        // Another company's grant never scopes in.
        assert_eq!(
            purchased_capability(&grants, "c2", "pos.sales", "history", now, &[]),
            (false, "PACKAGE_REQUIRED")
        );
    }

    #[test]
    fn draining_grant_blocks_new_work_but_keeps_history() {
        let grants = vec![grant("draining", 100, Some(500))];
        assert_eq!(
            purchased_capability(&grants, "c1", "pos.sales", "new-work", 1_000, &[]),
            (false, "PACKAGE_DRAINING")
        );
        assert_eq!(
            purchased_capability(&grants, "c1", "pos.sales", "settle-existing", 1_000, &[]),
            (true, "GRANTED")
        );
        assert_eq!(
            purchased_capability(&grants, "c1", "pos.sales", "history", 1_000, &[]),
            (true, "GRANTED")
        );
    }

    #[test]
    fn inactive_without_retained_rights_denies_history() {
        let grants = vec![grant("inactive", 100, None)];
        assert_eq!(
            purchased_capability(&grants, "c1", "pos.sales", "history", 1_000, &[]),
            (false, "PACKAGE_REQUIRED")
        );
        assert_eq!(
            purchased_capability(&grants, "c1", "pos.sales", "new-work", 1_000, &[]),
            (false, "PACKAGE_INACTIVE")
        );
        let retained = vec![HistoryFacts {
            company_id: "c1".into(),
            package_id: "pos".into(),
            package_version: 1,
            source_grant_version: 1,
            source_event_id: "evt-1".into(),
            retained_at: 900,
        }];
        assert_eq!(
            purchased_capability(
                &grants,
                "c1",
                "finance.pos-posting",
                "history",
                1_000,
                &retained
            ),
            (true, "GRANTED")
        );
    }

    #[test]
    fn addon_dependency_must_be_present() {
        let mut addon = grant("active", 100, None);
        addon.package_id = "pos-restaurant".into();
        assert_eq!(
            purchased_capability(
                &[addon.clone()],
                "c1",
                "pos.restaurant",
                "history",
                1_000,
                &[]
            ),
            (false, "DEPENDENCY_REQUIRED")
        );
        assert_eq!(
            purchased_capability(
                &[addon, grant("active", 100, None)],
                "c1",
                "pos.restaurant",
                "history",
                1_000,
                &[]
            ),
            (true, "GRANTED")
        );
    }

    #[test]
    fn revision_source_renders_tuples_sorted_with_phases() {
        let grants = vec![
            GrantFacts {
                company_id: "c1".into(),
                package_id: "pos".into(),
                package_version: 1,
                state: "active".into(),
                starts_at: 100,
                ends_at: None,
                version: 2,
            },
            GrantFacts {
                company_id: "c1".into(),
                package_id: "finance".into(),
                package_version: 1,
                state: "draining".into(),
                starts_at: 5_000,
                ends_at: Some(6_000),
                version: 1,
            },
        ];
        let source = capability_revision_source("c1", &grants, &[], 1_000);
        // Sorted by rendered tuple: "finance" before "pos".
        assert!(source.starts_with("{\"companyId\":\"c1\",\"grants\":["));
        let finance_at = source.find("\"finance\"").expect("finance tuple");
        let pos_at = source.find("\"pos\"").expect("pos tuple");
        assert!(finance_at < pos_at, "{source}");
        assert!(
            source.contains(r#"["finance",1,1,"draining",5000,6000,"future"]"#),
            "{source}"
        );
        assert!(
            source.contains(r#"["pos",1,2,"active",100,null,"current"]"#),
            "{source}"
        );
        assert!(source.ends_with("],\"history\":[]}"), "{source}");
    }

    #[test]
    fn integrity_rows_flip_history_invalid_only_on_truthy() {
        let clean = vec![(
            "integrity".to_owned(),
            "{\"book\":false,\"capture\":false}".to_owned(),
        )];
        assert!(!integrity_invalid(&clean));
        let dirty = vec![(
            "integrity".to_owned(),
            "{\"book\":false,\"capture\":true}".to_owned(),
        )];
        assert!(integrity_invalid(&dirty));
        let other = vec![("invoice:x".to_owned(), "{\"book\":true}".to_owned())];
        assert!(!integrity_invalid(&other));
    }

    #[test]
    fn service_json_keeps_field_order_and_nulls() {
        let effective = serde_json::json!({
            "currency": "THB",
            "chart_id": "ch1",
            "receivable_account_id": "ar1",
            "revenue_account_id": null,
            "output_tax_account_id": "vat1",
            "ignored": "x"
        });
        assert_eq!(
            service_json(&effective),
            "{\"chart_id\":\"ch1\",\"currency\":\"THB\",\"receivable_account_id\":\"ar1\",\"revenue_account_id\":null,\"output_tax_account_id\":\"vat1\"}"
        );
        assert_eq!(service_json(&serde_json::Value::Null), "null");
    }

    #[test]
    fn mapping_image_uses_retained_columns_order() {
        let row = PostingConfiguration {
            chart_id: "ch".into(),
            currency: "THB".into(),
            receivable_account_id: "ar".into(),
            payable_account_id: "ap".into(),
            revenue_account_id: "rev".into(),
            inventory_account_id: "inv".into(),
            clearing_account_id: "clr".into(),
            cogs_account_id: "cogs".into(),
            input_tax_account_id: "itx".into(),
            output_tax_account_id: "otx".into(),
            cash_account_id: "cash".into(),
        };
        assert_eq!(
            mapping_image(&row),
            "{\"chartId\":\"ch\",\"currency\":\"THB\",\"receivableAccountId\":\"ar\",\"payableAccountId\":\"ap\",\"revenueAccountId\":\"rev\",\"inventoryAccountId\":\"inv\",\"clearingAccountId\":\"clr\",\"cogsAccountId\":\"cogs\",\"inputTaxAccountId\":\"itx\",\"outputTaxAccountId\":\"otx\",\"cashAccountId\":\"cash\"}"
        );
    }

    #[test]
    fn catalog_gate_uses_closed_scopes_and_current_list() {
        let mut actor = StartupWorkspaceActor::default();
        let current = vec!["pos.accounting.prepare".to_owned()];
        assert!(has_queued_permission(
            &current,
            "pos.accounting.prepare",
            &actor
        ));
        actor.branch_id = Some("b1".into());
        assert!(!has_queued_permission(
            &current,
            "pos.accounting.prepare",
            &actor
        ));
        assert!(!has_queued_permission(&current, "pos.configure", &actor));
        assert!(has_queued_permission(
            &["pos.configure".to_owned()],
            "pos.configure",
            &actor
        ));
        assert!(!has_queued_permission(
            &current,
            "unknown.permission",
            &actor
        ));
    }

    #[test]
    fn effective_permissions_apply_appointment_rules() {
        let base = vec!["people.read".to_owned(), "pos.read".to_owned()];
        assert_eq!(
            effective_permissions("hr_admin", &base, false),
            vec!["pos.read".to_owned()]
        );
        let granted = effective_permissions("hr_admin", &base, true);
        assert_eq!(granted.first().map(String::as_str), Some("people.read"));
        assert!(granted.contains(&"module.people_payroll.read".to_owned()));
        assert_eq!(effective_permissions("counter", &base, false), base);
    }

    #[test]
    fn state_sql_shapes_bind_positionally() {
        assert!(PURCHASE_FACTS_SQL.contains("company_package_grants"));
        assert!(PURCHASE_FACTS_SQL.contains("company_package_history_rights"));
        assert!(DOCUMENT_STATE_SQL.starts_with("WITH scope AS(SELECT $1::text company_id)"));
        assert!(SALES_HISTORY_SQL.contains("'integrity',jsonb_build_object("));
        assert!(INVENTORY_STATE_SQL.contains("inventory_counts"));
        assert!(FIN_CHARTS_SQL.contains("finance_charts c WHERE c.company_id=$1"));
        assert!(FIN_ACCOUNTS_SQL.contains("finance_accounts a WHERE a.company_id=$1"));
        let source_plan = registry_sql(STARTUP_SOURCE_STATE).expect("catalogue kind");
        assert_eq!(source_plan.matches('?').count(), 13);
        assert_eq!(positional(source_plan).matches('$').count(), 13);
    }

    #[test]
    fn finance_facts_mode_defaults_to_legacy_and_rejects_unknown() {
        assert_eq!(
            finance_facts_mode_from(None).expect("unset"),
            FinanceFactsMode::LegacySharedDb
        );
        assert_eq!(
            finance_facts_mode_from(Some("legacy-shared-db")).expect("legacy"),
            FinanceFactsMode::LegacySharedDb
        );
        assert_eq!(
            finance_facts_mode_from(Some("isolated")).expect("isolated"),
            FinanceFactsMode::Isolated
        );
        let error = finance_facts_mode_from(Some("shared")).expect_err("unknown mode");
        assert_eq!(error.code, "POS_FINANCE_FACTS_MODE_INVALID");
    }

    #[test]
    fn supplied_facts_reduce_without_sql() {
        let facts = FinanceStartupFacts {
            company_id: "c1".into(),
            charts: vec![FinChart {
                id: "chart-1".into(),
                name: "Main".into(),
                base_currency: "THB".into(),
                status: "active".into(),
            }],
            chart_sources: vec!["{\"id\":\"chart-1\"}".into()],
            accounts: vec![],
            account_sources: vec![],
            editions: vec![FinEditionFact {
                id: "defaults-1".into(),
                version: 3,
                status: "approved".into(),
                source: "{\"id\":\"defaults-1\"}".into(),
            }],
            effective: serde_json::json!({
                "approved_sales_defaults_id": "defaults-1",
                "chart_id": "chart-1",
                "currency": "THB"
            }),
            money: vec![],
            history: vec![(
                "integrity".into(),
                "{\"allocation\":true}".into(),
            )],
        };
        let mirrored =
            commerce_finance_state_with_facts("c1", facts.clone()).expect("matching company");
        assert_eq!(
            mirrored.expected_sales_defaults,
            Some(("defaults-1".to_owned(), 3))
        );
        assert!(mirrored.has_defaults);
        assert!(!mirrored.defaults_blocked);
        assert!(mirrored.history_invalid);
        let retained = finance_retained_with_facts("c1", facts).expect("matching company");
        assert_eq!(
            retained.expected_sales_defaults_json,
            "{\"id\":\"defaults-1\",\"version\":3}"
        );
        assert!(retained.history_invalid);
        assert_eq!(
            finance_facts_unsupplied().code,
            "POS_FINANCE_FACTS_UNSUPPLIED"
        );
    }

    #[test]
    fn supplied_facts_reject_company_mismatch_and_unpaired_sources() {
        fn facts() -> FinanceStartupFacts {
            FinanceStartupFacts {
                company_id: "c1".into(),
                charts: vec![FinChart {
                    id: "chart-1".into(),
                    name: "Main".into(),
                    base_currency: "THB".into(),
                    status: "active".into(),
                }],
                chart_sources: vec!["{\"id\":\"chart-1\"}".into()],
                accounts: vec![FinAccount {
                    id: "acc-1".into(),
                    chart_id: "chart-1".into(),
                    code: "1000".into(),
                    name: "Cash".into(),
                    category: "asset".into(),
                    currency: None,
                    control_kind: "none".into(),
                    status: "active".into(),
                }],
                account_sources: vec!["{\"id\":\"acc-1\"}".into()],
                editions: vec![],
                effective: serde_json::Value::Null,
                money: vec![],
                history: vec![],
            }
        }
        let wrong_company = commerce_finance_state_with_facts("c2", facts())
            .map(|_| ())
            .expect_err("foreign company facts");
        assert_eq!(wrong_company.code, "POS_STARTUP_FACTS_UNAVAILABLE");
        let retained_wrong = finance_retained_with_facts("c2", facts())
            .map(|_| ())
            .expect_err("foreign company retained facts");
        assert_eq!(retained_wrong.code, "POS_STARTUP_FACTS_UNAVAILABLE");
        let mut unpaired_charts = facts();
        unpaired_charts.chart_sources.pop();
        let chart_error = commerce_finance_state_with_facts("c1", unpaired_charts)
            .map(|_| ())
            .expect_err("unpaired chart sources");
        assert_eq!(chart_error.code, "POS_STARTUP_FACTS_UNAVAILABLE");
        let mut unpaired_accounts = facts();
        unpaired_accounts.account_sources.pop();
        let account_error = commerce_finance_state_with_facts("c1", unpaired_accounts)
            .map(|_| ())
            .expect_err("unpaired account sources");
        assert_eq!(account_error.code, "POS_STARTUP_FACTS_UNAVAILABLE");
        assert!(commerce_finance_state_with_facts("c1", facts()).is_ok());
    }
}
