//! First Pg `WsBackend` port (the leave `*_on` shape, r14r52 spec):
//! caller-transaction executors for the primitives whose SQL or
//! planner already exists, plus the pure Company-HR pre-gate and
//! purpose resolution. The caller owns the Holding transaction; this
//! backend holds no pool and opens no unit of work, so proof inserts
//! roll back with the writer (r12i22 deferred item 1).
//!
//! Landed here: `schema_on` (P-5), `receipt_on` (P-10 receipt arm),
//! `source_witness_on`/`placement_witness_on` (P-11, via the
//! `native_read_sql` registry), `active_staff_person_on` (P-9,
//! exactly-one semantics over the `staff_facts` predicate with the
//! correct projection), `person_image_on` (P-14, the lane-9 SQL on
//! the caller connection), `evidence_on` (P-15, the Workflow wave3
//! evidence statement renumbered), `starter_insert_on` /
//! `placement_insert_on` (P-17 same-connection staging; the caller
//! requires `rows_affected == 1`), the `state` holding reads
//! (P-6 arm: `resolve_account_id_on` + `state_reads_on`, both
//! consumers), `directory_person_on` (P-12 read arm over
//! `RD_ORG_DIRECTORY_PERSON`), `ws_releases` +
//! `require_company_hr` + `require_company_hr_scope` (the pure
//! parts of P-3), the purpose helpers (P-4 resolution arm),
//! `access_on`/`purchase_flags_on`/`require_purchases_on` plus
//! `ws_boundaries` key priming (P-4 on-connection arm over the
//! commercial reader, an owned dependency), the owner lock arms
//! of P-2 (`lock_on`, receipts/sources/table locks in TS order),
//! and the tx-scoped unit/binding registry (P-16: `WsUnitRegistry`
//! with `WsUnitIdentity`/`WsNativeBinding`/`WsOwnedSelfDirectory`
//! pure semantics, plus the `self_directory_image_on` /
//! `owned_source_on` / `authority_retains_owned_on` DB arms).
//!
//! `PgWsPoolBackend` below is the production pool-backed `WsBackend`
//! (the people-options pool shape): each trait method runs one
//! serializable pool transaction over these `*_on` primitives, the
//! embedded Organization/Identity subject SQL of the owning crates,
//! and the `directory_lifecycle` writers under a binding registry.
//! Still deferred to composition: the sealed-actor expansion (P-1;
//! the pool backend synthesizes its identity from the bounded header
//! actor — no holding role/authority/IAM person, so the owned
//! self-directory effect never registers), the composed Company-HR
//! DB arm (P-3: queued/company authority + release assertions), the
//! cross-owner lock arms (P-2: commercial settlement/fence,
//! organization locks, queued-authority and PMS locks), purchase
//! boundary priming/finalization and the final authority re-check
//! (P-18), and the single-transaction binding that sequences all
//! arms per operation. The lane-9 fail-closed image validation
//! (`validate_image`) stays with the lane-9 owner port;
//! `person_image_on` returns the raw scalar the engine compares
//! verbatim within one transaction.

use super::application::{
    LearningWorkerStartupFuture, WsAccess, WsAccount, WsBackend, WsConsumer, WsDirectoryRequest,
    WsEngagement, WsManager, WsNode, WsPerson, WsPlacement, WsPosition, WsPurpose, WsSource,
    WsState, ws_policy,
};
use super::directory_lifecycle::{
    FixedClock, OnAuthority, UuidIds, cancel_lifecycle_on, command_actor, preview_lifecycle_on,
    save_directory_person_on, save_lifecycle_on,
};
use super::domain::{LearningWorkerStartupActor, LearningWorkerStartupSelection, unavailable};
use super::postgres::{SQL_WORKER_STARTUP_RECEIPT, SQL_WORKER_STARTUP_SCHEMA};
use crate::adapters::native_lane_9::SQL_PERSON_IMAGE;
use crate::adapters::native_lock_sql::{
    PP_LOCK_PROJECT_WORKER_RECEIPTS_SHARE, PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER,
    PP_LOCK_PROJECT_WORKER_SOURCES_SHARE, PP_LOCK_PROJECT_WORKER_SOURCES_WRITER,
    PP_LOCK_TABLE_PROJECT_STARTUP, lock_statement,
};
use crate::adapters::native_read_sql::{
    RD_ORG_DIRECTORY_PERSON, RD_PROJECT_ACTIVE_SOURCES, RD_PROJECT_ENGAGEMENTS, RD_PROJECT_PEOPLE,
    RD_PROJECT_WORKER_ACCOUNT_LEARN, RD_PROJECT_WORKER_ACCOUNT_PROJECTS,
    RD_PROJECT_WORKER_MARKED_LEARN, RD_PROJECT_WORKER_MARKED_PROJECTS,
    RD_PROJECT_WORKER_OWNED_SOURCE_LEARN, RD_PROJECT_WORKER_OWNED_SOURCE_PROJECTS,
    RD_PROJECT_WORKER_PERSON, RD_PROJECT_WORKER_PERSON_USER, RD_PROJECT_WORKER_PLACEMENTS_LEARN,
    RD_PROJECT_WORKER_PLACEMENTS_PROJECTS, RD_PROJECT_WORKER_SELF_DIRECTORY_IMAGE,
    RD_PROJECT_WORKER_STARTER_LEARN, RD_PROJECT_WORKER_STARTER_PROJECTS,
    RD_WORKER_STARTUP_PLACEMENT_LEARN, RD_WORKER_STARTUP_PLACEMENT_PROJECTS,
    RD_WORKER_STARTUP_SOURCE_LEARN, RD_WORKER_STARTUP_SOURCE_PROJECTS, read_statement,
};
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, PurchasedAccess,
};
use erpx_commercial_server::public::purchase_command_boundary::{
    PurchaseCommandBoundary, PurchaseCommandScope,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandJson, PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput,
    WorkflowRequest,
};
use serde_json::{Value, json};
use sqlx::{Column, PgConnection, Row};
use std::sync::Arc;

/// Command evidence image (`wf_native_project_worker_command_evidence`,
/// Workflow wave3 planner; `?` renumbered to `$1..$6`). Binds
/// `[recordId, companyId]` three times, in TS order.
pub const SQL_WORKER_STARTUP_EVIDENCE: &str = "SELECT jsonb_build_object('receipts',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.command_id) FROM command_receipts r WHERE r.record_id=$1 AND r.authority_json::jsonb->>'companyId'=$2),'audit',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM audit_events a JOIN command_receipts r ON r.command_id=a.command_id WHERE a.record_id=$3 AND r.authority_json::jsonb->>'companyId'=$4),'outbox',(SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM outbox_events o WHERE o.aggregate_id=$5 AND o.payload_json::jsonb->>'companyId'=$6))::text image";

/// Active-staff person read (`activeStaff` narrowed, r14r52 2.3):
/// the `staff_facts::active_staff` predicate, selecting `p.id` so
/// the caller can enforce exactly-one semantics (the existing
/// `LIMIT 1` branch/department projection is the wrong shape here).
/// `LIMIT 2` bounds the fetch; two rows already prove ambiguity.
pub const SQL_ACTIVE_STAFF_PERSON: &str = "SELECT p.id FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ORDER BY p.legal_name,e.start_date DESC,e.id LIMIT 2";

pub const SQL_WORKER_STARTUP_PURCHASE_LOCKS: &str = "LOCK TABLE company_package_grants,company_package_history_rights IN SHARE MODE NOWAIT";

pub const SQL_WORKER_STARTUP_RELEASE_LOCKS: &str = "LOCK TABLE company_feature_rollouts,company_release_acceptances,company_release_gate_reviews,company_release_revisions,company_legal_release_revisions,engineering_verification_contexts,company_business_acceptance,assignments,organization_nodes,finance_charts,commerce_settings,pos_settings,pms_properties,hr_pay_groups IN SHARE MODE NOWAIT";

pub const SQL_WORKER_STARTUP_ENGINEERING: &str = "SELECT EXISTS(SELECT 1 FROM engineering_verification_contexts e WHERE e.company_id=$1 AND e.enabled AND e.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND e.run_id ~ '^[a-f0-9]{12}$' AND e.source_fingerprint ~ '^[a-f0-9]{64}$' AND e.release_manifest_sha256 ~ '^[a-f0-9]{64}$' AND e.software_version='release-'||e.source_fingerprint AND current_database() IN ('erpx_browser_'||e.run_id||'_h001_db','erpx_browser_'||e.run_id||'_h002_db','erpx_browser_'||e.run_id||'_h003_db'))";

pub const SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_BUILT: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version=$3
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
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version=$3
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

pub const SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_UNBUILT: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)"#;

/// Renumber registry `?` placeholders to sqlx `$n`, in order (the
/// leave `preview::numbered` precedent, owner-local copy).
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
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

/// Per-consumer production releases the Company-HR gate asserts
/// (`workerStartupSourcePolicy.releases`, TS unit.ts:52); the stdin
/// `WsPolicy` carries no `releases` field (r14r52 2.1).
pub fn ws_releases(consumer: WsConsumer) -> [&'static str; 2] {
    match consumer {
        WsConsumer::Learn => ["learning", "people_payroll"],
        WsConsumer::Projects => ["projects", "people_payroll"],
    }
}

fn company_hr_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_HR_REQUIRED",
        "Use a current Company HR and Organization assignment.",
    )
}

/// Pure Company-HR pre-gate over the bounded header actor
/// (TS unit.ts:48): both permissions must be present. The
/// beta/scope/branch/department rejection and the queued/company
/// authority sequencing need the sealed actor (P-1/P-3 DB arm) and
/// run in composition; this gate never substitutes for them.
pub fn require_company_hr(actor: &LearningWorkerStartupActor) -> Result<(), BusinessError> {
    let has = |permission: &str| actor.permissions.iter().any(|held| held == permission);
    if has("people.manage") && has("organization.manage") {
        Ok(())
    } else {
        Err(company_hr_required())
    }
}

pub fn require_pool_hr(
    holding_id: &str,
    actor: &LearningWorkerStartupActor,
) -> Result<(), BusinessError> {
    require_pool_hr_beta(holding_id, actor, false)
}

pub fn require_pool_hr_beta(
    holding_id: &str,
    actor: &LearningWorkerStartupActor,
    beta: bool,
) -> Result<(), BusinessError> {
    require_company_hr(actor)?;
    if actor.authority.is_none() {
        return Err(company_hr_required());
    }
    require_company_hr_scope(
        &synthetic_identity(holding_id, actor),
        beta,
        &actor.assignment_scope_kind,
    )
}

fn release_module(module: &str) -> bool {
    module == "people_payroll"
}

fn registered_module(module: &str) -> bool {
    matches!(module, "learning" | "projects" | "people_payroll")
}

fn release_decision(
    production: bool,
    module: &str,
    engineering: bool,
    active: bool,
) -> Result<(), BusinessError> {
    if !production {
        return Ok(());
    }
    if registered_module(module) && engineering {
        return Ok(());
    }
    if !release_module(module) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FEATURE_COMING_SOON",
            "This feature is outside the approved release scopes",
        ));
    }
    if !active {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FEATURE_COMING_SOON",
            "This company has not activated this workflow for the pilot",
        ));
    }
    Ok(())
}

