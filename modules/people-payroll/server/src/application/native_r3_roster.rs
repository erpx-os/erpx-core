//! Application ports and production port implementations for
//! `GET|POST /api/v1/holdings/{holdingSlug}/people/roster`.
//!
//! Rust mirror of the retained TS application/adapter wiring:
//! `modules/people-payroll/server/src/application/people-roster.ts`
//! (`createPeopleRosterApplication`, `RosterCommands.replay/commit`)
//! and `modules/people-payroll/server/src/adapters/people-roster.ts`
//! (`context(...)` transaction port, `rosterData` purchase attach,
//! `rosterCommand` parsed-input purchase context), with the purchase
//! gates from `modules/people-payroll/server/src/adapters/roster-purchases.ts`
//! (`rosterPurchasedAccess`, `rosterPurchasePurpose`,
//! `requireCurrentRosterAuthority`, `withRosterPurchasedTransaction`).
//!
//! Bound here, owner-locally, with SQL executed in Rust:
//! - GET purchase gate (`PgRosterPurchasePort`): enforcement mode,
//!   `people.workforce`/`history` capability check and access read
//!   (`PgCapabilityDecisionReader`, Commercial), and the roster
//!   assignment authority lock (`PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY`).
//! - POST command port (`PgRosterCommandPort`): serializable unit of
//!   work, receipt replay before the engine, the committed owner
//!   engine (`apply_roster_command_on`, every `applyCommand` branch),
//!   and receipt commit after it, inside the same transaction.
//! - Disabled enforcement mode (the default) runs the plain
//!   transaction exactly as retained (`roster-purchases.ts:58`).
//!
//! Composition-supplied, by trait, because no Rust equivalent exists
//! in this crate's dependency graph (searched 2026-12-15):
//! - [`RosterReceiptPort`]: workflow `replayCommand` / `nativePpCommit`
//!   receipt replay+commit (fingerprint needs the TS WorkContext
//!   `authority`/`iam` snapshot the gateway headers do not carry).
//! - [`RosterGuardPort`]: `workContextGuards + iamMutationGuards +
//!   clearWorkflowCommandAssertions` executed via
//!   `executeWithNativeEffects` (workflow native-write transport).
//! Until composition supplies both, these ports cannot be constructed
//! for production; the router must not be mounted with a direct
//! engine-only port (replay/commit/guards would be skipped).
//!
//! Not bound anywhere in Rust yet (fail-closed 503 below, never
//! skipped): the purchase-boundary prime/run pair
//! (`primePurchaseBoundary`/`runPurchaseBoundary`) and the company
//! purchase read locks of `withRosterPurchasedTransaction` in
//! non-disabled modes. See the lane report section (g).

use crate::adapters::leave_flow_guard::people_enforcement_mode;
use crate::domain::native_r3_roster::{
    RosterActor, forbidden, roster_purchase_purpose, scope_error, unavailable,
    validate_roster_command,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::{Arc, OnceLock};

#[allow(unused_imports)]
pub use crate::adapters::native_r3_roster::{
    RosterCommandPort, RosterFuture, RosterPurchasePort, RosterRead,
};

/// Retained `rosterPurchasedAccess` capability.
pub const ROSTER_CAPABILITY: &str = "people.workforce";

/// `PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY` (`native_lock_sql.rs`),
/// `?` renumbered to `$1..$8` (assignment, user, role, company, now,
/// now, branch, branch). `FOR SHARE` current-assignment lock.
pub const SQL_ROSTER_AUTHORITY_LOCK: &str = "SELECT id FROM assignments WHERE id=$1 AND user_id=$2 AND role=$3 AND company_id=$4 AND valid_from<=$5 AND valid_until>$6 AND revoked_at IS NULL AND ($7::text IS NULL OR branch_id IS NULL OR branch_id=$8) FOR SHARE";

/// `PP_TX_CONSTRAINTS_IMMEDIATE` (`native_lock_sql.rs`).
#[allow(dead_code)]
pub const SQL_ROSTER_CONSTRAINTS_IMMEDIATE: &str = "SET CONSTRAINTS ALL IMMEDIATE";

/// Branch lookup for the receipt-commit scope. The retained commit
/// scope re-reads the department through `department()` (TS
/// `application/people-roster.ts:478`); the engine already enforced
/// that scope on this transaction, so the commit only needs the
/// resolved branch for the same department row.
pub const SQL_ROSTER_DEPARTMENT_BRANCH: &str =
    "SELECT branch_id FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department' AND status='active'";

/// Receipt-commit scope (TS `nativePpCommit` scope argument).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterReceiptScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: String,
}

