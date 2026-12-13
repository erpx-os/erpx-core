//! Composition-owned family version-step ports for the Files generic
//! record bind (lead L1 draft; R7T9W17, apply-checked, not leased-DB
//! proven).
//!
//! `AuthorizeGenericBindVersions` (Files) re-authorizes and freshness-
//! checks, then dispatches `version_step` here by family in the
//! retained specials order (portal collaboration, sensitive, then
//! remaining-operational). Each arm runs its owner's registered Rust
//! CAS statement on the caller's connection with binds
//! `[now, target_id, expected_version]`; zero rows affected is the
//! retained `ATTACHMENT_TARGET_CHANGED` conflict. Targets outside the
//! retained TypeScript record-step sets fail closed with the retained
//! `RECORD_ATTACHMENT_BIND_UNSUPPORTED` — including the two sensitive
//! guard-only kinds (`people_clearance_task`, `payroll_run`): the
//! TypeScript sensitive record set excludes them even though
//! people-payroll registers step statements for them.
//!
//! `version_guard` stays fail-closed: the generic-bind path never
//! calls a family guard (`AuthorizeGenericBindVersions::assert_version`
//! is the guard), and no landed caller drives these guards through
//! this draft. Widen only with a named caller plus leased parity.
//!
//! Statements resolve through owner public registries where exported.
//! The verbatim consts below are the composition precedent for owners
//! whose write registry is not re-exported (talent, benefits,
//! marketing asset step, maintenance work, commerce order steps,
//! procurement bill); each cites its registry source.

#[cfg(feature = "existing-business")]
use erpx_files_server::public::portal_collaboration_policy::PortalCollaborationVersionPort;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::remaining_operational_policy::RemainingOperationalVersionPort;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::sensitive_policy::SensitiveVersionPort;
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
#[cfg(feature = "existing-business")]
use sqlx::PgConnection;

#[cfg(feature = "existing-business")]
fn guard_unavailable() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_TARGET_UNSUPPORTED",
        "This file target has no atomic version guard.",
    )
}

#[cfg(feature = "existing-business")]
fn step_unsupported() -> BusinessError {
    BusinessError::invalid(
        "RECORD_ATTACHMENT_BIND_UNSUPPORTED",
        "This record does not support standalone document binding.",
    )
}

#[cfg(feature = "existing-business")]
fn target_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_TARGET_CHANGED",
        "The record changed before evidence was bound.",
    )
}

#[cfg(feature = "existing-business")]
fn step_persistence_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GENERIC_BIND_VERSION_STEP_UNAVAILABLE",
        "This record version step is unavailable.",
    )
}

/// Mirror retained `?` positional placeholders to Postgres `$n`
/// (composition precedent in `attachment_dispatcher_ports`).
/// Statements already in `$n` form (people-payroll) pass through.
#[cfg(feature = "existing-business")]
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

#[cfg(feature = "existing-business")]
async fn run_step(
    c: &mut PgConnection,
    sql: &str,
    now: i64,
    target_id: &str,
    expected: i64,
) -> Result<(), BusinessError> {
    let sql = renumber(sql);
    let done = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(now)
        .bind(target_id)
        .bind(expected)
        .execute(&mut *c)
        .await
        .map_err(|_| step_persistence_unavailable())?;
    if done.rows_affected() == 0 {
        return Err(target_changed());
    }
    Ok(())
}

/// Portal collaboration step: `social_post` only (TS
/// `portalAttachmentCollaborationFacts`, kind
/// `social_post_version_step` in collaboration's public wf1a7
/// registry).
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffPortalCollaborationVersions;

#[cfg(feature = "existing-business")]
impl PortalCollaborationVersionPort for StaffPortalCollaborationVersions {
    fn version_guard<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _command_id: &'a str,
        _target_type: &'a str,
        _target_id: &'a str,
        _company_id: &'a str,
        _version: i64,
        _index: usize,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(guard_unavailable().into()) })
    }

    fn version_step<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            match target_type {
                "social_post" => match erpx_collaboration_server::public::wf1a7::owner_sql(
                    "social_post_version_step",
                ) {
                    Some(sql) => run_step(c, sql, now, target_id, expected_version)
                        .await
                        .map_err(PgTransactionError::from),
                    None => Err(step_unsupported().into()),
                },
                _ => Err(step_unsupported().into()),
            }
        })
    }
}