fn release_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn valid_release(version: &str) -> bool {
    version.strip_prefix("release-").is_some_and(|hex| {
        hex.len() == 64
            && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

fn module_active_sql_for(version: &str) -> (String, Option<String>) {
    let (predicate, bind) = if version != "unbuilt" && valid_release(version) {
        (
            SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_BUILT.to_owned(),
            Some(version.to_owned()),
        )
    } else {
        (SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_UNBUILT.to_owned(), None)
    };
    (
        format!(
            "SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=$1 AND f.module_id=$2 AND {predicate} FOR SHARE"
        ),
        bind,
    )
}

fn module_active_sql() -> (String, Option<String>) {
    module_active_sql_for(release_version())
}

fn production_gate(env: Option<&str>) -> bool {
    !matches!(env, Some("development" | "test"))
}

pub async fn require_releases_on(
    connection: &mut PgConnection,
    company_id: &str,
    consumer: WsConsumer,
) -> Result<(), BusinessError> {
    let production = production_gate(std::env::var("NODE_ENV").ok().as_deref());
    if !production {
        return Ok(());
    }
    sqlx::query(SQL_WORKER_STARTUP_RELEASE_LOCKS)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let engineering: bool = sqlx::query_scalar(SQL_WORKER_STARTUP_ENGINEERING)
        .bind(company_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    for module in ws_releases(consumer) {
        let bypass = registered_module(module) && engineering;
        let active = if release_module(module) && !bypass {
            let (sql, bind) = module_active_sql();
            let row: Option<i32> = match bind {
                Some(version) => {
                    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                        .bind(company_id)
                        .bind(module)
                        .bind(version)
                        .fetch_optional(&mut *connection)
                        .await
                }
                None => {
                    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                        .bind(company_id)
                        .bind(module)
                        .fetch_optional(&mut *connection)
                        .await
                }
            }
            .map_err(|_| unavailable())?;
            row.is_some()
        } else {
            false
        };
        release_decision(production, module, engineering, active)?;
    }
    Ok(())
}

/// Prepare/submit purpose (TS `worker-startup.ts:66`): a prior own
/// receipt replays under `history`, fresh work under `new-work`.
pub fn history_purpose(has_receipt: bool) -> WsPurpose {
    if has_receipt {
        WsPurpose::History
    } else {
        WsPurpose::NewWork
    }
}

/// Cancel purpose (TS `worker-startup.ts:107`): a prior own receipt
/// replays under `history`, fresh work settles existing rows.
pub fn cancel_purpose(has_receipt: bool) -> WsPurpose {
    if has_receipt {
        WsPurpose::History
    } else {
        WsPurpose::SettleExisting
    }
}

/// Company-HR scope rejection (TS unit.ts:49,51): beta actors,
/// non-`holding` scopes and branch/department-scoped actors are
/// refused. Composition supplies `beta`/`scope_kind` from the
/// sealed actor (P-1) and re-runs this for the current actor
/// (P-3); an empty branch/department is no scope (JS truthiness).
pub fn require_company_hr_scope(
    identity: &WsUnitIdentity,
    beta: bool,
    scope_kind: &str,
) -> Result<(), BusinessError> {
    let scoped = |value: &Option<String>| value.as_deref().is_some_and(|v| !v.is_empty());
    if beta
        || scope_kind != "holding"
        || scoped(&identity.branch_id)
        || scoped(&identity.department_id)
    {
        return Err(company_hr_required());
    }
    Ok(())
}

/// Purchase unit key (TS unit.ts:68): one fresh uuid per op.
pub fn ws_purchase_unit_key(uuid: &str) -> String {
    format!("project-worker:{uuid}")
}

/// Per-capability boundary keys in `ws_policy` capability order
/// (TS unit.ts:68): `{unitKey}:0`, `{unitKey}:1`.
pub fn ws_boundary_keys(unit_key: &str) -> [String; 2] {
    [format!("{unit_key}:0"), format!("{unit_key}:1")]
}

fn capability_purpose(purpose: WsPurpose) -> CapabilityPurpose {
    match purpose {
        WsPurpose::History => CapabilityPurpose::History,
        WsPurpose::NewWork => CapabilityPurpose::NewWork,
        WsPurpose::SettleExisting => CapabilityPurpose::SettleExisting,
    }
}

/// Prime the two write-op purchase boundaries (P-4): one
/// `PurchaseCommandBoundary` per consumer capability, in policy
/// order, keyed by `ws_boundary_keys`. Composition runs `begin`
/// on both before the op and `finish`/`cleanup` after (P-18);
/// `Disabled` mode yields `None` entries exactly as
/// `PurchaseCommandBoundary::new` does.
pub fn ws_boundaries(
    mode: PackageEnforcementMode,
    consumer: WsConsumer,
    company_id: CompanyId,
    purpose: WsPurpose,
    unit_key: &str,
) -> Result<Vec<Option<PurchaseCommandBoundary>>, BusinessError> {
    let policy = ws_policy(consumer);
    let keys = ws_boundary_keys(unit_key);
    policy
        .capabilities
        .iter()
        .zip(keys.iter())
        .map(|(capability, key)| {
            PurchaseCommandBoundary::new(
                mode,
                key.clone(),
                PurchaseCommandScope {
                    company_id: company_id.clone(),
                    capability: (*capability).to_owned(),
                    purpose: capability_purpose(purpose),
                },
            )
        })
        .collect()
}

fn unit_mismatch(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECT_WORKER_UNIT_MISMATCH",
        message,
    )
}

fn unit_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECT_WORKER_UNIT_REQUIRED",
        "The original worker command requires its owned Holding unit.",
    )
}

/// Owner-side projection of the sealed current actor (P-1 shape
/// filled by composition, P-16 identity): the fields the TS unit
/// identity and authority image stringify
/// (`project-worker-startup-binding.ts:11`, unit.ts:27).
/// `role`/`authority`/`iam` are carried as JSON values exactly as
/// the sealed actor serializes them; absent authority/iam is
/// `Value::Null` (TS `?? null`).
#[derive(Clone, Debug, PartialEq)]
pub struct WsUnitIdentity {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: Value,
    pub authority: Value,
    pub iam: Value,
    pub assignment_scope_kind: String,
    pub assignment_scope_node_id: Option<String>,
}

fn optional_text(value: &Option<String>) -> Value {
    value
        .as_ref()
        .map(|text| Value::String(text.clone()))
        .unwrap_or(Value::Null)
}

fn authority_image(identity: &WsUnitIdentity, iam: &Value) -> String {
    let fields = vec![
        json!(identity.holding_id),
        json!(identity.company_id),
        optional_text(&identity.branch_id),
        optional_text(&identity.department_id),
        json!(identity.user_id),
        json!(identity.assignment_id),
        identity.role.clone(),
        identity.authority.clone(),
        iam.clone(),
    ];
    serde_json::to_string(&Value::Array(fields)).unwrap_or_default()
}

impl WsUnitIdentity {
    /// TS `identity(actor)` / `projectWorkerAuthorityImage` string.
    pub fn image(&self) -> String {
        authority_image(self, &self.iam)
    }

    /// Expected image when only `iam.personId` becomes
    /// `person_id` (TS unit.ts:32 spread); a non-object iam
    /// spreads to `{personId}` as in JS.
    pub fn image_with_iam_person(&self, person_id: &str) -> String {
        let mut iam = match &self.iam {
            Value::Object(map) => Value::Object(map.clone()),
            _ => json!({}),
        };
        if let Value::Object(map) = &mut iam {
            map.insert("personId".to_owned(), json!(person_id));
        }
        authority_image(self, &iam)
    }

    /// True only when iam is an object whose `personId` is
    /// explicitly null (TS `actor.iam?.personId===null`).
    pub fn iam_person_is_null(&self) -> bool {
        self.iam.get("personId") == Some(&Value::Null)
    }

    /// `iam.personId` when it is a string.
    pub fn iam_person_id(&self) -> Option<&str> {
        self.iam.get("personId").and_then(Value::as_str)
    }
}

/// Native-command binding (TS binding.ts:12): the closed writer
/// call inside one registered unit. `input` substitutes the
/// replay/commit fingerprint input; `proof` is injected into the
/// committed result under `marker`.
#[derive(Clone, Debug, PartialEq)]
pub struct WsNativeBinding {
    pub key: String,
    pub operation: String,
    pub input: Value,
    pub marker: String,
    pub proof: Value,
}

impl WsNativeBinding {
    /// Committed result with `result[marker] = proof` (TS
    /// binding.ts:30); non-object results pass through unchanged.
    pub fn mark_result(&self, result: Value) -> Value {
        match result {
            Value::Object(mut map) => {
                map.insert(self.marker.clone(), self.proof.clone());
                Value::Object(map)
            }
            other => other,
        }
    }
}

/// Owned self-directory effect (TS binding.ts:14): registered
/// once when a qualifying directory result links the actor's own
/// account; `image` is the self-directory fingerprint captured
/// at registration (`self_directory_image_on`).
#[derive(Clone, Debug, PartialEq)]
pub struct WsOwnedSelfDirectory {
    pub key: String,
    pub operation: String,
    pub proof: Value,
    pub image: Option<String>,
}

/// Whether a directory result registers the owned effect (TS
/// binding.ts:23): startup proof kind for either consumer, the
/// actor's own account, an explicitly-null iam person, and not
/// the submit operation.
pub fn ws_owned_eligible(proof: &Value, operation: &str, actor_user_id: &str, iam: &Value) -> bool {
    let kind = proof.get("kind").and_then(Value::as_str);
    (kind == Some("project-worker-startup") || kind == Some("learning-worker-startup"))
        && proof.get("accountId").and_then(Value::as_str) == Some(actor_user_id)
        && iam.get("personId") == Some(&Value::Null)
        && operation != "people.lifecycle.submit"
}

/// Tx-scoped unit/binding registry (P-16, TS binding.ts:21-24):
/// one identity per unit, at most one active native-command
/// binding, at most one owned-self-directory effect. Composition
/// owns one registry per operation transaction and calls
/// `release` at tx end (TS `finally`).
#[derive(Clone, Debug, Default)]
pub struct WsUnitRegistry {
    identity: Option<WsUnitIdentity>,
    consumer: Option<WsConsumer>,
    binding: Option<WsNativeBinding>,
    owned: Option<WsOwnedSelfDirectory>,
}

impl WsUnitRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Consumer fixed at registration, if any.
    pub fn consumer(&self) -> Option<WsConsumer> {
        self.consumer
    }

    /// Register the unit identity; a second registration on the
    /// same unit is `PROJECT_WORKER_UNIT_MISMATCH` (binding.ts:21).
    pub fn register(
        &mut self,
        identity: WsUnitIdentity,
        consumer: WsConsumer,
    ) -> Result<(), BusinessError> {
        if self.identity.is_some() {
            return Err(unit_mismatch(
                "The worker starter requires its own Holding unit.",
            ));
        }
        self.identity = Some(identity);
        self.consumer = Some(consumer);
        Ok(())
    }

    /// Require the registered identity by image equality (TS
    /// `requireProjectWorkerUnit`).
    pub fn require(&self, identity: &WsUnitIdentity) -> Result<(), BusinessError> {
        match &self.identity {
            Some(current) if current.image() == identity.image() => Ok(()),
            _ => Err(unit_required()),
        }
    }

    /// Set the single active binding: unit check, then proof
    /// kind/marker must belong to the registered consumer's
    /// policy (either kind with either marker, TS binding.ts:23),
    /// then the single-binding rule.
    pub fn set_binding(
        &mut self,
        identity: &WsUnitIdentity,
        binding: WsNativeBinding,
    ) -> Result<(), BusinessError> {
        self.require(identity)?;
        let policy = ws_policy(self.consumer.ok_or_else(unit_required)?);
        let kind = binding.proof.get("kind").and_then(Value::as_str);
        let kind_ok = kind == Some(policy.startup_kind) || kind == Some(policy.placement_kind);
        let marker_ok =
            binding.marker == policy.startup_marker || binding.marker == policy.placement_marker;
        if !kind_ok || !marker_ok {
            return Err(unit_mismatch(
                "The fixed worker source cannot borrow another consumer’s proof.",
            ));
        }
        if self.binding.is_some() {
            return Err(unit_mismatch(
                "A different native command cannot borrow this unit.",
            ));
        }
        self.binding = Some(binding);
        Ok(())
    }

    /// Clear the active binding (TS `finally` in
    /// `withProjectWorkerNativeCommand`).
    pub fn clear_binding(&mut self) {
        self.binding = None;
    }

    /// Require the active binding for `(key, operation)` (TS
    /// `requireProjectWorkerNativeCommand`).
    pub fn require_binding(
        &self,
        identity: &WsUnitIdentity,
        key: &str,
        operation: &str,
    ) -> Result<&WsNativeBinding, BusinessError> {
        self.require(identity)?;
        match &self.binding {
            Some(binding) if binding.key == key && binding.operation == operation => Ok(binding),
            _ => Err(unit_mismatch(
                "The original native command binding changed.",
            )),
        }
    }

    /// Fingerprint input with binding substitution (TS
    /// binding.ts:29): the binding input while bound.
    pub fn binding_input(
        &self,
        identity: &WsUnitIdentity,
        key: &str,
        operation: &str,
        fallback: &Value,
    ) -> Result<Value, BusinessError> {
        match self.require_binding(identity, key, operation) {
            Ok(binding) => Ok(binding.input.clone()),
            Err(error) if self.binding.is_some() => Err(error),
            Err(_) => Ok(fallback.clone()),
        }
    }

    /// Committed result with marker injection (TS binding.ts:30).
    pub fn mark_result(
        &self,
        identity: &WsUnitIdentity,
        key: &str,
        operation: &str,
        result: Value,
    ) -> Result<Value, BusinessError> {
        let binding = self.require_binding(identity, key, operation)?;
        Ok(binding.mark_result(result))
    }

    /// Register the owned effect; a second one is a mismatch
    /// (TS binding.ts:23).
    pub fn register_owned(
        &mut self,
        identity: &WsUnitIdentity,
        effect: WsOwnedSelfDirectory,
    ) -> Result<(), BusinessError> {
        self.require(identity)?;
        if self.owned.is_some() {
            return Err(unit_mismatch(
                "A second self Directory result cannot replace this unit’s original effect.",
            ));
        }
        self.owned = Some(effect);
        Ok(())
    }

    /// The owned effect for the registered identity, if any (TS
    /// `projectWorkerOwnedSelfDirectory`).
    pub fn owned(
        &self,
        identity: &WsUnitIdentity,
    ) -> Result<Option<&WsOwnedSelfDirectory>, BusinessError> {
        self.require(identity)?;
        Ok(self.owned.as_ref())
    }

    /// Release the unit (TS register return cleanup): identity,
    /// binding and owned effect all clear.
    pub fn release(&mut self) {
        self.identity = None;
        self.consumer = None;
        self.binding = None;
        self.owned = None;
    }
}

fn purchase_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// `{recordId, resultJson, requestHash}` receipt value (trait doc,
/// application.rs:300); `resultJson` is parsed when it is JSON text
/// and kept as the raw string otherwise.
fn receipt_value(record_id: &str, result_json: &str, request_hash: &str) -> Value {
    let parsed = serde_json::from_str(result_json).unwrap_or_else(|_| json!(result_json));
    json!({
        "recordId": record_id,
        "resultJson": parsed,
        "requestHash": request_hash,
    })
}

/// Holding-database arm of `state` (P-6): every read TS
/// `projectWorkerState` runs on the Holding database. Composition
/// fills `WsState.account` (identity subject, P-7) and
/// `nodes`/`levels`/`positions`/`org_image` (organization source,
/// P-8) around this struct; field semantics match `WsState`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WsHoldingState {
    pub retained_selection: bool,
    pub person: Option<WsPerson>,
    pub people: Vec<WsPerson>,
    pub engagement: Option<WsEngagement>,
    pub engagements: Vec<WsEngagement>,
    pub managers: Vec<WsManager>,
    pub source: Option<WsSource>,
    pub starter_count: usize,
    pub placements: Vec<WsPlacement>,
    pub marked: bool,
}

fn text_of(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i64>, _>(column)
                .ok()
                .flatten()
                .map(|value| value.to_string())
        })
}

fn int_of(row: &sqlx::postgres::PgRow, column: &str) -> i64 {
    row.try_get::<Option<i64>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i32>, _>(column)
                .ok()
                .flatten()
                .map(i64::from)
        })
        .unwrap_or_default()
}

fn person_of(row: &sqlx::postgres::PgRow) -> WsPerson {
    WsPerson {
        id: text_of(row, "id").unwrap_or_default(),
        legal_name: text_of(row, "legal_name").unwrap_or_default(),
        version: int_of(row, "version"),
        user_id: text_of(row, "user_id"),
    }
}

fn engagement_of(row: &sqlx::postgres::PgRow) -> WsEngagement {
    WsEngagement {
        id: text_of(row, "id").unwrap_or_default(),
        version: int_of(row, "version"),
        status: text_of(row, "status").unwrap_or_default(),
        worker_type: text_of(row, "worker_type").unwrap_or_default(),
        branch_id: text_of(row, "branch_id"),
        department_id: text_of(row, "department_id"),
        position_id: text_of(row, "position_id"),
        level_id: text_of(row, "level_id"),
        manager_person_id: text_of(row, "manager_person_id"),
        start_date: text_of(row, "start_date").unwrap_or_default(),
        end_date: text_of(row, "end_date"),
        currency: text_of(row, "currency").unwrap_or_default(),
        job_title: text_of(row, "job_title").unwrap_or_default(),
    }
}

/// Registry rows on the caller connection; refuse a bind-count
/// drift instead of letting sqlx fail opaquely.
async fn rows_on(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let statement = read_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = numbered(statement.sql);
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for bind in binds {
        query = query.bind(*bind);
    }
    query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())
}