/// Retained `operation = roster.{action}` derivation (TS
/// `application/people-roster.ts:247`).
pub fn roster_operation(input: &Value) -> String {
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();
    format!("roster.{action}")
}

/// Retained `recordId = input.id ?? roster-{key}` derivation (TS
/// `application/people-roster.ts:248`); the engine recomputes the
/// same value and the commit uses the engine outcome.
pub fn roster_record_id(input: &Value, key: &str) -> String {
    match input.get("id").and_then(Value::as_str) {
        Some(id) if !id.is_empty() => id.to_owned(),
        _ => format!("roster-{key}"),
    }
}

/// Retained `rosterPurchasePurpose` mapped to the Commercial enum
/// (`settle-existing` only for `shift.cancel`/`request.decide`).
pub fn roster_capability_purpose(action: &str) -> CapabilityPurpose {
    match roster_purchase_purpose(action) {
        "settle-existing" => CapabilityPurpose::SettleExisting,
        _ => CapabilityPurpose::NewWork,
    }
}

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

fn catalogue() -> Result<&'static CommercialCatalogue, BusinessError> {
    static CATALOGUE: OnceLock<Result<CommercialCatalogue, String>> = OnceLock::new();
    CATALOGUE
        .get_or_init(|| current_package_catalogue().map_err(|error| error.code.to_owned()))
        .as_ref()
        .map_err(|_| {
            BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "PACKAGE_CATALOGUE_UNAVAILABLE",
                "The package catalogue is unavailable.",
            )
        })
}

fn company_id(actor: &RosterActor) -> Result<CompanyId, BusinessError> {
    CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())
}

/// Retained `requireCurrentRosterAuthority` lock half (TS
/// `roster-purchases.ts:25-30`): a missing current assignment is
/// 403 `ROSTER_ACCESS_CHANGED`. The guard-effects half is the
/// composition [`RosterGuardPort`], invoked by callers with the
/// retained keys (`roster-read:{uuid}` / `roster-purchase:{uuid}`).
pub async fn require_roster_authority_lock(
    connection: &mut PgConnection,
    actor: &RosterActor,
    now: i64,
) -> Result<(), BusinessError> {
    let assignment: Option<String> = sqlx::query_scalar(SQL_ROSTER_AUTHORITY_LOCK)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(actor.role.as_deref())
        .bind(&actor.company_id)
        .bind(now)
        .bind(now)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if assignment.is_none() {
        return Err(forbidden(
            "ROSTER_ACCESS_CHANGED",
            "Choose a current roster assignment.",
        ));
    }
    Ok(())
}

/// Future type for the composition-supplied receipt/guard ports.
pub type RosterPortFuture<'a, T> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Workflow receipt replay/commit (`replayCommand` + `nativePpCommit`
/// parity), composition-supplied. Runs on the caller's transaction
/// connection; the fingerprint/authority envelope is composition's
/// (it owns the workflow ledger route).
pub trait RosterReceiptPort: Send + Sync {
    fn replay<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RosterActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> RosterPortFuture<'a, Option<Value>>;

    fn commit<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RosterActor,
        key: &'a str,
        operation: &'a str,
        input: &'a Value,
        record_id: &'a str,
        version: i64,
        result: &'a Value,
        scope: &'a RosterReceiptScope,
    ) -> RosterPortFuture<'a, ()>;
}

/// Workflow guard-effects batch (`workContextGuards +
/// iamMutationGuards + clearWorkflowCommandAssertions` parity),
/// composition-supplied through the native workflow write transport.
pub trait RosterGuardPort: Send + Sync {
    fn authority_guards<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RosterActor,
        key: &str,
    ) -> RosterPortFuture<'a, ()>;
}

/// Production `rosterPurchasedAccess` port (TS
/// `adapters/roster-purchases.ts:32-39`): disabled returns `None`
/// (no `purchase` field, actions untouched); shadow/enforced check
/// `people.workforce` for `history`, require the current roster
/// assignment authority (lock + composition guard effects), then
/// return `{newWork, settleExisting, history, revision}` in that
/// key order. A gate error fails the GET before any roster row is
/// read, exactly as retained.
pub struct PgRosterPurchasePort {
    pool: DatabasePool,
    guards: Arc<dyn RosterGuardPort>,
}