// Talent write registry is not re-exported on talent's public
// surface; SQL carried verbatim from
// `modules/talent/server/src/adapters/native_talent_write_sql.rs`
// (kinds `talent_write_attachment_version_candidate` / `_offer`).
#[cfg(feature = "existing-business")]
const SQL_TALENT_CANDIDATE_STEP: &str =
    "UPDATE talent_candidates SET version=version+1,updated_at=? WHERE id=? AND version=?";
#[cfg(feature = "existing-business")]
const SQL_TALENT_OFFER_STEP: &str =
    "UPDATE talent_offers SET version=version+1,updated_at=? WHERE id=? AND version=?";

// Benefits write kinds are not re-exported on benefits' public
// surface; SQL carried verbatim from
// `modules/benefits/server/src/adapters/native_owner_read_sql.rs`
// (`WRITE_ATTACHMENT_VERSION_STEP_*`).
#[cfg(feature = "existing-business")]
const SQL_BENEFIT_PLAN_STEP: &str =
    "UPDATE benefit_plans SET version=version+1,updated_at=? WHERE id=? AND version=?";
#[cfg(feature = "existing-business")]
const SQL_BENEFIT_DEPENDENT_STEP: &str =
    "UPDATE benefit_dependents SET version=version+1,updated_at=? WHERE id=? AND version=?";
#[cfg(feature = "existing-business")]
const SQL_BENEFIT_ELECTION_STEP: &str =
    "UPDATE benefit_elections SET version=version+1,updated_at=? WHERE id=? AND version=?";

/// Sensitive step: the twelve retained record targets (TS
/// `sensitiveRecordTables` shared by the people-payroll, talent and
/// learning adapters, plus benefits' kind map). People-payroll kinds
/// resolve through its public `native_command::statement`; learning
/// kinds through its public `native_plan_sql::statement`.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffSensitiveVersions;

#[cfg(feature = "existing-business")]
impl SensitiveVersionPort for StaffSensitiveVersions {
    fn version_guard<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _command_id: &'a str,
        _target_type: &'a str,
        _target_id: &'a str,
        _company_id: &'a str,
        _version: i64,
        _index: usize,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(guard_unavailable().into()) })
    }

    fn version_step<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let sensitive = match target_type {
                "hr_evaluation_assessment" => erpx_people_payroll_server::public::native_command::statement(
                    "pp_attach_sensitive_evaluation",
                )
                .map(|s| s.sql),
                "hr_person" => erpx_people_payroll_server::public::native_command::statement(
                    "pp_attach_sensitive_person",
                )
                .map(|s| s.sql),
                "people_lifecycle_case" => erpx_people_payroll_server::public::native_command::statement(
                    "pp_attach_sensitive_lifecycle_case",
                )
                .map(|s| s.sql),
                "payroll_advance" => erpx_people_payroll_server::public::native_command::statement(
                    "pp_attach_sensitive_payroll_advance",
                )
                .map(|s| s.sql),
                "payroll_final_pay" => erpx_people_payroll_server::public::native_command::statement(
                    "pp_attach_sensitive_final_pay",
                )
                .map(|s| s.sql),
                "talent_candidate" => Some(SQL_TALENT_CANDIDATE_STEP),
                "talent_offer" => Some(SQL_TALENT_OFFER_STEP),
                "learning_course" => erpx_learning_server::public::native_plan_sql::statement(
                    erpx_learning_server::public::native_plan_sql::LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION,
                ),
                "learning_assignment" => erpx_learning_server::public::native_plan_sql::statement(
                    erpx_learning_server::public::native_plan_sql::LEARNING_WR_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION,
                ),
                "benefit_plan" => Some(SQL_BENEFIT_PLAN_STEP),
                "benefit_dependent" => Some(SQL_BENEFIT_DEPENDENT_STEP),
                "benefit_election" => Some(SQL_BENEFIT_ELECTION_STEP),
                _ => None,
            };
            match sensitive {
                Some(sql) => run_step(c, sql, now, target_id, expected_version)
                    .await
                    .map_err(PgTransactionError::from),
                None => Err(step_unsupported().into()),
            }
        })
    }
}