/// Caller-transaction Pg backend primitives. Unit struct: the
/// connection (and transaction) is supplied per call by composition.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgWsBackend;

impl PgWsBackend {
    /// Schema witness (P-5): binds `[starterTable, placementTable]`
    /// from the fixed consumer policy, returns `ready`.
    pub async fn schema_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
    ) -> Result<bool, BusinessError> {
        let policy = ws_policy(consumer);
        sqlx::query_scalar::<_, bool>(SQL_WORKER_STARTUP_SCHEMA)
            .bind(policy.starter_table)
            .bind(policy.placement_table)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())
    }

    /// Own-receipt history read (P-10 receipt arm): binds
    /// `[key, operation, actorId, companyId]`; `None` = fresh work.
    pub async fn receipt_on(
        &self,
        connection: &mut PgConnection,
        actor: &LearningWorkerStartupActor,
        key: &str,
        operation: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let row = sqlx::query(SQL_WORKER_STARTUP_RECEIPT)
            .bind(key)
            .bind(operation)
            .bind(actor.user_id.as_str())
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(row.map(|row| {
            let record_id: String = row.try_get("record_id").unwrap_or_default();
            // `result_json` is text in the owner schema; tolerate a
            // JSONB projection by stringifying the decoded value.
            let result_json: String = row
                .try_get("result_json")
                .or_else(|_| {
                    row.try_get::<Value, _>("result_json")
                        .map(|value| value.to_string())
                })
                .unwrap_or_default();
            let request_hash: String = row.try_get("request_hash").unwrap_or_default();
            receipt_value(&record_id, &result_json, &request_hash)
        }))
    }

    /// Starter source witness (P-11): the `rd_worker_startup_source_*`
    /// statement for the consumer is non-empty. Binds
    /// `[companyId, personId, key, accountId]`.
    pub async fn source_witness_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        company_id: &str,
        person_id: &str,
        key: &str,
        account_id: &str,
    ) -> Result<bool, BusinessError> {
        let kind = match consumer {
            WsConsumer::Learn => RD_WORKER_STARTUP_SOURCE_LEARN,
            WsConsumer::Projects => RD_WORKER_STARTUP_SOURCE_PROJECTS,
        };
        let statement = read_statement(kind).ok_or_else(unavailable)?;
        if statement.bind_count != 4 {
            return Err(unavailable());
        }
        let row: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(numbered(statement.sql)))
            .bind(company_id)
            .bind(person_id)
            .bind(key)
            .bind(account_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(row.is_some())
    }

    /// Placement witness (P-11): the `rd_worker_startup_placement_*`
    /// statement for the consumer is non-empty. Binds
    /// `[companyId, resultId, key]`. A missing row is `Ok(false)`;
    /// only infrastructure failure is `Err` (engine.rs:944 swallows
    /// errors to `false`, so both readings agree there).
    pub async fn placement_witness_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        company_id: &str,
        result_id: &str,
        key: &str,
    ) -> Result<bool, BusinessError> {
        let kind = match consumer {
            WsConsumer::Learn => RD_WORKER_STARTUP_PLACEMENT_LEARN,
            WsConsumer::Projects => RD_WORKER_STARTUP_PLACEMENT_PROJECTS,
        };
        let statement = read_statement(kind).ok_or_else(unavailable)?;
        if statement.bind_count != 3 {
            return Err(unavailable());
        }
        let row: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(numbered(statement.sql)))
            .bind(company_id)
            .bind(result_id)
            .bind(key)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(row.is_some())
    }

    /// Exactly-one active-staff person (P-9): `Some(person_id)` only
    /// when precisely one active, unmerged engagement row resolves;
    /// zero or multiple rows map to `None` (the engine's not-ready).
    pub async fn active_staff_person_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        user_id: &str,
    ) -> Result<Option<String>, BusinessError> {
        let rows: Vec<String> = sqlx::query_scalar(SQL_ACTIVE_STAFF_PERSON)
            .bind(company_id)
            .bind(user_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(match rows.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        })
    }

    /// Person image on the caller connection (P-14): the lane-9
    /// statement verbatim, seven `[personId, companyId]` bind pairs.
    /// A missing row maps to `""` (same-backend equality semantics,
    /// r14r52 2.11 note applies to the evidence pair below).
    pub async fn person_image_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        person_id: &str,
    ) -> Result<String, BusinessError> {
        let mut query = sqlx::query_scalar::<_, String>(SQL_PERSON_IMAGE);
        for _ in 0..7 {
            query = query.bind(person_id).bind(company_id);
        }
        query
            .fetch_optional(&mut *connection)
            .await
            .map(|row| row.unwrap_or_default())
            .map_err(|_| unavailable())
    }

    /// Command evidence image (P-15): binds `[recordId, companyId]`
    /// three times; SQL NULL/missing maps to `""` consistently, so
    /// capture/verify equality inside one backend is preserved.
    pub async fn evidence_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        record_id: &str,
    ) -> Result<String, BusinessError> {
        sqlx::query_scalar::<_, String>(SQL_WORKER_STARTUP_EVIDENCE)
            .bind(record_id)
            .bind(company_id)
            .bind(record_id)
            .bind(company_id)
            .bind(record_id)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await
            .map(|row| row.unwrap_or_default())
            .map_err(|_| unavailable())
    }

    /// Starter proof insert on the caller connection (P-17). Binds
    /// `[personId, companyId, accountId, engagementId, key,
    /// proofJson, key, operation, personId]`; `proofJson` is the
    /// compact `proof.to_string()` the engine built. The caller
    /// requires `rows_affected == 1` (0 means the receipt row is
    /// absent/mismatched; the engine maps that to `SOURCE_CHANGED`).
    #[allow(clippy::too_many_arguments)]
    pub async fn starter_insert_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        person_id: &str,
        company_id: &str,
        account_id: &str,
        engagement_id: &str,
        key: &str,
        proof_json: &str,
        operation: &str,
    ) -> Result<u64, BusinessError> {
        let sql = match consumer {
            WsConsumer::Learn => super::postgres::SQL_WORKER_STARTER_INSERT,
            WsConsumer::Projects => {
                crate::adapters::native_r3_project_worker_startup::SQL_WORKER_STARTER_INSERT
            }
        };
        let done = sqlx::query(sql)
            .bind(person_id)
            .bind(company_id)
            .bind(account_id)
            .bind(engagement_id)
            .bind(key)
            .bind(proof_json)
            .bind(key)
            .bind(operation)
            .bind(person_id)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(done.rows_affected())
    }

    /// Placement proof insert on the caller connection (P-17).
    /// Binds `[caseId, companyId, personId, engagementId,
    /// starterCommandId, key, proofJson, key, caseId]`; the SQL
    /// pins `operation='people.lifecycle.submit'`. The caller
    /// requires `rows_affected == 1`.
    #[allow(clippy::too_many_arguments)]
    pub async fn placement_insert_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        case_id: &str,
        company_id: &str,
        person_id: &str,
        engagement_id: &str,
        starter_command_id: &str,
        key: &str,
        proof_json: &str,
    ) -> Result<u64, BusinessError> {
        let sql = match consumer {
            WsConsumer::Learn => super::postgres::SQL_WORKER_PLACEMENT_INSERT,
            WsConsumer::Projects => {
                crate::adapters::native_r3_project_worker_startup::SQL_WORKER_PLACEMENT_INSERT
            }
        };
        let done = sqlx::query(sql)
            .bind(case_id)
            .bind(company_id)
            .bind(person_id)
            .bind(engagement_id)
            .bind(starter_command_id)
            .bind(key)
            .bind(proof_json)
            .bind(key)
            .bind(case_id)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(done.rows_affected())
    }

    /// Account resolution (P-6 step 1): with only `personId`, the
    /// person's linked user, overridden by the retained starter
    /// account for the consumer. Returns `(account_id, retained)`.
    pub async fn resolve_account_id_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        consumer: WsConsumer,
        selection: &LearningWorkerStartupSelection,
    ) -> Result<(Option<String>, bool), BusinessError> {
        let retained = selection.person_id.is_some() && selection.account_id.is_none();
        let (Some(person_id), None) = (&selection.person_id, &selection.account_id) else {
            return Ok((selection.account_id.clone(), retained));
        };
        let user_rows = rows_on(
            connection,
            RD_PROJECT_WORKER_PERSON_USER,
            &[Some(person_id.as_str()), Some(company_id)],
        )
        .await?;
        let user_id = user_rows.first().and_then(|row| text_of(row, "user_id"));
        let kind = match consumer {
            WsConsumer::Learn => RD_PROJECT_WORKER_ACCOUNT_LEARN,
            WsConsumer::Projects => RD_PROJECT_WORKER_ACCOUNT_PROJECTS,
        };
        let account_rows = rows_on(
            connection,
            kind,
            &[Some(person_id.as_str()), Some(company_id)],
        )
        .await?;
        let retained_account = account_rows
            .first()
            .and_then(|row| text_of(row, "account_id"));
        Ok((retained_account.or(user_id), retained))
    }

    /// Holding reads of `state` (P-6 arm): people candidates for the
    /// resolved account subject (composition supplies it, P-7) or
    /// the person alone, linked-person inference, engagements,
    /// active managers, starter source, placements and the marked
    /// flag — TS order and binds (`project-worker-startup-state.ts:18-29`).
    #[allow(clippy::too_many_arguments)]
    pub async fn state_reads_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        consumer: WsConsumer,
        account: Option<&WsAccount>,
        person_id_in: Option<&str>,
        retained_selection: bool,
    ) -> Result<WsHoldingState, BusinessError> {
        let mut person_id = person_id_in.map(str::to_owned);
        let people_rows = if let Some(account) = account {
            rows_on(
                connection,
                RD_PROJECT_PEOPLE,
                &[
                    Some(company_id),
                    Some(account.id.as_str()),
                    Some(account.email.as_str()),
                    Some(person_id.as_deref().unwrap_or("")),
                ],
            )
            .await?
        } else if let Some(person) = person_id.as_deref() {
            rows_on(
                connection,
                RD_PROJECT_WORKER_PERSON,
                &[Some(company_id), Some(person)],
            )
            .await?
        } else {
            Vec::new()
        };
        let people: Vec<WsPerson> = people_rows.iter().map(person_of).collect();
        if person_id.is_none()
            && let Some(account) = account
        {
            let linked: Vec<&WsPerson> = people
                .iter()
                .filter(|row| {
                    row.user_id.as_deref() == Some(account.id.as_str())
                        || account.person_ids.iter().any(|id| id == &row.id)
                })
                .collect();
            if linked.len() == 1 {
                person_id = Some(linked[0].id.clone());
            }
        }
        let person = person_id
            .as_ref()
            .and_then(|id| people.iter().find(|row| &row.id == id))
            .cloned();
        let engagements = match &person {
            Some(person) => rows_on(
                connection,
                RD_PROJECT_ENGAGEMENTS,
                &[Some(company_id), Some(person.id.as_str())],
            )
            .await?
            .iter()
            .map(engagement_of)
            .collect(),
            None => Vec::new(),
        };
        let engagement = if engagements.len() == 1 {
            engagements.first().cloned()
        } else {
            None
        };
        let managers = rows_on(connection, RD_PROJECT_ACTIVE_SOURCES, &[Some(company_id)])
            .await?
            .iter()
            .map(|row| WsManager {
                id: text_of(row, "id").unwrap_or_default(),
                name: text_of(row, "name").unwrap_or_default(),
            })
            .collect();
        let (source, starter_count) = match &person {
            Some(person) => {
                let kind = match consumer {
                    WsConsumer::Learn => RD_PROJECT_WORKER_STARTER_LEARN,
                    WsConsumer::Projects => RD_PROJECT_WORKER_STARTER_PROJECTS,
                };
                let rows = rows_on(
                    connection,
                    kind,
                    &[Some(company_id), Some(person.id.as_str())],
                )
                .await?;
                let count = rows.len();
                let source = if count == 1 {
                    rows.first().map(|row| WsSource {
                        command_id: text_of(row, "command_id").unwrap_or_default(),
                        request_hash: text_of(row, "request_hash").unwrap_or_default(),
                        engagement_id: text_of(row, "engagement_id").unwrap_or_default(),
                        account_id: text_of(row, "account_id").unwrap_or_default(),
                    })
                } else {
                    None
                };
                (source, count)
            }
            None => (None, 0),
        };
        let placements = match &engagement {
            Some(engagement) => {
                let kind = match consumer {
                    WsConsumer::Learn => RD_PROJECT_WORKER_PLACEMENTS_LEARN,
                    WsConsumer::Projects => RD_PROJECT_WORKER_PLACEMENTS_PROJECTS,
                };
                rows_on(
                    connection,
                    kind,
                    &[Some(company_id), Some(engagement.id.as_str())],
                )
                .await?
                .iter()
                .map(|row| WsPlacement {
                    id: text_of(row, "id").unwrap_or_default(),
                    status: text_of(row, "status").unwrap_or_default(),
                    version: int_of(row, "version"),
                    effective_at: int_of(row, "effective_at"),
                    source_command_id: text_of(row, "source_command_id"),
                })
                .collect()
            }
            None => Vec::new(),
        };
        let marked = match &person {
            Some(person) => {
                let kind = match consumer {
                    WsConsumer::Learn => RD_PROJECT_WORKER_MARKED_LEARN,
                    WsConsumer::Projects => RD_PROJECT_WORKER_MARKED_PROJECTS,
                };
                !rows_on(connection, kind, &[Some(person.id.as_str())])
                    .await?
                    .is_empty()
            }
            None => false,
        };
        Ok(WsHoldingState {
            retained_selection,
            person,
            people,
            engagement,
            engagements,
            managers,
            source,
            starter_count,
            placements,
            marked,
        })
    }

    /// Directory person read (P-12 read arm): the snake-case row
    /// the link arm rebuilds its update input from. Binds mirror
    /// TS `directoryPerson` exactly: engagement filter twice, the
    /// person/company pair, engagement filter twice more, then
    /// branch/department scope pairs from the sealed actor
    /// (composition supplies `None` for an unscoped Company-HR
    /// actor). Missing row is the TS `PERSON_NOT_FOUND` 404.
    pub async fn directory_person_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        person_id: &str,
        engagement_id: Option<&str>,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let rows = rows_on(
            connection,
            RD_ORG_DIRECTORY_PERSON,
            &[
                engagement_id,
                engagement_id,
                Some(person_id),
                Some(company_id),
                engagement_id,
                engagement_id,
                branch_id,
                branch_id,
                department_id,
                department_id,
            ],
        )
        .await?;
        let Some(row) = rows.first() else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "PERSON_NOT_FOUND",
                "Person not found in this workspace.",
            ));
        };
        let text = |column: &str| {
            text_of(row, column)
                .map(Value::String)
                .unwrap_or(Value::Null)
        };
        Ok(json!({
            "id": text("id"), "user_id": text("user_id"), "company_id": text("company_id"),
            "legal_name": text("legal_name"), "preferred_name": text("preferred_name"),
            "email": text("email"), "phone": text("phone"), "country_code": text("country_code"),
            "status": text("status"), "version": int_of(row, "version"),
            "work_email": text("work_email"), "work_phone": text("work_phone"),
            "engagement_id": text("engagement_id"), "engagement_version": int_of(row, "engagement_version"),
            "branch_id": text("branch_id"), "department_id": text("department_id"),
            "job_title": text("job_title"), "worker_type": text("worker_type"),
            "employment_type": text("employment_type"), "start_date": text("start_date"),
            "end_date": text("end_date"), "currency": text("currency"),
            "engagement_status": text("engagement_status"), "manager_person_id": text("manager_person_id"),
            "pay_group_id": text("pay_group_id"), "position_id": text("position_id"),
            "level_id": text("level_id"), "level_name": text("level_name"),
            "level_number": int_of(row, "level_number")
        }))
    }

    /// Owner lock executor (P-2 owner arms): runs one zero-bind
    /// `native_lock_sql` statement on the caller connection.
    /// Refuses a bind-count drift instead of failing opaquely.
    pub async fn lock_on(
        &self,
        connection: &mut PgConnection,
        kind: &str,
    ) -> Result<(), BusinessError> {
        let statement = lock_statement(kind).ok_or_else(unavailable)?;
        if statement.bind_count != 0 {
            return Err(unavailable());
        }
        sqlx::query(sqlx::AssertSqlSafe(statement.sql))
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    /// Receipts lock (P-2): writer for write ops, share otherwise
    /// (TS unit.ts:40).
    pub async fn receipts_lock_on(
        &self,
        connection: &mut PgConnection,
        write: bool,
    ) -> Result<(), BusinessError> {
        let kind = if write {
            PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER
        } else {
            PP_LOCK_PROJECT_WORKER_RECEIPTS_SHARE
        };
        self.lock_on(connection, kind).await
    }

    /// Sources lock (P-2): writer for write ops, share otherwise
    /// (TS unit.ts:41).
    pub async fn sources_lock_on(
        &self,
        connection: &mut PgConnection,
        write: bool,
    ) -> Result<(), BusinessError> {
        let kind = if write {
            PP_LOCK_PROJECT_WORKER_SOURCES_WRITER
        } else {
            PP_LOCK_PROJECT_WORKER_SOURCES_SHARE
        };
        self.lock_on(connection, kind).await
    }

    /// Startup table lock (P-2, TS unit.ts:43 `ppLockRows`).
    pub async fn startup_table_lock_on(
        &self,
        connection: &mut PgConnection,
    ) -> Result<(), BusinessError> {
        self.lock_on(connection, PP_LOCK_TABLE_PROJECT_STARTUP)
            .await
    }

    /// Owner lock sequence in TS order (P-2 owner arms,
    /// unit.ts:38-44): receipts, sources, startup tables.
    /// Composition inserts its arms around this sequence:
    /// commercial settlement/fence before, organization locks
    /// between sources and startup tables, queued-authority and
    /// scheduled-feature locks after.
    pub async fn owner_source_locks_on(
        &self,
        connection: &mut PgConnection,
        write: bool,
    ) -> Result<(), BusinessError> {
        self.receipts_lock_on(connection, write).await?;
        self.sources_lock_on(connection, write).await?;
        self.startup_table_lock_on(connection).await
    }

    /// Purchase flags (P-4 flag read, TS `worker-startup.ts:40`):
    /// `(active, settle)` = every consumer capability's
    /// `newWork` / `settleExisting` under enforced mode. A
    /// capability missing from the grouped read fails closed.
    pub async fn purchase_flags_on(
        &self,
        connection: &mut PgConnection,
        catalogue: &CommercialCatalogue,
        company_id: &str,
        consumer: WsConsumer,
        now: TimestampMillis,
    ) -> Result<(bool, bool), BusinessError> {
        let company = CompanyId::new(company_id).map_err(|_| unavailable())?;
        let capabilities: Vec<String> = ws_policy(consumer)
            .capabilities
            .iter()
            .map(|capability| (*capability).to_owned())
            .collect();
        let accesses = PgCapabilityDecisionReader::new(company, &mut *connection, catalogue)
            .accesses(&capabilities, PackageEnforcementMode::Enforced, now)
            .await
            .map_err(purchase_error)?;
        let flag = |capability: &str, pick: fn(&PurchasedAccess) -> bool| {
            accesses.get(capability).is_some_and(pick)
        };
        let active = capabilities
            .iter()
            .all(|capability| flag(capability, |access| access.new_work));
        let settle = capabilities
            .iter()
            .all(|capability| flag(capability, |access| access.settle_existing));
        Ok((active, settle))
    }

    /// Enforced purchase check per capability in policy order
    /// (P-4, TS unit.ts:67,77): denial codes propagate unchanged
    /// (`PACKAGE_REQUIRED` / `PACKAGE_CAPABILITY_REQUIRED` /
    /// `FEATURE_COMING_SOON`).
    pub async fn require_purchases_on(
        &self,
        connection: &mut PgConnection,
        catalogue: &CommercialCatalogue,
        company_id: &str,
        consumer: WsConsumer,
        purpose: WsPurpose,
        now: TimestampMillis,
    ) -> Result<(), BusinessError> {
        let company = CompanyId::new(company_id).map_err(|_| unavailable())?;
        let mut reader = PgCapabilityDecisionReader::new(company, &mut *connection, catalogue);
        for capability in ws_policy(consumer).capabilities {
            reader
                .require(
                    capability,
                    capability_purpose(purpose),
                    PackageEnforcementMode::Enforced,
                    now,
                )
                .await
                .map_err(purchase_error)?;
        }
        Ok(())
    }

    /// Composed `access` outcome (P-4+P-5, TS unit.ts:64-67):
    /// schema witness, enforced purpose check for both
    /// capabilities, and the `(active, settle)` flags. The
    /// write-schema gate (`write && !schema_available` → 503
    /// `{PREFIX}SCHEMA_REQUIRED`) stays with the caller/engine,
    /// which owns the op's write flag.
    pub async fn access_on(
        &self,
        connection: &mut PgConnection,
        catalogue: &CommercialCatalogue,
        company_id: &str,
        consumer: WsConsumer,
        purpose: WsPurpose,
        now: TimestampMillis,
    ) -> Result<WsAccess, BusinessError> {
        let schema_available = self.schema_on(connection, consumer).await?;
        self.require_purchases_on(connection, catalogue, company_id, consumer, purpose, now)
            .await?;
        let (active, settle) = self
            .purchase_flags_on(connection, catalogue, company_id, consumer, now)
            .await?;
        Ok(WsAccess {
            schema_available,
            active,
            settle,
        })
    }

    /// Self-directory image (P-16 DB arm, TS binding.ts:18):
    /// binds `[proof.personId, companyId, actorUserId,
    /// proof.engagementId, proof.personId, companyId]`; a missing
    /// person/engagement row yields `None` (TS `?? null`).
    pub async fn self_directory_image_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        actor_user_id: &str,
        proof: &Value,
    ) -> Result<Option<String>, BusinessError> {
        let person_id = proof
            .get("personId")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        let engagement_id = proof
            .get("engagementId")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        let rows = rows_on(
            connection,
            RD_PROJECT_WORKER_SELF_DIRECTORY_IMAGE,
            &[
                Some(person_id),
                Some(company_id),
                Some(actor_user_id),
                Some(engagement_id),
                Some(person_id),
                Some(company_id),
            ],
        )
        .await?;
        Ok(rows.first().and_then(|row| text_of(row, "image")))
    }

    /// Owned-source witness (P-16 DB arm, TS unit.ts:34): binds
    /// `[operation, userId, key, companyId, userId,
    /// proof.personId, proof.engagementId, proofJson]` where
    /// `proofJson` is the compact `proof.to_string()`; true when
    /// the retained starter source row exists.
    pub async fn owned_source_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        company_id: &str,
        actor_user_id: &str,
        effect: &WsOwnedSelfDirectory,
    ) -> Result<bool, BusinessError> {
        let person_id = effect
            .proof
            .get("personId")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        let engagement_id = effect
            .proof
            .get("engagementId")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        let proof_json = effect.proof.to_string();
        let kind = match consumer {
            WsConsumer::Learn => RD_PROJECT_WORKER_OWNED_SOURCE_LEARN,
            WsConsumer::Projects => RD_PROJECT_WORKER_OWNED_SOURCE_PROJECTS,
        };
        let rows = rows_on(
            connection,
            kind,
            &[
                Some(effect.operation.as_str()),
                Some(actor_user_id),
                Some(effect.key.as_str()),
                Some(company_id),
                Some(actor_user_id),
                Some(person_id),
                Some(engagement_id),
                Some(proof_json.as_str()),
            ],
        )
        .await?;
        Ok(!rows.is_empty())
    }

    /// Final authority owned-directory exception (P-18 arm, TS
    /// unit.ts:28-35): true only when the registered owned
    /// effect proves the sole allowed identity change —
    /// `iam.personId` from explicit null to the proof person,
    /// every other authority field equal, the captured image
    /// still current, and the owned-source row present.
    pub async fn authority_retains_owned_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        before: &WsUnitIdentity,
        after: &WsUnitIdentity,
        registry: &WsUnitRegistry,
    ) -> Result<bool, BusinessError> {
        let Some(effect) = registry.owned(before)? else {
            return Ok(false);
        };
        let Some(person_id) = effect.proof.get("personId").and_then(Value::as_str) else {
            return Ok(false);
        };
        if !before.iam_person_is_null()
            || after.iam_person_id() != Some(person_id)
            || effect.image.is_none()
        {
            return Ok(false);
        }
        if before.image_with_iam_person(person_id) != after.image() {
            return Ok(false);
        }
        let fresh = self
            .self_directory_image_on(
                connection,
                &before.company_id,
                &before.user_id,
                &effect.proof,
            )
            .await?;
        if fresh.as_ref() != effect.image.as_ref() {
            return Ok(false);
        }
        self.owned_source_on(
            connection,
            consumer,
            &before.company_id,
            &before.user_id,
            effect,
        )
        .await
    }
}