impl PgRosterPurchasePort {
    pub fn new(pool: DatabasePool, guards: Arc<dyn RosterGuardPort>) -> Self {
        Self { pool, guards }
    }
}

impl RosterPurchasePort for PgRosterPurchasePort {
    fn purchased_access<'a>(
        &'a self,
        actor: &'a RosterActor,
    ) -> RosterFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let guards = self.guards.clone();
        let actor = actor.clone();
        Box::pin(async move {
            let mode = people_enforcement_mode()?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok(None);
            }
            let company = company_id(&actor)?;
            let catalogue = catalogue()?;
            let unit = PgUnitOfWork::new(pool);
            let result = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let guards = guards.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        let now = TimestampMillis::new(now_ms());
                        let mut reader =
                            PgCapabilityDecisionReader::new(company.clone(), &mut *connection, catalogue);
                        reader
                            .require(ROSTER_CAPABILITY, CapabilityPurpose::History, mode, now)
                            .await?;
                        require_roster_authority_lock(&mut *connection, &actor, now.get()).await?;
                        let key = format!("roster-read:{}", uuid::Uuid::new_v4());
                        guards
                            .authority_guards(&mut *connection, &actor, &key)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let access = PgCapabilityDecisionReader::new(
                            company_id(&actor).map_err(PgTransactionError::Business)?,
                            &mut *connection,
                            catalogue,
                        )
                        .access(ROSTER_CAPABILITY, mode, now)
                        .await?;
                        Ok(Some(json!({
                            "newWork": access.new_work,
                            "settleExisting": access.settle_existing,
                            "history": access.history,
                            "revision": access.revision,
                        })))
                    })
                })
                .await;
            match result {
                Ok(value) => Ok(value),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

/// Fail-closed error for the not-yet-bound purchase-boundary steps
/// (prime/run + company read locks) in non-disabled modes. TS would
/// run them inside `withRosterPurchasedTransaction`; no Rust
/// Commercial equivalent exists in this crate's graph yet, so the
/// command refuses before any roster row is written.
fn purchase_boundary_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "PEOPLE_PAYROLL_ROSTER_UNAVAILABLE",
        "The native People Payroll roster service is unavailable.",
    )
}

async fn department_branch(
    connection: &mut PgConnection,
    actor: &RosterActor,
    department_id: &str,
) -> Result<Option<String>, BusinessError> {
    sqlx::query_scalar(SQL_ROSTER_DEPARTMENT_BRANCH)
        .bind(department_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())
}

/// Production `rosterCommand` port (TS `adapters/people-roster.ts`
/// `transaction` port + `application/people-roster.ts`
/// `rosterCommand`/`applyCommand`): receipt replay, owner engine,
/// receipt commit — in that order, on one serializable unit of work
/// (`PgUnitOfWork` retries serialization failures, recomputing every
/// check, as retained). Disabled mode is the plain transaction.
/// Non-disabled modes run the capability check and then fail closed
/// at the unbound purchase-boundary step (see module docs); they
/// never skip it.
pub struct PgRosterCommandPort {
    pool: DatabasePool,
    receipts: Arc<dyn RosterReceiptPort>,
    guards: Arc<dyn RosterGuardPort>,
}

impl PgRosterCommandPort {
    pub fn new(
        pool: DatabasePool,
        receipts: Arc<dyn RosterReceiptPort>,
        guards: Arc<dyn RosterGuardPort>,
    ) -> Self {
        Self {
            pool,
            receipts,
            guards,
        }
    }
}