// Verbatim owner SQL for registries not re-exported on their public
// surfaces (composition PMS precedent in
// `attachment_dispatcher_ports`):
// - maintenance work: `maintenance_wr_attachment_work_version` in
//   `modules/maintenance/server/src/adapters/native_read_sql.rs`.
// - commerce order / purchase order:
//   `commerce_write_attachment_order_version_step` and
//   `commerce_write_attachment_purchase_order_version_step` in
//   `modules/commerce/server/src/adapters/native_commerce_read_sql.rs`.
// - procurement bill: `procurement_write_attachment_version_bill`
//   in `modules/procurement/server/src/adapters/native_command_sql.rs`.
// - marketing asset: `marketing_attachment_asset_version_step` in
//   `modules/marketing/server/src/adapters/native_guard.rs`.
#[cfg(feature = "existing-business")]
const SQL_MAINTENANCE_WORK_STEP: &str =
    "UPDATE maintenance_work_orders SET version=version+1,updated_at=? WHERE id=? AND version=?";
#[cfg(feature = "existing-business")]
const SQL_COMMERCE_ORDER_STEP: &str =
    "UPDATE commerce_orders SET version=version+1,updated_at=? WHERE id=? AND version=?";
#[cfg(feature = "existing-business")]
const SQL_COMMERCE_PURCHASE_ORDER_STEP: &str = "UPDATE commerce_orders SET version=version+1,updated_at=? WHERE id=? AND version=? AND kind='purchase'";
#[cfg(feature = "existing-business")]
const SQL_PROCUREMENT_BILL_STEP: &str =
    "UPDATE procurement_bill_matches SET version=version+1,updated_at=? WHERE id=? AND version=?";
#[cfg(feature = "existing-business")]
const SQL_MARKETING_ASSET_STEP: &str =
    "UPDATE marketing_assets SET version=version+1,updated_at=? WHERE id=? AND version=?";

/// Remaining-operational step. The trait carries no purpose key:
/// `AuthorizeGenericBindVersions` only routes here when its
/// `(target_type, purpose_key)` kind matches, so the three
/// purpose-gated targets (`inventory_transfer` direct receipt,
/// `purchase_order` supplier promise, `commerce_order` signed
/// quote) reach their statement arms only on that
/// routing. Module-scoped and purpose-gated arms resolve through
/// the retained TS mains statements, because the TS operational
/// adapters for inventory, assets, maintenance, planning and
/// commerce return null for every target (their mains entries own
/// the step). Ownership per target is listed in the lane report.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffRemainingVersions;

#[cfg(feature = "existing-business")]
impl RemainingOperationalVersionPort for StaffRemainingVersions {
    fn version_guard<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _command_id: &'a str,
        _target_type: &'a str,
        _target_id: &'a str,
        _company_id: &'a str,
        _version: i64,
        _index: usize,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(guard_unavailable().into()) })
    }

    fn version_step<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let remaining = match target_type {
                "asset" => erpx_assets_server::public::caller_unit_plans::asset_caller_unit_plan(
                    erpx_assets_server::public::caller_unit_plans::PLAN_ATTACHMENT_VERSION_STEP,
                ),
                "maintenance_work" => Some(SQL_MAINTENANCE_WORK_STEP),
                "production_run" => erpx_manufacturing_server::public::native_plan::write_plan(
                    "manufacturing_write_order_version_step",
                ),
                "planning_scenario" => erpx_planning_server::public::read_source::plan(
                    erpx_planning_server::public::read_source::WR_ATTACHMENT_SCENARIO_VERSION_STEP,
                )
                .map(|plan| plan.sql),
                "inventory_transfer" => erpx_inventory_server::public::native_command::statement(
                    "inventory_write_attachment_version_transfers",
                )
                .map(|s| s.sql),
                "purchase_order" => Some(SQL_COMMERCE_PURCHASE_ORDER_STEP),
                "commerce_order" => Some(SQL_COMMERCE_ORDER_STEP),
                "supplier_bill_match" => Some(SQL_PROCUREMENT_BILL_STEP),
                "inventory_quality_spec" => {
                    erpx_quality_server::public::native_quality_read::plan_statement(
                        "quality_rd_attachment_spec_version_step",
                    )
                    .map(|s| s.sql)
                }
                "ecommerce_listing" => {
                    erpx_ecommerce_server::public::ecommerce_read_tail_r32::attachment_version_step(
                        target_type,
                    )
                }
                "marketing_asset" => Some(SQL_MARKETING_ASSET_STEP),
                "manufacturing_spec" => erpx_manufacturing_server::public::native_plan::write_plan(
                    "manufacturing_write_specification_version_step",
                ),
                _ => None,
            };
            match remaining {
                Some(sql) => run_step(c, sql, now, target_id, expected_version)
                    .await
                    .map_err(PgTransactionError::from),
                None => Err(step_unsupported().into()),
            }
        })
    }
}