// ---------------------------------------------------------------------------
// Production pool backend (`PgWsPoolBackend`): the `WsBackend` trait over
// the Holding pool (plus the control pool for Identity account rows).
// Each trait method runs one serializable `PgUnitOfWork` transaction;
// writer methods take the owner source locks and run under a binding
// registry, exactly the caller-transaction shape the `*_on` primitives
// above were built for. Cross-owner SQL is embedded verbatim from the
// owning crates' Rust registries with `$n` binds (landed precedent:
// `directory_lifecycle` cross-owner consts): Organization worker source
// (`organization_owner_write.rs` `PROJECT_WORKER_*` arms) and Identity
// startup subject reads (`control_read_plan.rs` `SQL_WORKER_STARTUP_*`
// / `SQL_USER_EXTENDED_NAME_EMAIL`).

/// Organization nodes (`project_worker_nodes`), binds `[companyId]`.
pub const SQL_WORKER_STARTUP_ORG_NODES: &str = "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=$1 AND status='active' AND kind IN ('branch','headquarters','department') ORDER BY kind,id";
/// Organization positions (`project_worker_positions`), binds `[companyId]`.
pub const SQL_WORKER_STARTUP_ORG_POSITIONS: &str = "SELECT id,title,branch_id,department_id,level_id,is_ceo FROM organization_positions WHERE company_id=$1 AND active=1 ORDER BY title,id";
/// Organization levels (`project_worker_levels`), binds `[companyId]`.
pub const SQL_WORKER_STARTUP_ORG_LEVELS: &str = "SELECT id,name FROM staff_levels WHERE company_id=$1 AND active=1 ORDER BY rank,id";
/// Organization source image (`project_worker_source_image`), binds
/// `[companyId]` four times.
pub const SQL_WORKER_STARTUP_ORG_IMAGE: &str = "SELECT jsonb_build_object('nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=$1),'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=$2),'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=$3),'seats',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.kind,s.scope_id) FROM authority_seats s WHERE s.company_id=$4))::text image";
/// Identity subject members (`pc_worker_startup_members`, Holding db),
/// binds `[companyId, accountId]`.
pub const SQL_WORKER_STARTUP_SUBJECT_MEMBERS: &str = "SELECT a.* FROM assignments a WHERE a.company_id=$1 AND a.user_id=$2 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY a.id";
/// Identity subject linkage (`pc_worker_startup_linkage`, Holding db),
/// binds `[companyId, accountId]`.
pub const SQL_WORKER_STARTUP_SUBJECT_LINKAGE: &str = "SELECT * FROM iam_members WHERE company_id=$1 AND user_id=$2 ORDER BY user_id";
/// Identity retained assignments (`pc_worker_startup_retained`, Holding
/// db), binds `[companyId, accountId]`.
pub const SQL_WORKER_STARTUP_SUBJECT_RETAINED: &str = "SELECT * FROM assignments WHERE company_id=$1 AND user_id=$2 ORDER BY id";
/// Identity account subjects (`pc_worker_startup_subjects`, Holding db),
/// binds `[companyId]`.
pub const SQL_WORKER_STARTUP_SUBJECTS: &str = "SELECT DISTINCT a.user_id FROM assignments a WHERE a.company_id=$1 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY a.user_id";
/// Control account identity (`pc_user_extended_name_email`, control db),
/// binds `[accountId]`.
pub const SQL_WORKER_STARTUP_CONTROL_ACCOUNT: &str = "SELECT id,name,email,\"updatedAt\" FROM \"user\" WHERE id=$1";
/// Control account options (`pc_worker_startup_subject_options`, control
/// db), binds `[joinedSubjectIds, query, query]`.
pub const SQL_WORKER_STARTUP_CONTROL_OPTIONS: &str = "SELECT id,name,email FROM \"user\" WHERE id = ANY(string_to_array($1::text,',')) AND ($2::text = '' OR position(lower($3::text) in lower(name||' '||email))>0) ORDER BY lower(name),id LIMIT 50";

type TxFuture<'c, T> = std::pin::Pin<
    Box<
        dyn std::future::Future<Output = Result<T, PgTransactionError<BusinessError>>>
            + Send
            + 'c,
    >,
>;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