impl RosterCommandPort for PgRosterCommandPort {
    fn command<'a>(
        &'a self,
        actor: &'a RosterActor,
        body: &'a Value,
        key: &'a str,
    ) -> RosterFuture<'a, Value> {
        let pool = self.pool.clone();
        let receipts = self.receipts.clone();
        let guards = self.guards.clone();
        let actor = actor.clone();
        let body = body.clone();
        let key = key.to_owned();
        Box::pin(async move {
            validate_roster_command(&body)?;
            let operation = roster_operation(&body);
            let record_id = roster_record_id(&body, &key);
            let action = body
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let mode = people_enforcement_mode()?;
            let unit = PgUnitOfWork::new(pool);
            let result = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let body = body.clone();
                    let key = key.clone();
                    let operation = operation.clone();
                    let record_id = record_id.clone();
                    let action = action.clone();
                    let receipts = receipts.clone();
                    let guards = guards.clone();
                    Box::pin(async move {
                        if mode == PackageEnforcementMode::Disabled {
                            if let Some(prior) = receipts
                                .replay(&mut *connection, &actor, &key, &operation, &record_id, &body)
                                .await
                                .map_err(PgTransactionError::Business)?
                            {
                                return Ok(prior);
                            }
                            let outcome = crate::adapters::native_r3_roster::apply_roster_command_on(
                                &mut *connection, &actor, &body, &key,
                            )
                            .await
                            .map_err(PgTransactionError::Business)?;
                            let version = outcome
                                .result
                                .get("version")
                                .and_then(Value::as_i64)
                                .unwrap_or_default();
                            let branch_id =
                                department_branch(&mut *connection, &actor, &outcome.department_id)
                                    .await
                                    .map_err(PgTransactionError::Business)?;
                            if branch_id.is_none() && !outcome.department_id.is_empty() {
                                return Err(PgTransactionError::Business(scope_error()));
                            }
                            let scope = RosterReceiptScope {
                                company_id: actor.company_id.clone(),
                                branch_id,
                                department_id: outcome.department_id.clone(),
                            };
                            receipts
                                .commit(
                                    &mut *connection,
                                    &actor,
                                    &key,
                                    &operation,
                                    &body,
                                    &outcome.record_id,
                                    version,
                                    &outcome.result,
                                    &scope,
                                )
                                .await
                                .map_err(PgTransactionError::Business)?;
                            return Ok(outcome.result);
                        }
                        // Non-disabled parity order (TS
                        // `withRosterPurchasedTransaction`): receipt-prior
                        // lookup picks the capability purpose, then the
                        // capability check refuses an unpurchased company.
                        let prior = receipts
                            .replay(&mut *connection, &actor, &key, &operation, &record_id, &body)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let purpose = if prior.is_some() {
                            CapabilityPurpose::History
                        } else {
                            roster_capability_purpose(&action)
                        };
                        let now = TimestampMillis::new(now_ms());
                        PgCapabilityDecisionReader::new(
                            company_id(&actor).map_err(PgTransactionError::Business)?,
                            &mut *connection,
                            catalogue().map_err(PgTransactionError::Business)?,
                        )
                        .require(ROSTER_CAPABILITY, purpose, mode, now)
                        .await?;
                        // Prime/run purchase boundary + company purchase
                        // read locks: no Rust Commercial surface exists
                        // yet (see module docs). Fail closed here,
                        // after the capability refusal above and before
                        // any roster write — never skip the boundary.
                        let _ = &guards;
                        Err(PgTransactionError::Business(purchase_boundary_unavailable()))
                    })
                })
                .await;
            match result {
                Ok(value) => Ok(value),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn operation_and_record_id_match_retained_derivations() {
        let body = json!({"action": "week.publish", "id": "wk-1"});
        assert_eq!(roster_operation(&body), "roster.week.publish");
        assert_eq!(roster_record_id(&body, "key-1"), "wk-1");
        let body = json!({"action": "shift.save"});
        assert_eq!(roster_operation(&body), "roster.shift.save");
        assert_eq!(roster_record_id(&body, "key-1"), "roster-key-1");
    }

    #[test]
    fn capability_purpose_settles_only_cancel_and_decide() {
        assert_eq!(
            roster_capability_purpose("shift.cancel"),
            CapabilityPurpose::SettleExisting
        );
        assert_eq!(
            roster_capability_purpose("request.decide"),
            CapabilityPurpose::SettleExisting
        );
        assert_eq!(
            roster_capability_purpose("week.create"),
            CapabilityPurpose::NewWork
        );
        assert_eq!(
            roster_capability_purpose("request.create"),
            CapabilityPurpose::NewWork
        );
    }

    #[test]
    fn authority_lock_sql_binds_eight_in_retained_order() {
        for (index, needle) in [
            "id=$1",
            "user_id=$2",
            "role=$3",
            "company_id=$4",
            "valid_from<=$5",
            "valid_until>$6",
            "branch_id=$8",
            "FOR SHARE",
        ]
        .into_iter()
        .enumerate()
        {
            assert!(
                SQL_ROSTER_AUTHORITY_LOCK.contains(needle),
                "bind {index}: {needle}"
            );
        }
        assert!(!SQL_ROSTER_AUTHORITY_LOCK.contains('?'));
        assert_eq!(SQL_ROSTER_CONSTRAINTS_IMMEDIATE, "SET CONSTRAINTS ALL IMMEDIATE");
    }
}
