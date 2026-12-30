use crate::domain::native_r3_roster::{RosterActor, roster_purchase_purpose};
use erpx_commercial_server::public::purchases::CapabilityPurpose;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;
use std::{future::Future, pin::Pin};

pub type RosterFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Roster data read: scoped departments, the selected week's shifts/
/// assignments, templates, requests, history, plus the manager-only
/// staff/coverage enrichment and the selected-week conflicts. The
/// `department_id` argument is the explicit query department only; the
/// reader applies the retained selection (explicit must be scoped in,
/// else staff department, else first scoped department). A missing
/// `week_start` defaults to the current Bangkok Monday.
pub trait RosterRead: Send + Sync {
    fn data<'a>(
        &'a self,
        actor: &'a RosterActor,
        department_id: Option<&'a str>,
        week_start: Option<&'a str>,
        self_person_id: Option<&'a str>,
    ) -> RosterFuture<'a, Value>;
}

/// Retained `rosterPurchasedAccess` gate for the GET (`people-roster.ts`
/// adapter wraps `rosterData`): composition checks the `people.workforce`
/// capability for `history` purpose and the current roster assignment
/// authority, then returns `{newWork, settleExisting, history, revision}`.
/// `None` is the enforcement-disabled result (no `purchase` field). An
/// error fails the GET before any roster row is read, exactly as the
/// retained adapter did. When `settleExisting` is false the router clears
/// every request `permittedActions`, as the retained adapter did.
pub trait RosterPurchasePort: Send + Sync {
    fn purchased_access<'a>(&'a self, actor: &'a RosterActor) -> RosterFuture<'a, Option<Value>>;
}

/// The retained `rosterCommand` entry: composition supplies it through
/// this port. The owner-local engine (`command::apply_roster_command_on`)
/// runs the retained `applyCommand` body on the caller's serializable
/// connection; the composition wrapper owns the purchase-cast
/// transaction, receipt replay and receipt commit around it. This
/// slice supplies no production `RosterCommandPort` implementation:
/// mounting the router without the wrapper would skip replay/commit.
pub trait RosterCommandPort: Send + Sync {
    fn command<'a>(
        &'a self,
        actor: &'a RosterActor,
        body: &'a Value,
        key: &'a str,
    ) -> RosterFuture<'a, Value>;
}

/// Retained `rosterPurchasedAccess` capability.
pub const ROSTER_CAPABILITY: &str = "people.workforce";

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
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let has_id = matches!(
        action,
        "template.save" | "week.publish" | "shift.save" | "shift.cancel" | "request.decide"
    );
    if has_id {
        if let Some(id) = input.get("id").and_then(Value::as_str) {
            if !id.is_empty() {
                return id.to_owned();
            }
        }
    }
    format!("roster-{key}")
}

/// Retained `rosterPurchasePurpose` mapped to the Commercial enum
/// (`settle-existing` only for `shift.cancel`/`request.decide`).
pub fn roster_capability_purpose(action: &str) -> CapabilityPurpose {
    match roster_purchase_purpose(action) {
        "settle-existing" => CapabilityPurpose::SettleExisting,
        _ => CapabilityPurpose::NewWork,
    }
}

/// Future type for the composition-supplied receipt/guard ports.
pub type RosterPortFuture<'a, T> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct RosterCommitRequest<'a> {
    pub actor: &'a RosterActor,
    pub key: &'a str,
    pub operation: &'a str,
    pub input: &'a Value,
    pub record_id: &'a str,
    pub version: i64,
    pub result: &'a Value,
    pub scope: &'a RosterReceiptScope,
}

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
        request: RosterCommitRequest<'a>,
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
        key: &'a str,
    ) -> RosterPortFuture<'a, ()>;
}