/// One serializable pool transaction (the people-options pool shape);
/// the callback may re-run on serialization retry, so actions stay
/// read-then-write inside the single unit like the TS unit.
fn run_holding<T, F>(pool: DatabasePool, mut action: F) -> LearningWorkerStartupFuture<'static, T>
where
    T: Send + 'static,
    F: for<'c> FnMut(&'c mut PgConnection) -> TxFuture<'c, T> + Send + 'static,
{
    Box::pin(async move {
        PgUnitOfWork::new(pool)
            .run(TransactionOptions::default(), move |connection| action(connection))
            .await
            .map_err(purchase_error)
    })
}

/// Full-row JSON object (the `directory_lifecycle::row_to_value` shape).
fn row_to_value(row: &sqlx::postgres::PgRow) -> Value {
    let mut map = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = row
            .try_get::<Option<String>, _>(name)
            .ok()
            .flatten()
            .map(Value::String)
            .or_else(|| {
                row.try_get::<Option<i64>, _>(name)
                    .ok()
                    .flatten()
                    .map(|number| json!(number))
            })
            .or_else(|| {
                row.try_get::<Option<bool>, _>(name)
                    .ok()
                    .flatten()
                    .map(Value::Bool)
            })
            .or_else(|| row.try_get::<Value, _>(name).ok())
            .unwrap_or(Value::Null);
        map.insert(name.to_owned(), value);
    }
    Value::Object(map)
}

fn bool_of(row: &sqlx::postgres::PgRow, column: &str) -> bool {
    row.try_get::<Option<bool>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i64>, _>(column)
                .ok()
                .flatten()
                .map(|number| number != 0)
        })
        .or_else(|| {
            row.try_get::<Option<String>, _>(column)
                .ok()
                .flatten()
                .map(|text| text == "1" || text.eq_ignore_ascii_case("true"))
        })
        .unwrap_or(false)
}

/// Organization source on the caller connection (TS
/// `projectWorkerOrganizationSource`): nodes, levels, positions and
/// the image fingerprint, in TS order.
async fn org_source_on(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<(Vec<WsNode>, Vec<Value>, Vec<WsPosition>, String), BusinessError> {
    let nodes = sqlx::query(SQL_WORKER_STARTUP_ORG_NODES)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .iter()
        .map(|row| WsNode {
            id: text_of(row, "id").unwrap_or_default(),
            kind: text_of(row, "kind").unwrap_or_default(),
            display_name: text_of(row, "display_name").unwrap_or_default(),
            branch_id: text_of(row, "branch_id"),
        })
        .collect();
    let positions = sqlx::query(SQL_WORKER_STARTUP_ORG_POSITIONS)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .iter()
        .map(|row| WsPosition {
            id: text_of(row, "id").unwrap_or_default(),
            title: text_of(row, "title").unwrap_or_default(),
            branch_id: text_of(row, "branch_id"),
            department_id: text_of(row, "department_id"),
            level_id: text_of(row, "level_id"),
            is_ceo: bool_of(row, "is_ceo"),
        })
        .collect();
    let levels = sqlx::query(SQL_WORKER_STARTUP_ORG_LEVELS)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .iter()
        .map(|row| {
            json!({
                "id": text_of(row, "id").unwrap_or_default(),
                "name": text_of(row, "name").unwrap_or_default()
            })
        })
        .collect();
    let mut image_query = sqlx::query_scalar::<_, String>(SQL_WORKER_STARTUP_ORG_IMAGE);
    for _ in 0..4 {
        image_query = image_query.bind(company_id);
    }
    let image = image_query
        .fetch_optional(&mut *connection)
        .await
        .map(|row| row.unwrap_or_default())
        .map_err(|_| unavailable())?;
    Ok((nodes, levels, positions, image))
}

fn account_with_updated_at(
    mut account: Value,
    updated_at: Option<i64>,
) -> Result<Value, BusinessError> {
    let Some(updated_at) = updated_at else {
        return Err(unavailable());
    };
    let Some(object) = account.as_object_mut() else {
        return Err(unavailable());
    };
    object.insert("updatedAt".to_owned(), json!(updated_at));
    Ok(account)
}

/// Control account row `{id, name, email, updatedAt}` (TS subject reads
/// run on `CONTROL_DB`); `None` = no such account.
async fn control_account_on(
    control_pool: &DatabasePool,
    account_id: &str,
) -> Result<Option<Value>, BusinessError> {
    let account_id = account_id.to_owned();
    run_holding(control_pool.clone(), move |connection| {
        let account_id = account_id.clone();
        Box::pin(async move {
            let row = sqlx::query(SQL_WORKER_STARTUP_CONTROL_ACCOUNT)
                .bind(account_id.as_str())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            let updated_at = row.as_ref().and_then(|row| {
                row.try_get::<Option<i64>, _>("updatedAt")
                    .ok()
                    .flatten()
                    .or_else(|| text_of(row, "updatedAt").and_then(|text| text.parse().ok()))
            });
            row.as_ref()
                .map(row_to_value)
                .map(|account| account_with_updated_at(account, updated_at))
                .transpose()
                .map_err(PgTransactionError::Business)
        })
    })
    .await
}

/// Identity account subject on the caller connection (TS
/// `projectWorkerStartupSubject` / `...RetainedSubject`): Holding-db
/// membership/linkage rows here, the account identity row from the
/// control pool; `None` mirrors the TS `null` (no membership or no
/// control account). The retained arm only runs for a retained
/// selection whose current-subject membership is empty.
async fn subject_on(
    connection: &mut PgConnection,
    control_pool: &DatabasePool,
    company_id: &str,
    account_id: &str,
    retained_selection: bool,
) -> Result<Option<WsAccount>, BusinessError> {
    let members: Vec<Value> = sqlx::query(SQL_WORKER_STARTUP_SUBJECT_MEMBERS)
        .bind(company_id)
        .bind(account_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .iter()
        .map(row_to_value)
        .collect();
    if members.is_empty() && !retained_selection {
        return Ok(None);
    }
    let Some(account) = control_account_on(control_pool, account_id).await? else {
        return Ok(None);
    };
    let field = |key: &str| {
        account
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let (id, name, email) = (field("id"), field("name"), field("email"));
    if members.is_empty() {
        let assignments: Vec<Value> = sqlx::query(SQL_WORKER_STARTUP_SUBJECT_RETAINED)
            .bind(company_id)
            .bind(account_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?
            .iter()
            .map(row_to_value)
            .collect();
        let image = json!({"account": account, "assignments": assignments}).to_string();
        return Ok(Some(WsAccount {
            id,
            name,
            email,
            active: false,
            image,
            person_ids: Vec::new(),
        }));
    }
    let linkage: Vec<Value> = sqlx::query(SQL_WORKER_STARTUP_SUBJECT_LINKAGE)
        .bind(company_id)
        .bind(account_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?
        .iter()
        .map(row_to_value)
        .collect();
    let person_ids = linkage
        .iter()
        .filter_map(|row| row.get("person_id").and_then(Value::as_str))
        .map(ToOwned::to_owned)
        .collect();
    let image = json!({"account": account, "members": members, "linkage": linkage}).to_string();
    Ok(Some(WsAccount {
        id,
        name,
        email,
        active: true,
        image,
        person_ids,
    }))
}

/// Replay fingerprint input for the directory create arm: the engine
/// profile plus the two fields the fresh path inserts (`engine.rs`
/// prepare create), with the account id taken from the raw body (the
/// subject id it resolved to on the committed path).
fn replay_create_input(body: &Value) -> Value {
    let mut profile = body.get("input").cloned().unwrap_or_else(|| json!({}));
    if let Some(map) = profile.as_object_mut() {
        map.insert(
            "linkedMemberUserId".into(),
            body.get("accountId").cloned().unwrap_or(Value::Null),
        );
        map.insert("expectedVersion".into(), json!(1));
    }
    profile
}

/// Replay fingerprint input for the directory link arm: the engine
/// rebuild of its update input from the existing directory row
/// (`engine.rs` prepare link), verbatim field for field.
fn replay_link_input(row: &Value, body: &Value) -> Value {
    let text = |key: &str| {
        row.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let nullable = |key: &str| row.get(key).and_then(Value::as_str).map(ToOwned::to_owned);
    let int_field = |key: &str| body.get(key).and_then(Value::as_i64).unwrap_or_default();
    json!({
        "legalName": text("legal_name"), "preferredName": text("preferred_name"),
        "email": text("email"), "phone": text("phone"),
        "workEmail": text("work_email"), "workPhone": text("work_phone"),
        "countryCode": text("country_code"), "branchId": text("branch_id"),
        "departmentId": nullable("department_id"), "jobTitle": text("job_title"),
        "workerType": text("worker_type"), "employmentType": text("employment_type"),
        "startDate": text("start_date"), "currency": text("currency"),
        "managerPersonId": nullable("manager_person_id"), "levelId": nullable("level_id"),
        "positionId": nullable("position_id"),
        "acceptRecommendedPay": false, "acceptRecommendedLeave": false,
        "reason": body.get("reason").and_then(Value::as_str).unwrap_or_default(),
        "linkedMemberUserId": body.get("accountId").cloned().unwrap_or(Value::Null),
        "expectedVersion": int_field("expectedVersion"),
        "engagementId": text("engagement_id"),
        "expectedEngagementVersion": int_field("expectedEngagementVersion")
    })
}

/// Replay fingerprint input for placement submit: the engine
/// `placement_input` rebuild from the raw replay input.
fn replay_placement_input(person_id: &str, engagement_id: &str, input: &Value) -> Value {
    json!({
        "kind": "onboarding",
        "personId": person_id,
        "engagementId": engagement_id,
        "positionId": input.get("positionId").and_then(Value::as_str).unwrap_or_default(),
        "managerPersonId": input.get("managerPersonId").cloned().unwrap_or(Value::Null),
        "effectiveAt": input.get("effectiveAt").and_then(Value::as_i64).unwrap_or_default(),
        "timezone": input.get("timezone").cloned().unwrap_or(Value::Null),
        "reason": input.get("reason").and_then(Value::as_str).unwrap_or_default(),
        "expectedVersion": 0,
        "acceptRecommendedPay": false, "acceptRecommendedLeave": false
    })
}

/// Exact replay never prepares owner effects (ledger contract).
struct ReplayEffects;

impl PgOwnerCommandEffects for ReplayEffects {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        Ok(())
    }

    async fn prepare(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, PgTransactionError<BusinessError>> {
        Err(unavailable().into())
    }

    async fn apply(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        Ok(())
    }

    async fn retain(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        Ok(())
    }
}

/// Envelope-bound ledger replay on the caller connection (TS
/// `replayCommand`): the recorded result, `None` when no receipt
/// exists, and the ledger `IDEMPOTENCY_CONFLICT` on fingerprint
/// mismatch. The authority template is the `directory_lifecycle`
/// one, so commit and replay fingerprints share one actor shape.
async fn replay_on(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    request: WorkflowRequest,
) -> Result<Option<Value>, BusinessError> {
    let actor = command_actor(identity)?;
    let mut authority = OnAuthority {
        actor,
        expected: request.clone(),
    };
    let clock = FixedClock(now_ms());
    let mut ids = UuidIds;
    let company = CompanyId::new(identity.company_id.clone()).map_err(|_| unavailable())?;
    let mut ledger = PgCommandLedger::new(company, connection, &mut authority, &clock, &mut ids);
    let mut effects = ReplayEffects;
    let outcome = ledger
        .replay(&request, &mut effects)
        .await
        .map_err(purchase_error)?;
    outcome
        .map(|outcome| {
            serde_json::from_str(outcome.result.as_str()).map_err(|_| unavailable())
        })
        .transpose()
}

/// Production pool-backed `WsBackend`: Holding pool for every read and
/// writer, control pool for Identity account rows, the commercial
/// catalogue for purchase admission, and the Holding id the synthetic
/// unit identity is minted under. Composition constructs one per
/// Holding target (see the lane draft binding); `holding_id` comes
/// from the sealed target, never from a request value.
pub struct PgWsPoolBackend {
    pool: DatabasePool,
    control_pool: DatabasePool,
    catalogue: Arc<CommercialCatalogue>,
    holding_id: String,
}

fn synthetic_identity(holding_id: &str, actor: &LearningWorkerStartupActor) -> WsUnitIdentity {
    WsUnitIdentity {
        holding_id: holding_id.to_owned(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: if actor.role.is_empty() {
            Value::Null
        } else {
            json!(actor.role)
        },
        authority: match &actor.authority {
            Some(authority) => json!({
                "sessionId": authority.session_id,
                "revision": authority.revision,
                "assignmentVersion": authority.assignment_version,
            }),
            None => Value::Null,
        },
        iam: if actor.iam.is_object() {
            actor.iam.clone()
        } else {
            json!({"permissions": actor.permissions})
        },
        assignment_scope_kind: actor.assignment_scope_kind.clone(),
        assignment_scope_node_id: actor.assignment_scope_node_id.clone(),
    }
}

impl PgWsPoolBackend {
    pub fn new(
        pool: DatabasePool,
        control_pool: DatabasePool,
        catalogue: CommercialCatalogue,
        holding_id: impl Into<String>,
    ) -> Self {
        Self {
            pool,
            control_pool,
            catalogue: Arc::new(catalogue),
            holding_id: holding_id.into(),
        }
    }

    fn identity(&self, actor: &LearningWorkerStartupActor) -> WsUnitIdentity {
        synthetic_identity(&self.holding_id, actor)
    }

    fn registry(
        &self,
        identity: &WsUnitIdentity,
        consumer: WsConsumer,
    ) -> Result<WsUnitRegistry, BusinessError> {
        let mut registry = WsUnitRegistry::new();
        registry.register(identity.clone(), consumer)?;
        Ok(registry)
    }
}

impl WsBackend for PgWsPoolBackend {
    fn access<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        purpose: WsPurpose,
    ) -> LearningWorkerStartupFuture<'a, WsAccess> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let catalogue = self.catalogue.clone();
        let actor = actor.clone();
        run_holding(self.pool.clone(), move |connection| {
            let catalogue = catalogue.clone();
            let actor = actor.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                sqlx::query(SQL_WORKER_STARTUP_PURCHASE_LOCKS)
                    .execute(&mut *connection)
                    .await
                    .map_err(|error| {
                        PgTransactionError::Persistence(PersistenceError::pre_snapshot_lock_conflict(
                            error,
                        ))
                    })?;
                require_releases_on(connection, &actor.company_id, consumer).await?;
                Ok(PgWsBackend
                    .access_on(
                        connection,
                        &catalogue,
                        &actor.company_id,
                        consumer,
                        purpose,
                        TimestampMillis::new(now_ms()),
                    )
                    .await?)
            })
        })
    }

    fn state<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        selection: &'a LearningWorkerStartupSelection,
    ) -> LearningWorkerStartupFuture<'a, WsState> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let control_pool = self.control_pool.clone();
        let actor = actor.clone();
        let selection = selection.clone();
        run_holding(self.pool.clone(), move |connection| {
            let control_pool = control_pool.clone();
            let actor = actor.clone();
            let selection = selection.clone();
            Box::pin(async move {
                let backend = PgWsBackend;
                backend.owner_source_locks_on(connection, false).await?;
                require_releases_on(connection, &actor.company_id, consumer).await?;
                let (account_id, retained) = backend
                    .resolve_account_id_on(connection, &actor.company_id, consumer, &selection)
                    .await?;
                let account = match &account_id {
                    Some(id) => {
                        subject_on(
                            connection,
                            &control_pool,
                            &actor.company_id,
                            id,
                            retained,
                        )
                        .await?
                    }
                    None => None,
                };
                let holding = backend
                    .state_reads_on(
                        connection,
                        &actor.company_id,
                        consumer,
                        account.as_ref(),
                        selection.person_id.as_deref(),
                        retained,
                    )
                    .await?;
                let (nodes, levels, positions, org_image) =
                    org_source_on(connection, &actor.company_id).await?;
                Ok(WsState {
                    retained_selection: retained,
                    account,
                    person: holding.person,
                    people: holding.people,
                    engagement: holding.engagement,
                    engagements: holding.engagements,
                    org_image,
                    nodes,
                    levels,
                    positions,
                    managers: holding.managers,
                    source: holding.source,
                    starter_count: holding.starter_count,
                    placements: holding.placements,
                    marked: holding.marked,
                })
            })
        })
    }

    fn active_staff<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        account_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Option<String>> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let actor = actor.clone();
        let account_id = account_id.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let actor = actor.clone();
            let account_id = account_id.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                Ok(PgWsBackend
                    .active_staff_person_on(connection, &actor.company_id, &account_id)
                    .await?)
            })
        })
    }

    fn accounts<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        query: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Vec<Value>> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let pool = self.pool.clone();
        let control_pool = self.control_pool.clone();
        let company_id = actor.company_id.clone();
        let query = query.to_owned();
        Box::pin(async move {
            let company = company_id.clone();
            let subjects = run_holding(pool, move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    PgWsBackend.owner_source_locks_on(connection, false).await?;
                    let rows = sqlx::query_scalar::<_, String>(SQL_WORKER_STARTUP_SUBJECTS)
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    Ok(rows)
                })
            })
            .await?;
            if subjects.is_empty() {
                return Ok(Vec::new());
            }
            let joined = subjects.join(",");
            let query = query.clone();
            run_holding(control_pool, move |connection| {
                let joined = joined.clone();
                let query = query.clone();
                Box::pin(async move {
                    let rows = sqlx::query(SQL_WORKER_STARTUP_CONTROL_OPTIONS)
                        .bind(joined.as_str())
                        .bind(query.as_str())
                        .bind(query.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    Ok(rows.iter().map(row_to_value).collect())
                })
            })
            .await
        })
    }

    fn receipt<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        key: &'a str,
        operation: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Option<Value>> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let actor = actor.clone();
        let key = key.to_owned();
        let operation = operation.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let actor = actor.clone();
            let key = key.clone();
            let operation = operation.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                Ok(PgWsBackend
                    .receipt_on(connection, &actor, &key, &operation)
                    .await?)
            })
        })
    }

    fn source_witness<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        person_id: &'a str,
        key: &'a str,
        account_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, bool> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let company_id = actor.company_id.clone();
        let person_id = person_id.to_owned();
        let key = key.to_owned();
        let account_id = account_id.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let company_id = company_id.clone();
            let person_id = person_id.clone();
            let key = key.clone();
            let account_id = account_id.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                require_releases_on(connection, &company_id, consumer).await?;
                Ok(PgWsBackend
                    .source_witness_on(
                        connection,
                        consumer,
                        &company_id,
                        &person_id,
                        &key,
                        &account_id,
                    )
                    .await?)
            })
        })
    }

    fn placement_witness<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        result_id: &'a str,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, bool> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let company_id = actor.company_id.clone();
        let result_id = result_id.to_owned();
        let key = key.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let company_id = company_id.clone();
            let result_id = result_id.clone();
            let key = key.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                require_releases_on(connection, &company_id, consumer).await?;
                Ok(PgWsBackend
                    .placement_witness_on(connection, consumer, &company_id, &result_id, &key)
                    .await?)
            })
        })
    }

    fn replay<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> LearningWorkerStartupFuture<'a, Option<Value>> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let identity = self.identity(actor);
        let key = key.to_owned();
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        let input = input.clone();
        run_holding(self.pool.clone(), move |connection| {
            let identity = identity.clone();
            let key = key.clone();
            let operation = operation.clone();
            let record_id = record_id.clone();
            let input = input.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                // The commit fingerprint covers the engine-transformed
                // writer input (the binding input); rebuild that exact
                // value from the raw engine replay input. Any rebuild
                // miss falls back to the raw input, which the ledger
                // answers with IDEMPOTENCY_CONFLICT — fail closed.
                let fingerprint = match operation.as_str() {
                    super::engine::OP_DIRECTORY_CREATE => replay_create_input(&input),
                    super::engine::OP_DIRECTORY_UPDATE => {
                        match PgWsBackend
                            .directory_person_on(
                                connection,
                                &identity.company_id,
                                &record_id,
                                None,
                                None,
                                None,
                            )
                            .await
                        {
                            Ok(row) => replay_link_input(&row, &input),
                            Err(_) => input.clone(),
                        }
                    }
                    super::engine::OP_LIFECYCLE_SUBMIT => {
                        let person_id = input
                            .get("personId")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let rows = rows_on(
                            connection,
                            RD_PROJECT_ENGAGEMENTS,
                            &[Some(identity.company_id.as_str()), Some(person_id.as_str())],
                        )
                        .await?;
                        let engagements: Vec<WsEngagement> =
                            rows.iter().map(engagement_of).collect();
                        if engagements.len() == 1 {
                            replay_placement_input(
                                &person_id,
                                &engagements[0].id,
                                &input,
                            )
                        } else {
                            input.clone()
                        }
                    }
                    _ => input.clone(),
                };
                let request = WorkflowRequest {
                    key: key.clone(),
                    operation: operation.clone(),
                    record_id: record_id.clone(),
                    input: CommandJson::from_serializable(&fingerprint)?,
                };
                Ok(replay_on(connection, &identity, request).await?)
            })
        })
    }

    fn directory<'a>(
        &'a self,
        request: &'a WsDirectoryRequest<'a>,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        if let Err(error) = require_pool_hr(&self.holding_id, request.actor) {
            return Box::pin(async move { Err(error) });
        }
        let actor = request.actor;
        let consumer = request.consumer;
        let key = request.key;
        let operation = request.operation;
        let input = request.input;
        let proof = request.proof;
        let person_id = request.person_id;
        let identity = self.identity(actor);
        let mut registry = match self.registry(&identity, consumer) {
            Ok(registry) => registry,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let binding = WsNativeBinding {
            key: key.to_owned(),
            operation: operation.to_owned(),
            input: input.clone(),
            marker: ws_policy(consumer).startup_marker.to_owned(),
            proof: proof.clone(),
        };
        if let Err(error) = registry.set_binding(&identity, binding) {
            return Box::pin(async move { Err(error) });
        }
        let actor = actor.clone();
        let key = key.to_owned();
        let input = input.clone();
        let person_id = person_id.map(ToOwned::to_owned);
        run_holding(self.pool.clone(), move |connection| {
            let actor = actor.clone();
            let identity = identity.clone();
            let registry = registry.clone();
            let key = key.clone();
            let input = input.clone();
            let person_id = person_id.clone();
            Box::pin(async move {
                require_pool_hr(&identity.holding_id, &actor)?;
                PgWsBackend.owner_source_locks_on(connection, true).await?;
                require_releases_on(connection, &actor.company_id, consumer).await?;
                Ok(save_directory_person_on(
                    connection,
                    &identity,
                    &registry,
                    person_id.as_deref(),
                    &input,
                    &key,
                )
                .await?)
            })
        })
    }

    fn directory_person<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
        engagement_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let company_id = actor.company_id.clone();
        let person_id = person_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let company_id = company_id.clone();
            let person_id = person_id.clone();
            let engagement_id = engagement_id.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                Ok(PgWsBackend
                    .directory_person_on(
                        connection,
                        &company_id,
                        &person_id,
                        Some(&engagement_id),
                        None,
                        None,
                    )
                    .await?)
            })
        })
    }

    fn preview<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        input: &'a Value,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let identity = self.identity(actor);
        let input = input.clone();
        run_holding(self.pool.clone(), move |connection| {
            let identity = identity.clone();
            let input = input.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                Ok(preview_lifecycle_on(connection, &identity, &input).await?)
            })
        })
    }

    fn submit<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        key: &'a str,
        proof: &'a Value,
        input: &'a Value,
        token: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let identity = self.identity(actor);
        let mut registry = match self.registry(&identity, consumer) {
            Ok(registry) => registry,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let binding = WsNativeBinding {
            key: key.to_owned(),
            operation: super::engine::OP_LIFECYCLE_SUBMIT.to_owned(),
            input: input.clone(),
            marker: ws_policy(consumer).placement_marker.to_owned(),
            proof: proof.clone(),
        };
        if let Err(error) = registry.set_binding(&identity, binding) {
            return Box::pin(async move { Err(error) });
        }
        let actor = actor.clone();
        let key = key.to_owned();
        let input = input.clone();
        let token = token.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let actor = actor.clone();
            let identity = identity.clone();
            let registry = registry.clone();
            let key = key.clone();
            let input = input.clone();
            let token = token.clone();
            Box::pin(async move {
                require_pool_hr(&identity.holding_id, &actor)?;
                PgWsBackend.owner_source_locks_on(connection, true).await?;
                require_releases_on(connection, &actor.company_id, consumer).await?;
                Ok(save_lifecycle_on(
                    connection,
                    &identity,
                    &registry,
                    &input,
                    &key,
                    &token,
                )
                .await?)
            })
        })
    }

    fn cancel<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value> {
        // The trait carries no consumer on this arm (TS cancel binds no
        // native command and writes no proof), so the registry stays
        // unregistered: the writer fingerprint is its own fallback and
        // the committed result needs no marker.
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let identity = self.identity(actor);
        let registry = WsUnitRegistry::new();
        let actor = actor.clone();
        let case_id = case_id.to_owned();
        let key = key.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let actor = actor.clone();
            let identity = identity.clone();
            let registry = registry.clone();
            let case_id = case_id.clone();
            let key = key.clone();
            Box::pin(async move {
                require_pool_hr(&identity.holding_id, &actor)?;
                PgWsBackend.owner_source_locks_on(connection, true).await?;
                Ok(cancel_lifecycle_on(
                    connection,
                    &identity,
                    &registry,
                    &case_id,
                    expected_version,
                    &key,
                )
                .await?)
            })
        })
    }

    fn person_image<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, String> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let company_id = actor.company_id.clone();
        let person_id = person_id.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let company_id = company_id.clone();
            let person_id = person_id.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                Ok(PgWsBackend
                    .person_image_on(connection, &company_id, &person_id)
                    .await?)
            })
        })
    }

    fn evidence<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        record_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, String> {
        if let Err(error) = require_pool_hr(&self.holding_id, actor) {
            return Box::pin(async move { Err(error) });
        }
        let company_id = actor.company_id.clone();
        let record_id = record_id.to_owned();
        run_holding(self.pool.clone(), move |connection| {
            let company_id = company_id.clone();
            let record_id = record_id.clone();
            Box::pin(async move {
                PgWsBackend.owner_source_locks_on(connection, false).await?;
                Ok(PgWsBackend
                    .evidence_on(connection, &company_id, &record_id)
                    .await?)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_learning_worker_startup::domain::LearningWorkerStartupActor;

    fn actor(permissions: &[&str]) -> LearningWorkerStartupActor {
        LearningWorkerStartupActor {
            company_id: "co-1".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            role: "hr_admin".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            authority: Some(super::super::domain::SealedWorkAuthority {
                session_id: "session-1".to_owned(),
                revision: 4,
                assignment_version: 2,
            }),
            iam: json!({
                "permissions": permissions,
                "personId": Value::Null,
                "principalId": "principal-1",
            }),
            assignment_scope_kind: "branch".to_owned(),
            assignment_scope_node_id: Some("branch-1".to_owned()),
        }
    }

    fn holding_actor(permissions: &[&str]) -> LearningWorkerStartupActor {
        let mut actor = actor(permissions);
        actor.branch_id = None;
        actor.assignment_scope_kind = "holding".to_owned();
        actor.assignment_scope_node_id = None;
        actor
    }

    #[test]
    fn releases_match_the_ts_source_policy() {
        assert_eq!(
            ws_releases(WsConsumer::Learn),
            ["learning", "people_payroll"]
        );
        assert_eq!(
            ws_releases(WsConsumer::Projects),
            ["projects", "people_payroll"]
        );
    }

    #[test]
    fn company_hr_pre_gate_requires_both_permissions() {
        assert!(require_company_hr(&actor(&["people.manage", "organization.manage"])).is_ok());
        for missing in [
            &["people.manage"][..],
            &["organization.manage"][..],
            &[][..],
        ] {
            let error = require_company_hr(&actor(missing)).unwrap_err();
            assert_eq!(error.code, "COMPANY_HR_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn pool_gate_requires_permissions_sealed_holding_authority() {
        let both = &["people.manage", "organization.manage"][..];
        assert!(require_pool_hr("hold-1", &holding_actor(both)).is_ok());
        for missing in [&["people.manage"][..], &["organization.manage"][..], &[][..]] {
            let error = require_pool_hr("hold-1", &holding_actor(missing)).unwrap_err();
            assert_eq!(error.code, "COMPANY_HR_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
        for mutate in [
            |actor: &mut LearningWorkerStartupActor| {
                actor.branch_id = Some("branch-1".to_owned());
            },
            |actor: &mut LearningWorkerStartupActor| {
                actor.department_id = Some("dept-1".to_owned());
            },
            |actor: &mut LearningWorkerStartupActor| {
                actor.assignment_scope_kind = "branch".to_owned();
            },
            |actor: &mut LearningWorkerStartupActor| {
                actor.authority = None;
            },
        ] {
            let mut scoped = holding_actor(both);
            mutate(&mut scoped);
            let error = require_pool_hr("hold-1", &scoped).unwrap_err();
            assert_eq!(error.code, "COMPANY_HR_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
        let beta_error = require_pool_hr_beta("hold-1", &holding_actor(both), true).unwrap_err();
        assert_eq!(beta_error.code, "COMPANY_HR_REQUIRED");
        assert_eq!(beta_error.kind, FailureKind::Forbidden);
        assert!(require_pool_hr_beta("hold-1", &holding_actor(both), false).is_ok());
    }

    #[test]
    fn release_decision_matches_the_production_gate() {
        assert!(release_decision(false, "learning", false, false).is_ok());
        assert!(release_decision(false, "people_payroll", false, false).is_ok());
        assert!(release_decision(true, "people_payroll", false, true).is_ok());
        for module in ["learning", "projects", "people_payroll"] {
            assert!(release_decision(true, module, true, false).is_ok());
        }
        let error = release_decision(true, "nope", true, true).unwrap_err();
        assert_eq!(error.code, "FEATURE_COMING_SOON");
        assert!(error.message.contains("outside the approved release scopes"));
        let error = release_decision(true, "people_payroll", false, false).unwrap_err();
        assert_eq!(error.code, "FEATURE_COMING_SOON");
        assert!(error.message.contains("not activated"));
        for module in ["learning", "projects"] {
            let error = release_decision(true, module, false, true).unwrap_err();
            assert_eq!(error.code, "FEATURE_COMING_SOON");
            assert!(error.message.contains("outside the approved release scopes"));
        }
    }

    #[test]
    fn rollout_active_sql_uses_the_built_or_unbuilt_predicate_under_share() {
        assert_eq!(
            SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_BUILT
                .matches("software_version=$3")
                .count(),
            2
        );
        assert!(!SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_BUILT.contains("__PP_RELEASE__"));
        assert!(SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_UNBUILT.contains("available' AND FALSE"));
        let (sql, bind) = module_active_sql();
        assert!(sql.starts_with("SELECT 1 FROM company_feature_rollouts f WHERE "));
        assert!(sql.ends_with(" FOR SHARE"));
        assert!(!sql.contains("__PP_RELEASE__"));
        if release_version() == "unbuilt" {
            assert_eq!(bind, None);
            assert!(sql.contains(SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_UNBUILT));
        } else {
            assert_eq!(bind.as_deref(), Some(release_version()));
            assert!(sql.contains("company_release_acceptances"));
        }
    }

    #[test]
    fn rollout_sql_binds_only_valid_release_versions() {
        let valid = format!("release-{}", "a1".repeat(32));
        let (sql, bind) = module_active_sql_for(&valid);
        assert_eq!(bind.as_deref(), Some(valid.as_str()));
        assert!(sql.contains("software_version=$3"));
        assert!(!sql.contains(&valid));
        assert!(!sql.contains("__PP_RELEASE__"));
        let (sql, bind) = module_active_sql_for("unbuilt");
        assert_eq!(bind, None);
        assert!(sql.contains(SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_UNBUILT));
        assert_eq!(module_active_sql_for("").1, None);
        let upper = format!("release-{}", "A".repeat(64));
        assert_eq!(module_active_sql_for(&upper).1, None);
        for invalid in [
            "a'b",
            "v1test' OR software_version='anything",
            "release-xyz",
            "release-A1",
        ] {
            let (sql, bind) = module_active_sql_for(invalid);
            assert_eq!(bind, None, "{invalid}");
            assert!(
                sql.contains(SQL_WORKER_STARTUP_ROLLOUT_ACTIVE_UNBUILT),
                "{invalid}"
            );
            assert!(!sql.contains(invalid), "{invalid}");
        }
    }

    #[test]
    fn production_gate_defaults_closed_without_explicit_dev_or_test() {
        assert!(production_gate(Some("production")));
        assert!(production_gate(None));
        assert!(production_gate(Some("")));
        assert!(production_gate(Some("prod")));
        assert!(production_gate(Some("staging")));
        assert!(!production_gate(Some("development")));
        assert!(!production_gate(Some("test")));
    }

    #[test]
    fn engineering_probe_is_per_company_and_release_locks_cover_predicate() {
        assert!(SQL_WORKER_STARTUP_ENGINEERING.contains("e.company_id=$1"));
        assert!(SQL_WORKER_STARTUP_ENGINEERING.contains("e.enabled"));
        assert!(SQL_WORKER_STARTUP_ENGINEERING.contains(
            "e.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint"
        ));
        assert!(SQL_WORKER_STARTUP_ENGINEERING.contains("e.run_id ~ '^[a-f0-9]{12}$'"));
        assert!(
            SQL_WORKER_STARTUP_ENGINEERING.contains("e.source_fingerprint ~ '^[a-f0-9]{64}$'")
        );
        assert!(SQL_WORKER_STARTUP_ENGINEERING
            .contains("e.release_manifest_sha256 ~ '^[a-f0-9]{64}$'"));
        assert!(SQL_WORKER_STARTUP_ENGINEERING
            .contains("e.software_version='release-'||e.source_fingerprint"));
        assert!(SQL_WORKER_STARTUP_ENGINEERING
            .contains("current_database() IN ('erpx_browser_'||e.run_id||'_h001_db'"));
        assert!(SQL_WORKER_STARTUP_ENGINEERING.contains("'_h003_db'"));
        assert!(SQL_WORKER_STARTUP_RELEASE_LOCKS.contains("IN SHARE MODE NOWAIT"));
        for table in [
            "company_feature_rollouts",
            "company_release_acceptances",
            "company_release_gate_reviews",
            "company_release_revisions",
            "company_legal_release_revisions",
            "engineering_verification_contexts",
            "company_business_acceptance",
            "assignments",
            "organization_nodes",
            "finance_charts",
            "commerce_settings",
            "pos_settings",
            "pms_properties",
            "hr_pay_groups",
        ] {
            assert!(SQL_WORKER_STARTUP_RELEASE_LOCKS.contains(table), "missing {table}");
        }
    }

    #[test]
    fn purpose_helpers_match_the_ts_matrix() {
        assert_eq!(history_purpose(true), WsPurpose::History);
        assert_eq!(history_purpose(false), WsPurpose::NewWork);
        assert_eq!(cancel_purpose(true), WsPurpose::History);
        assert_eq!(cancel_purpose(false), WsPurpose::SettleExisting);
    }

    #[test]
    fn numbered_renumbers_question_marks_in_order() {
        assert_eq!(numbered("a=? AND b=? AND c=$1"), "a=$1 AND b=$2 AND c=$1");
        assert_eq!(numbered("no binds"), "no binds");
    }

    #[test]
    fn receipt_value_parses_json_and_keeps_raw_text() {
        assert_eq!(
            receipt_value("lifecycle-k", r#"{"id":"x","version":1}"#, "hash-1"),
            json!({"recordId":"lifecycle-k","resultJson":{"id":"x","version":1},"requestHash":"hash-1"})
        );
        assert_eq!(
            receipt_value("p-1", "not json", "hash-2")["resultJson"],
            json!("not json")
        );
    }

    #[test]
    fn witness_statements_resolve_with_the_bound_counts() {
        for (kind, binds, last) in [
            (RD_WORKER_STARTUP_SOURCE_LEARN, 4, "$4"),
            (RD_WORKER_STARTUP_SOURCE_PROJECTS, 4, "$4"),
            (RD_WORKER_STARTUP_PLACEMENT_LEARN, 3, "$3"),
            (RD_WORKER_STARTUP_PLACEMENT_PROJECTS, 3, "$3"),
        ] {
            let statement = read_statement(kind).expect("witness statement registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            let sql = numbered(statement.sql);
            assert!(!sql.contains('?'), "{kind} keeps a placeholder");
            assert!(sql.contains(last), "{kind} missing {last}");
        }
    }

    #[test]
    fn evidence_and_active_staff_sql_keep_their_shapes() {
        assert!(!SQL_WORKER_STARTUP_EVIDENCE.contains('?'));
        for bind in ["$1", "$2", "$3", "$4", "$5", "$6"] {
            assert!(SQL_WORKER_STARTUP_EVIDENCE.contains(bind), "missing {bind}");
        }
        assert!(SQL_WORKER_STARTUP_EVIDENCE.contains("jsonb_build_object('receipts'"));
        assert!(
            SQL_WORKER_STARTUP_EVIDENCE.contains("FROM audit_events a JOIN command_receipts r")
        );
        assert!(
            SQL_WORKER_STARTUP_EVIDENCE.contains("FROM outbox_events o WHERE o.aggregate_id=$5")
        );
        assert!(SQL_ACTIVE_STAFF_PERSON.starts_with("SELECT p.id FROM hr_people p"));
        assert!(SQL_ACTIVE_STAFF_PERSON.contains("p.merged_into_id IS NULL"));
        assert!(SQL_ACTIVE_STAFF_PERSON.contains("e.status='active'"));
        assert!(!SQL_ACTIVE_STAFF_PERSON.contains("LIMIT 1"));
        assert!(SQL_ACTIVE_STAFF_PERSON.contains("LIMIT 2"));
    }

    #[test]
    fn schema_binds_come_from_the_fixed_consumer_policy() {
        let learn = ws_policy(WsConsumer::Learn);
        assert_eq!(learn.starter_table, "people_learning_worker_starters");
        assert_eq!(learn.placement_table, "people_learning_worker_placements");
        let projects = ws_policy(WsConsumer::Projects);
        assert_eq!(projects.starter_table, "people_project_worker_starters");
        assert_eq!(projects.placement_table, "people_project_worker_placements");
    }

    #[test]
    fn person_image_sql_is_the_lane9_statement() {
        assert_eq!(SQL_PERSON_IMAGE.matches('$').count(), 14);
        assert!(SQL_PERSON_IMAGE.contains("jsonb_build_object"));
    }

    #[test]
    fn state_and_directory_statements_resolve_with_bound_counts() {
        for (kind, binds) in [
            (RD_PROJECT_WORKER_PERSON_USER, 2),
            (RD_PROJECT_WORKER_ACCOUNT_LEARN, 2),
            (RD_PROJECT_WORKER_ACCOUNT_PROJECTS, 2),
            (RD_PROJECT_PEOPLE, 4),
            (RD_PROJECT_WORKER_PERSON, 2),
            (RD_PROJECT_ENGAGEMENTS, 2),
            (RD_PROJECT_ACTIVE_SOURCES, 1),
            (RD_PROJECT_WORKER_STARTER_LEARN, 2),
            (RD_PROJECT_WORKER_STARTER_PROJECTS, 2),
            (RD_PROJECT_WORKER_PLACEMENTS_LEARN, 2),
            (RD_PROJECT_WORKER_PLACEMENTS_PROJECTS, 2),
            (RD_PROJECT_WORKER_MARKED_LEARN, 1),
            (RD_PROJECT_WORKER_MARKED_PROJECTS, 1),
            (RD_ORG_DIRECTORY_PERSON, 10),
        ] {
            let statement =
                read_statement(kind).unwrap_or_else(|| panic!("{kind} statement registered"));
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert!(!numbered(statement.sql).contains('?'), "{kind}");
        }
        let directory = numbered(read_statement(RD_ORG_DIRECTORY_PERSON).unwrap().sql);
        assert!(directory.contains("$10"), "directory person keeps 10 binds");
        assert!(directory.contains("e.worker_type='employee'"));
        let people = read_statement(RD_PROJECT_PEOPLE).unwrap().sql;
        assert!(people.contains("user_id=? OR lower(email)=lower(?) OR id=?"));
    }

    fn identity(iam: Value) -> WsUnitIdentity {
        WsUnitIdentity {
            holding_id: "hold-1".to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: None,
            department_id: None,
            user_id: "user-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            role: json!("hr"),
            authority: Value::Null,
            iam,
            assignment_scope_kind: String::new(),
            assignment_scope_node_id: None,
        }
    }

    fn startup_proof(kind: &str) -> Value {
        json!({
            "kind": kind, "companyId": "co-1", "accountId": "user-1",
            "personId": "person-1", "engagementId": "eng-1",
            "commandId": "key-1", "operation": "people.directory.create",
            "mode": "create", "resultVersion": 1
        })
    }

    #[test]
    fn unit_identity_image_matches_the_ts_stringify() {
        let actor = identity(json!({"personId": null, "roles": ["hr"]}));
        assert_eq!(
            actor.image(),
            r#"["hold-1","co-1",null,null,"user-1","asg-1","hr",null,{"personId":null,"roles":["hr"]}]"#
        );
        assert_eq!(
            actor.image_with_iam_person("person-1"),
            r#"["hold-1","co-1",null,null,"user-1","asg-1","hr",null,{"personId":"person-1","roles":["hr"]}]"#
        );
        assert!(actor.iam_person_is_null());
        assert_eq!(actor.iam_person_id(), None);
        let linked = identity(json!({"personId": "person-1"}));
        assert!(!linked.iam_person_is_null());
        assert_eq!(linked.iam_person_id(), Some("person-1"));
        // TS spread of a null iam yields just {personId}.
        let bare = identity(Value::Null);
        assert_eq!(
            bare.image_with_iam_person("person-1"),
            r#"["hold-1","co-1",null,null,"user-1","asg-1","hr",null,{"personId":"person-1"}]"#
        );
    }

    #[test]
    fn company_hr_scope_gate_rejects_beta_scoped_and_non_holding() {
        let actor = identity(Value::Null);
        assert!(require_company_hr_scope(&actor, false, "holding").is_ok());
        for (beta, scope) in [(true, "holding"), (false, "company"), (false, "")] {
            let error = require_company_hr_scope(&actor, beta, scope).unwrap_err();
            assert_eq!(error.code, "COMPANY_HR_REQUIRED");
        }
        let mut branched = identity(Value::Null);
        branched.branch_id = Some("br-1".to_owned());
        assert_eq!(
            require_company_hr_scope(&branched, false, "holding")
                .unwrap_err()
                .code,
            "COMPANY_HR_REQUIRED"
        );
        let mut departmental = identity(Value::Null);
        departmental.department_id = Some("dept-1".to_owned());
        assert!(require_company_hr_scope(&departmental, false, "holding").is_err());
    }

    #[test]
    fn registry_enforces_unit_binding_and_owned_rules() {
        let actor = identity(json!({"personId": null}));
        let mut registry = WsUnitRegistry::new();
        assert_eq!(
            registry.require(&actor).unwrap_err().code,
            "PROJECT_WORKER_UNIT_REQUIRED"
        );
        registry.register(actor.clone(), WsConsumer::Learn).unwrap();
        assert_eq!(registry.consumer(), Some(WsConsumer::Learn));
        assert_eq!(
            registry
                .register(actor.clone(), WsConsumer::Learn)
                .unwrap_err()
                .code,
            "PROJECT_WORKER_UNIT_MISMATCH"
        );
        let mut stranger = identity(json!({"personId": null}));
        stranger.user_id = "user-2".to_owned();
        assert_eq!(
            registry.require(&stranger).unwrap_err().code,
            "PROJECT_WORKER_UNIT_REQUIRED"
        );

        let proof = startup_proof("learning-worker-startup");
        let borrowed = WsNativeBinding {
            key: "key-1".to_owned(),
            operation: "people.directory.create".to_owned(),
            input: json!({"mode": "create"}),
            marker: "_projectWorkerStartup".to_owned(),
            proof: startup_proof("project-worker-startup"),
        };
        // A projects proof/kind cannot bind a learn unit.
        assert_eq!(
            registry.set_binding(&actor, borrowed).unwrap_err().code,
            "PROJECT_WORKER_UNIT_MISMATCH"
        );

        let binding = WsNativeBinding {
            key: "key-1".to_owned(),
            operation: "people.directory.create".to_owned(),
            input: json!({"mode": "create"}),
            marker: "_learningWorkerStartup".to_owned(),
            proof: proof.clone(),
        };
        registry.set_binding(&actor, binding.clone()).unwrap();
        // Single binding rule.
        assert_eq!(
            registry
                .set_binding(&actor, binding.clone())
                .unwrap_err()
                .code,
            "PROJECT_WORKER_UNIT_MISMATCH"
        );
        assert_eq!(
            registry
                .binding_input(
                    &actor,
                    "key-1",
                    "people.directory.create",
                    &json!({"fallback": true})
                )
                .unwrap(),
            json!({"mode": "create"})
        );
        assert_eq!(
            registry
                .binding_input(&actor, "key-2", "people.directory.create", &json!({}))
                .unwrap_err()
                .code,
            "PROJECT_WORKER_UNIT_MISMATCH"
        );
        let marked = registry
            .mark_result(
                &actor,
                "key-1",
                "people.directory.create",
                json!({"id": "person-1", "version": 1}),
            )
            .unwrap();
        assert_eq!(marked["_learningWorkerStartup"], proof);
        assert_eq!(marked["id"], json!("person-1"));
        registry.clear_binding();
        // Unbound writers fall back to their own input (TS binding.ts:29).
        assert_eq!(
            registry
                .binding_input(
                    &actor,
                    "key-1",
                    "people.directory.create",
                    &json!({"own": 1})
                )
                .unwrap(),
            json!({"own": 1})
        );

        let effect = WsOwnedSelfDirectory {
            key: "key-1".to_owned(),
            operation: "people.directory.create".to_owned(),
            proof: proof.clone(),
            image: Some("img-1".to_owned()),
        };
        registry.register_owned(&actor, effect.clone()).unwrap();
        assert_eq!(
            registry.register_owned(&actor, effect).unwrap_err().code,
            "PROJECT_WORKER_UNIT_MISMATCH"
        );
        assert_eq!(
            registry.owned(&actor).unwrap().unwrap().image.as_deref(),
            Some("img-1")
        );
        registry.release();
        assert_eq!(registry.consumer(), None);
        assert_eq!(
            registry.require(&actor).unwrap_err().code,
            "PROJECT_WORKER_UNIT_REQUIRED"
        );
    }

    #[test]
    fn owned_eligibility_matches_the_ts_predicate() {
        let iam_null = json!({"personId": null});
        let proof = startup_proof("learning-worker-startup");
        assert!(ws_owned_eligible(
            &proof,
            "people.directory.create",
            "user-1",
            &iam_null
        ));
        assert!(ws_owned_eligible(
            &startup_proof("project-worker-startup"),
            "people.directory.update",
            "user-1",
            &iam_null
        ));
        assert!(!ws_owned_eligible(
            &proof,
            "people.lifecycle.submit",
            "user-1",
            &iam_null
        ));
        assert!(!ws_owned_eligible(
            &proof,
            "people.directory.create",
            "user-2",
            &iam_null
        ));
        assert!(!ws_owned_eligible(
            &proof,
            "people.directory.create",
            "user-1",
            &json!({"personId": "person-9"})
        ));
        assert!(!ws_owned_eligible(
            &proof,
            "people.directory.create",
            "user-1",
            &Value::Null
        ));
        let placement = json!({"kind": "learning-worker-placement", "accountId": "user-1"});
        assert!(!ws_owned_eligible(
            &placement,
            "people.directory.create",
            "user-1",
            &iam_null
        ));
    }

    #[test]
    fn boundary_keys_and_priming_follow_the_ts_unit() {
        assert_eq!(ws_purchase_unit_key("uuid-1"), "project-worker:uuid-1");
        assert_eq!(
            ws_boundary_keys("project-worker:uuid-1"),
            [
                "project-worker:uuid-1:0".to_owned(),
                "project-worker:uuid-1:1".to_owned()
            ]
        );
        let company = CompanyId::new("co-1").unwrap();
        let boundaries = ws_boundaries(
            PackageEnforcementMode::Enforced,
            WsConsumer::Learn,
            company,
            WsPurpose::NewWork,
            "project-worker:uuid-1",
        )
        .unwrap();
        assert_eq!(boundaries.len(), 2);
        let first = boundaries[0].as_ref().expect("enforced boundary");
        assert_eq!(first.key(), "project-worker:uuid-1:0");
        assert_eq!(first.mode(), PackageEnforcementMode::Enforced);
        assert_eq!(
            boundaries[1].as_ref().unwrap().key(),
            "project-worker:uuid-1:1"
        );
        let company = CompanyId::new("co-1").unwrap();
        let disabled = ws_boundaries(
            PackageEnforcementMode::Disabled,
            WsConsumer::Projects,
            company,
            WsPurpose::History,
            "project-worker:uuid-1",
        )
        .unwrap();
        assert!(disabled.iter().all(Option::is_none));
    }

    #[test]
    fn purchase_locks_fence_both_grant_tables() {
        assert_eq!(
            SQL_WORKER_STARTUP_PURCHASE_LOCKS,
            "LOCK TABLE company_package_grants,company_package_history_rights IN SHARE MODE NOWAIT"
        );
    }

    #[test]
    fn owner_lock_and_owned_statements_resolve_with_bound_counts() {
        for kind in [
            PP_LOCK_PROJECT_WORKER_RECEIPTS_SHARE,
            PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER,
            PP_LOCK_PROJECT_WORKER_SOURCES_SHARE,
            PP_LOCK_PROJECT_WORKER_SOURCES_WRITER,
            PP_LOCK_TABLE_PROJECT_STARTUP,
        ] {
            let statement = lock_statement(kind).unwrap_or_else(|| panic!("{kind} registered"));
            assert_eq!(statement.bind_count, 0, "{kind}");
            assert!(statement.sql.starts_with("LOCK TABLE"), "{kind}");
        }
        assert!(
            lock_statement(PP_LOCK_TABLE_PROJECT_STARTUP)
                .unwrap()
                .sql
                .contains("people_lifecycle_settings")
        );
        for (kind, binds) in [
            (RD_PROJECT_WORKER_SELF_DIRECTORY_IMAGE, 6),
            (RD_PROJECT_WORKER_OWNED_SOURCE_LEARN, 8),
            (RD_PROJECT_WORKER_OWNED_SOURCE_PROJECTS, 8),
        ] {
            let statement = read_statement(kind).unwrap_or_else(|| panic!("{kind} registered"));
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert!(!numbered(statement.sql).contains('?'), "{kind}");
        }
        let image = numbered(
            read_statement(RD_PROJECT_WORKER_SELF_DIRECTORY_IMAGE)
                .unwrap()
                .sql,
        );
        assert!(image.contains("$6"), "self-directory image keeps 6 binds");
    }

    #[test]
    fn pool_sql_keeps_owner_shapes_and_binds() {
        for (sql, probe) in [
            (SQL_WORKER_STARTUP_ORG_NODES, "kind IN ('branch','headquarters','department')"),
            (SQL_WORKER_STARTUP_ORG_POSITIONS, "organization_positions WHERE company_id=$1 AND active=1"),
            (SQL_WORKER_STARTUP_ORG_LEVELS, "staff_levels WHERE company_id=$1 AND active=1 ORDER BY rank,id"),
            (SQL_WORKER_STARTUP_ORG_IMAGE, "authority_seats s WHERE s.company_id=$4"),
            (SQL_WORKER_STARTUP_SUBJECT_MEMBERS, "iam_assignment_active(a.id,"),
            (SQL_WORKER_STARTUP_SUBJECT_LINKAGE, "FROM iam_members WHERE company_id=$1 AND user_id=$2"),
            (SQL_WORKER_STARTUP_SUBJECT_RETAINED, "FROM assignments WHERE company_id=$1 AND user_id=$2 ORDER BY id"),
            (SQL_WORKER_STARTUP_SUBJECTS, "SELECT DISTINCT a.user_id FROM assignments a WHERE a.company_id=$1"),
            (SQL_WORKER_STARTUP_CONTROL_ACCOUNT, "FROM \"user\" WHERE id=$1"),
            (SQL_WORKER_STARTUP_CONTROL_OPTIONS, "string_to_array($1::text,',')"),
        ] {
            assert!(sql.contains(probe), "missing probe {probe}");
            assert!(!sql.contains('?'), "keeps a placeholder");
        }
        assert!(SQL_WORKER_STARTUP_ORG_IMAGE.contains("$1"));
        assert!(SQL_WORKER_STARTUP_ORG_IMAGE.contains("$2"));
        assert!(SQL_WORKER_STARTUP_ORG_IMAGE.contains("$3"));
        assert!(SQL_WORKER_STARTUP_CONTROL_OPTIONS.contains("LIMIT 50"));
    }

    #[test]
    fn synthetic_identity_threads_the_sealed_actor() {
        let identity = synthetic_identity(
            "holding-1",
            &actor(&["people.manage", "organization.manage"]),
        );
        assert_eq!(identity.holding_id, "holding-1");
        assert_eq!(identity.company_id, "co-1");
        assert_eq!(identity.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(identity.department_id, None);
        assert_eq!(identity.role, json!("hr_admin"));
        assert_eq!(
            identity.authority,
            json!({"sessionId": "session-1", "revision": 4, "assignmentVersion": 2})
        );
        assert_eq!(
            identity.iam["permissions"],
            json!(["people.manage", "organization.manage"])
        );
        assert_eq!(identity.iam["principalId"], json!("principal-1"));
        assert_eq!(identity.assignment_scope_kind, "branch");
        assert_eq!(identity.assignment_scope_node_id.as_deref(), Some("branch-1"));
        assert!(identity.iam_person_is_null());
        assert!(ws_owned_eligible(
            &json!({"kind": "learning-worker-startup", "accountId": "user-1"}),
            "people.directory.create",
            "user-1",
            &identity.iam,
        ));
        let mut unsealed = actor(&["people.manage"]);
        unsealed.role = String::new();
        unsealed.authority = None;
        unsealed.iam = Value::Null;
        let sealed = synthetic_identity("holding-1", &unsealed);
        assert_eq!(sealed.role, Value::Null);
        assert_eq!(sealed.authority, Value::Null);
        assert_eq!(sealed.iam, json!({"permissions": ["people.manage"]}));
        assert!(!sealed.iam_person_is_null());
    }

    #[test]
    fn replay_transforms_match_the_engine_shapes() {
        let body = json!({
            "mode": "create", "accountId": "acct-1", "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": {"legalName": "Ada Lovelace", "email": "ada@example.com"}
        });
        let created = replay_create_input(&body);
        assert_eq!(created["linkedMemberUserId"], json!("acct-1"));
        assert_eq!(created["expectedVersion"], json!(1));
        assert_eq!(created["legalName"], json!("Ada Lovelace"));
        assert_eq!(created["mode"], Value::Null);

        let row = json!({
            "legal_name": "Ada Lovelace", "preferred_name": null, "email": "ada@example.com",
            "phone": null, "work_email": null, "work_phone": null, "country_code": "TH",
            "branch_id": "br-1", "department_id": null, "job_title": "Engineer",
            "worker_type": "employee", "employment_type": "salaried",
            "start_date": "2026-01-05", "currency": "THB", "manager_person_id": null,
            "level_id": "lv-1", "position_id": null, "engagement_id": "eng-1"
        });
        let link_body = json!({
            "accountId": "acct-1", "expectedVersion": 3, "expectedEngagementVersion": 2,
            "reason": "Link the prepared worker"
        });
        let linked = replay_link_input(&row, &link_body);
        assert_eq!(linked["legalName"], json!("Ada Lovelace"));
        assert_eq!(linked["preferredName"], json!(""));
        assert_eq!(linked["departmentId"], Value::Null);
        assert_eq!(linked["linkedMemberUserId"], json!("acct-1"));
        assert_eq!(linked["expectedVersion"], json!(3));
        assert_eq!(linked["engagementId"], json!("eng-1"));
        assert_eq!(linked["expectedEngagementVersion"], json!(2));
        assert_eq!(linked["acceptRecommendedPay"], json!(false));

        let placed = replay_placement_input(
            "person-1",
            "eng-1",
            &json!({
                "positionId": "pos-1", "managerPersonId": null,
                "effectiveAt": 1798761600000_i64, "timezone": "Asia/Bangkok",
                "reason": "Learning placement"
            }),
        );
        assert_eq!(
            placed,
            json!({
                "kind": "onboarding", "personId": "person-1", "engagementId": "eng-1",
                "positionId": "pos-1", "managerPersonId": null,
                "effectiveAt": 1798761600000_i64, "timezone": "Asia/Bangkok",
                "reason": "Learning placement", "expectedVersion": 0,
                "acceptRecommendedPay": false, "acceptRecommendedLeave": false
            })
        );
    }

    #[test]
    fn account_updated_at_is_preserved_or_retries() {
        let mut object = serde_json::Map::new();
        object.insert("id".to_owned(), Value::String("user-1".to_owned()));
        object.insert("updatedAt".to_owned(), Value::Null);
        let account = account_with_updated_at(Value::Object(object), Some(42)).unwrap();
        assert_eq!(account["updatedAt"].as_i64(), Some(42));
        assert_eq!(account["id"].as_str(), Some("user-1"));
        let err =
            account_with_updated_at(Value::Object(serde_json::Map::new()), None).unwrap_err();
        assert_eq!(err.code, "PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_UNAVAILABLE");
    }
}
