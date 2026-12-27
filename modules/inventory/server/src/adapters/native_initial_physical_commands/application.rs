//! Owner-local initial-physical stock-count command orchestration:
//! retained unit gates and posting-source guards first, then the
//! composition-bound commit / flow ports, on the caller's
//! connection.
//!
//! Rust port of the retained TypeScript command chains behind
//! `POST .../stock-counts/initial-physical/{id}/flow` and
//! `POST .../stock-counts/initial-physical/{id}/{action}`
//! (`adapters/initial-physical-stock-count.ts` +
//! `adapters/initial-physical-stock-count-source.ts`):
//!
//! - transition: scope/permission, marked authority, scoped source
//!   proof, replay probe, enforced purchase access for the resolved
//!   purpose, then — for a fresh `post` only — the posting-source
//!   guard against the captured proof; the commit itself (ledger
//!   replay/audit, Finance journal, business evidence) stays behind
//!   [`InitialCommandTransitionPort`]; completion re-reads the
//!   finance image (fresh `post`) and the source proof;
//! - flow assignment: the same unit gates with the retained
//!   `flowNewWork` purpose derivation and the Workflow
//!   access + assign port behind [`InitialCommandFlowPort`];
//! - seed chaining (pure, no connection): the reads seed capture
//!   `{input, seed}` is validated and merged into the generic-create
//!   body `{...input, seed}` ([`chain_seed_capture`]); composition
//!   forwards that body to the native generic create/seed command
//!   (the 201 receipt) and validates the receipt with
//!   [`require_seed_receipt`], exactly as the retained TS route
//!   chains `initialPhysicalStockSeed` into `nativeStockCountSave`.
//!
//! Binding contract (same shape as `native_initial_physical_reads`):
//! composition verifies the account proof and Holding scope,
//! projects [`InitialPhysicalActor`], binds the purchase facts,
//! marked authority, selection-source reader and the command/flow
//! ports, then calls these functions on its own connection. This
//! module never opens a transaction and fails closed with
//! `INVENTORY_INITIAL_PHYSICAL_COMMAND_UNAVAILABLE` while a port is
//! unbound. Census: table locks, queued session/IAM comparisons,
//! purchase-command boundaries, the unit's post-run authority and
//! purchase revalidation, and the deferred Finance effects stay
//! composition-side.

use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess, statement_sql,
};
use crate::adapters::marked_count_authority::{
    MarkedCountAuthorityPort, MarkedCountKind, package_required, permission_required,
    scope_required,
};
use crate::adapters::native_command_sql::RD_COUNT_SCOPED;
use crate::adapters::native_initial_physical_commands::domain::{
    CountActionInput, FlowAssignInput, finance_image_changed, posting_source_changed,
    scoped_count_unavailable, seed_proof_invalid, seed_receipt_unavailable,
    source_changed_before_completion, unavailable,
};
use crate::adapters::native_initial_physical_reads::application::InitialPhysicalSourcePort;
use crate::adapters::native_initial_physical_reads::domain::{
    InitialPhysicalActor, source_unavailable,
};
use crate::domain::service_initial_physical_count::CountAction;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Command commit unit bound by composition (command ledger
/// replay/audit, Finance posting journal, business evidence).
/// `replay_exists` is the retained `commandReplayExists` probe for
/// `(key, operation, user, company)`; the transition runs the
/// ledger unit and returns the public `{id, status, version}`
/// receipt (plus `journalId` when posted).
pub trait InitialCommandTransitionPort: Send + Sync {
    fn replay_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        operation: &'a str,
        count_id: &'a str,
        key: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
    fn transition<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        count_id: &'a str,
        action: CountAction,
        input: &'a CountActionInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError>;
}

/// Fail-closed transition port used while composition has bound no
/// command unit.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInitialCommandTransitionPort;

impl InitialCommandTransitionPort for UnavailableInitialCommandTransitionPort {
    fn replay_exists<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _a: &'a InitialPhysicalActor,
        _op: &'a str,
        _id: &'a str,
        _k: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
    fn transition<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _a: &'a InitialPhysicalActor,
        _id: &'a str,
        _action: CountAction,
        _i: &'a CountActionInput,
        _k: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Workflow flow access + assign bound by composition
/// (`requireFlowAccess` then `assignFlowPrimary` for `stock_count`).
/// `replay_exists` is the same retained receipt probe the unit
/// runs for `flow.assign` before resolving the purchase purpose.
pub trait InitialCommandFlowPort: Send + Sync {
    fn replay_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        count_id: &'a str,
        key: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
    fn assign_flow<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        count_id: &'a str,
        input: &'a FlowAssignInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError>;
}

/// Fail-closed flow port used while composition has bound no
/// Workflow flow machinery.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInitialCommandFlowPort;

impl InitialCommandFlowPort for UnavailableInitialCommandFlowPort {
    fn replay_exists<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _a: &'a InitialPhysicalActor,
        _id: &'a str,
        _k: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
    fn assign_flow<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _a: &'a InitialPhysicalActor,
        _id: &'a str,
        _i: &'a FlowAssignInput,
        _k: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Retained `permission` of the transition unit command.
pub fn action_permission(action: CountAction) -> &'static str {
    match action {
        CountAction::Approve | CountAction::Post | CountAction::Reject => "inventory.approve",
        CountAction::Submit | CountAction::Cancel => "inventory.prepare",
    }
}

/// Retained `purpose` of the transition unit command.
pub fn action_purpose(action: CountAction) -> &'static str {
    match action {
        CountAction::Submit => "new-work",
        _ => "settle-existing",
    }
}

/// Retained ledger operation of a transition (`inventory.count.{action}`).
pub fn action_operation(action: CountAction) -> String {
    let segment = match action {
        CountAction::Submit => "submit",
        CountAction::Approve => "approve",
        CountAction::Post => "post",
        CountAction::Reject => "reject",
        CountAction::Cancel => "cancel",
    };
    format!("inventory.count.{segment}")
}

/// Retained unit `flowNewWork` derivation for Flow assignment:
/// `saveDefault || stepKey === 'draft' || status in (draft, rejected)`.
pub fn flow_purpose(input: &FlowAssignInput, status: Option<&str>) -> &'static str {
    if input.save_default
        || input.step_key == "draft"
        || matches!(status, Some("draft" | "rejected"))
    {
        "new-work"
    } else {
        "settle-existing"
    }
}

/// Retained unit purpose resolution: a replayed command purchases
/// `history`, every other command its declared purpose.
pub fn resolved_purpose(replayed: bool, purpose: &'static str) -> &'static str {
    if replayed { "history" } else { purpose }
}

fn cell_text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(Value::Bool(flag)) => Some(flag.to_string()),
        _ => None,
    }
}

/// Retained `post` pre-commit guard: the current finance config at
/// the count date must still be the chart, inventory account,
/// variance account and currency captured in the source proof.
pub fn require_posting_source(
    proof_json: &str,
    config: Option<&Value>,
) -> Result<(), BusinessError> {
    let proof: Value = serde_json::from_str(proof_json).map_err(|_| unavailable())?;
    let config = config.ok_or_else(posting_source_changed)?;
    for (proof_key, config_keys) in [
        ("chartId", ["chart_id"]),
        ("inventoryAccountId", ["inventory_account_id"]),
        ("varianceAccountId", ["variance_account_id"]),
        ("currency", ["currency"]),
    ] {
        let expected = cell_text(proof.get(proof_key));
        let current = config_keys
            .iter()
            .find_map(|key| cell_text(config.get(*key)));
        if expected.is_none() || expected != current {
            return Err(posting_source_changed());
        }
    }
    Ok(())
}

/// Retained `post` final guard: the finance image at the count date
/// must be unchanged after the commit.
pub fn require_finance_image_unchanged(before: &str, after: &str) -> Result<(), BusinessError> {
    if before != after {
        return Err(finance_image_changed());
    }
    Ok(())
}

/// Retained unit-completion guard: the scoped source proof read
/// after the command must be the proof read before it.
pub fn require_proof_unchanged(before: &str, after: Option<&str>) -> Result<(), BusinessError> {
    if after != Some(before) {
        return Err(source_changed_before_completion());
    }
    Ok(())
}

fn seed_text<'a>(proof: &'a Value, key: &str) -> Result<&'a str, BusinessError> {
    proof
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(seed_proof_invalid)
}

/// Validate one reads seed capture `{input, seed}` for `key` and
/// merge it into the generic-create body `{...input, seed}` the
/// native create/seed command consumes. Identity bindings only
/// (proof kind, `count-{key}`, command id); full proof-field
/// validation stays with the create command's seed plan.
pub fn chain_seed_capture(
    kind: MarkedCountKind,
    captured: &Value,
    key: &str,
) -> Result<Value, BusinessError> {
    let object = captured.as_object().ok_or_else(seed_proof_invalid)?;
    let input = object
        .get("input")
        .and_then(Value::as_object)
        .ok_or_else(seed_proof_invalid)?;
    let seed = object
        .get("seed")
        .and_then(Value::as_object)
        .ok_or_else(seed_proof_invalid)?;
    if seed.get("kind").and_then(Value::as_str) != Some(kind.seed_kind()) {
        return Err(seed_proof_invalid());
    }
    let proof_value = seed.get("proof").ok_or_else(seed_proof_invalid)?;
    if proof_value.as_object().is_none() {
        return Err(seed_proof_invalid());
    }
    if seed_text(proof_value, "kind")? != kind.source_kind()
        || seed_text(proof_value, "countId")? != format!("count-{key}")
        || seed_text(proof_value, "countCommandId")? != key
    {
        return Err(seed_proof_invalid());
    }
    let mut body = input.clone();
    body.insert("seed".to_owned(), Value::Object(seed.clone()));
    Ok(Value::Object(body))
}

/// Validate the chained-create receipt exactly like the retained
/// TS forwarder: the draft id is `count-{key}`, status `draft`,
/// version a safe integer >= 1.
pub fn require_seed_receipt(data: &Value, key: &str) -> Result<(), BusinessError> {
    let expected_id = format!("count-{key}");
    let version_ok = data
        .get("version")
        .and_then(|value| {
            value.as_i64().filter(|version| *version >= 1).or_else(|| {
                value
                    .as_u64()
                    .and_then(|n| i64::try_from(n).ok())
                    .filter(|v| *v >= 1)
            })
        })
        .is_some();
    if data.as_object().is_none()
        || data.get("id").and_then(Value::as_str) != Some(expected_id.as_str())
        || data.get("status").and_then(Value::as_str) != Some("draft")
        || !version_ok
    {
        return Err(seed_receipt_unavailable());
    }
    Ok(())
}

fn flow_actor(actor: &InitialPhysicalActor) -> InventoryFlowActor {
    InventoryFlowActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_inventory_read: actor.has_inventory_read,
    }
}

fn row_text(row: &Value, key: &str) -> Result<String, BusinessError> {
    cell_text(row.get(key)).ok_or_else(scoped_count_unavailable)
}

/// Retained actor flags in TS order: department scope, then
/// `inventory.read`, then the command permission.
fn require_actor_flags(
    actor: &InitialPhysicalActor,
    permission: Option<&str>,
) -> Result<(), BusinessError> {
    if actor.department_id.is_some() {
        return Err(scope_required());
    }
    if !actor.has_inventory_read {
        return Err(permission_required());
    }
    let granted = match permission {
        Some("inventory.prepare") => actor.has_inventory_prepare,
        Some("inventory.approve") => actor.has_inventory_approve,
        _ => true,
    };
    if !granted {
        return Err(permission_required());
    }
    Ok(())
}

async fn proof_text(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    kind: MarkedCountKind,
    count_id: &str,
) -> TxResult<Option<String>> {
    let proof: Option<String> = sqlx::query_scalar::<_, String>(AssertSqlSafe(
        statement_sql(kind.proof_kind()).as_str(),
    ))
    .bind(count_id)
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .bind(actor.branch_id.as_deref())
    .fetch_optional(&mut *connection)
    .await?;
    Ok(proof)
}

async fn scoped_count(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
) -> TxResult<Value> {
    let sql = format!(
        "SELECT to_jsonb(__initial_scoped)::text FROM ({}) __initial_scoped",
        statement_sql(RD_COUNT_SCOPED)
    );
    let text: Option<String> = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.as_str()))
        .bind(count_id)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await?;
    let text = text.ok_or_else(|| PgTransactionError::Business(scoped_count_unavailable()))?;
    serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
}

/// Marked authority plus the scoped source proof every command
/// unit opens with. Returns the before-proof text.
async fn require_marked_proof(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    kind: MarkedCountKind,
    count_id: &str,
    now: TimestampMillis,
    authority: &dyn MarkedCountAuthorityPort,
) -> TxResult<String> {
    authority
        .require_marked_authority(
            connection,
            &flow_actor(actor),
            kind,
            now,
        )
        .await?;
    proof_text(connection, actor, kind, count_id)
        .await?
        .ok_or_else(|| PgTransactionError::Business(source_unavailable()))
}

/// Enforced purchase access for the one resolved purpose axis over
/// every initial capability (the retained `checkPurchasedCapability`
/// conjunction; any denial is `PACKAGE_REQUIRED`).
async fn require_purpose_access(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    kind: MarkedCountKind,
    purpose: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<()> {
    let capabilities = kind.capabilities();
    let accesses = facts
        .purchased_accesses(
            connection,
            &actor.company_id,
            capabilities,
            InventoryEnforcementMode::Enforced,
            now,
        )
        .await?;
    let denied = InventoryPurchasedAccess {
        new_work: false,
        settle_existing: false,
        history: false,
    };
    let pick = |capability: &str| accesses.get(capability).copied().unwrap_or(denied);
    let axis = |access: InventoryPurchasedAccess| match purpose {
        "new-work" => access.new_work,
        "history" => access.history,
        _ => access.settle_existing,
    };
    if capabilities
        .iter()
        .any(|capability| !axis(pick(capability)))
    {
        return Err(package_required().into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub struct TransitionCtx<'a> {
    pub kind: MarkedCountKind,
    pub key: &'a str,
    pub now: TimestampMillis,
    pub facts: &'a (dyn InventoryPurchaseAccessPort + 'a),
    pub authority: &'a (dyn MarkedCountAuthorityPort + 'a),
    pub sources: &'a (dyn InitialPhysicalSourcePort + 'a),
    pub transitions: &'a (dyn InitialCommandTransitionPort + 'a),
}

/// Run one retained record transition on the caller's connection:
/// unit gates, the fresh-`post` posting-source guard, the
/// composition-bound commit, then the finance-image and
/// source-proof completion guards.
pub async fn transition_initial_physical_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    action: CountAction,
    input: &CountActionInput,
    ctx: TransitionCtx<'_>,
) -> TxResult<Value> {
    let TransitionCtx {
        kind,
        key,
        now,
        facts,
        authority,
        sources,
        transitions,
    } = ctx;
    require_actor_flags(actor, Some(action_permission(action)))
        .map_err(PgTransactionError::Business)?;
    let before_proof =
        require_marked_proof(connection, actor, kind, count_id, now, authority).await?;
    let operation = action_operation(action);
    let replayed = transitions
        .replay_exists(connection, actor, &operation, count_id, key)
        .await?;
    require_purpose_access(
        connection,
        actor,
        kind,
        resolved_purpose(replayed, action_purpose(action)),
        now,
        facts,
    )
    .await?;
    let scoped = scoped_count(connection, actor, count_id).await?;
    let count_date = row_text(&scoped, "count_date").map_err(PgTransactionError::Business)?;
    let finance_image = if action == CountAction::Post && !replayed {
        let finance = sources
            .finance(connection, &actor.company_id, &count_date)
            .await?;
        require_posting_source(&before_proof, finance.config.as_ref())
            .map_err(PgTransactionError::Business)?;
        Some(finance.image)
    } else {
        None
    };
    let receipt = transitions
        .transition(connection, actor, count_id, action, input, key)
        .await?;
    if let Some(before_image) = &finance_image {
        let after = sources
            .finance(connection, &actor.company_id, &count_date)
            .await?;
        require_finance_image_unchanged(before_image, &after.image)
            .map_err(PgTransactionError::Business)?;
    }
    let after_proof = proof_text(connection, actor, kind, count_id).await?;
    require_proof_unchanged(&before_proof, after_proof.as_deref())
        .map_err(PgTransactionError::Business)?;
    Ok(receipt)
}

#[derive(Clone, Copy)]
pub struct AssignCtx<'a> {
    pub kind: MarkedCountKind,
    pub key: &'a str,
    pub now: TimestampMillis,
    pub facts: &'a (dyn InventoryPurchaseAccessPort + 'a),
    pub authority: &'a (dyn MarkedCountAuthorityPort + 'a),
    pub flows: &'a (dyn InitialCommandFlowPort + 'a),
}

/// Run one retained Flow assignment on the caller's connection:
/// unit gates with the `flowNewWork` purpose derivation, the
/// composition-bound Workflow assign, then the source-proof
/// completion guard.
pub async fn assign_initial_physical_flow_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    input: &FlowAssignInput,
    ctx: AssignCtx<'_>,
) -> TxResult<Value> {
    let AssignCtx {
        kind,
        key,
        now,
        facts,
        authority,
        flows,
    } = ctx;
    require_actor_flags(actor, None).map_err(PgTransactionError::Business)?;
    let before_proof =
        require_marked_proof(connection, actor, kind, count_id, now, authority).await?;
    let scoped = scoped_count(connection, actor, count_id).await?;
    let status = row_text(&scoped, "status").map_err(PgTransactionError::Business)?;
    let replayed = flows
        .replay_exists(connection, actor, count_id, key)
        .await?;
    require_purpose_access(
        connection,
        actor,
        kind,
        resolved_purpose(replayed, flow_purpose(input, Some(&status))),
        now,
        facts,
    )
    .await?;
    let assigned = flows
        .assign_flow(connection, actor, count_id, input, key)
        .await?;
    let after_proof = proof_text(connection, actor, kind, count_id).await?;
    require_proof_unchanged(&before_proof, after_proof.as_deref())
        .map_err(PgTransactionError::Business)?;
    Ok(assigned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> InitialPhysicalActor {
        InitialPhysicalActor {
            holding_id: "holding-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            role: "manager".into(),
            authority: None,
            queued_assignment_version: None,
            identity_version: None,
            role_revision: None,
            hr_appointment_version: None,
            has_inventory_read: true,
            has_inventory_prepare: true,
            has_inventory_approve: true,
            person_user_ids: Vec::new(),
        }
    }

    fn flow_input(step_key: &str, save_default: bool) -> FlowAssignInput {
        FlowAssignInput {
            step_key: step_key.into(),
            user_id: "user-2".into(),
            expected_version: 0,
            record_version: 2,
            reason: "hand to approver".into(),
            save_default,
        }
    }

    #[test]
    fn action_unit_mappings_follow_retained_ts() {
        let cases = [
            (
                CountAction::Submit,
                "inventory.prepare",
                "new-work",
                "inventory.count.submit",
            ),
            (
                CountAction::Approve,
                "inventory.approve",
                "settle-existing",
                "inventory.count.approve",
            ),
            (
                CountAction::Post,
                "inventory.approve",
                "settle-existing",
                "inventory.count.post",
            ),
            (
                CountAction::Reject,
                "inventory.approve",
                "settle-existing",
                "inventory.count.reject",
            ),
            (
                CountAction::Cancel,
                "inventory.prepare",
                "settle-existing",
                "inventory.count.cancel",
            ),
        ];
        for (action, permission, purpose, operation) in cases {
            assert_eq!(action_permission(action), permission, "{action:?}");
            assert_eq!(action_purpose(action), purpose, "{action:?}");
            assert_eq!(action_operation(action), operation, "{action:?}");
        }
    }

    #[test]
    fn flow_purpose_and_replay_resolution_follow_retained_unit() {
        assert_eq!(
            flow_purpose(&flow_input("approve", true), Some("submitted")),
            "new-work"
        );
        assert_eq!(
            flow_purpose(&flow_input("draft", false), Some("submitted")),
            "new-work"
        );
        assert_eq!(
            flow_purpose(&flow_input("approve", false), Some("draft")),
            "new-work"
        );
        assert_eq!(
            flow_purpose(&flow_input("approve", false), Some("rejected")),
            "new-work"
        );
        assert_eq!(
            flow_purpose(&flow_input("approve", false), Some("submitted")),
            "settle-existing"
        );
        assert_eq!(
            flow_purpose(&flow_input("approve", false), None),
            "settle-existing"
        );
        assert_eq!(resolved_purpose(true, "new-work"), "history");
        assert_eq!(resolved_purpose(true, "settle-existing"), "history");
        assert_eq!(resolved_purpose(false, "new-work"), "new-work");
    }

    #[test]
    fn actor_flags_run_scope_then_read_then_permission() {
        let mut department = actor();
        department.department_id = Some("department-1".into());
        department.has_inventory_read = false;
        let error =
            require_actor_flags(&department, Some("inventory.approve")).expect_err("denied");
        assert_eq!(error.code, "INVENTORY_SCOPE_REQUIRED");

        let mut no_read = actor();
        no_read.has_inventory_read = false;
        no_read.has_inventory_approve = false;
        let error = require_actor_flags(&no_read, Some("inventory.approve")).expect_err("denied");
        assert_eq!(error.code, "PERMISSION_REQUIRED");

        let mut no_approve = actor();
        no_approve.has_inventory_approve = false;
        let error =
            require_actor_flags(&no_approve, Some("inventory.approve")).expect_err("denied");
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert!(require_actor_flags(&no_approve, Some("inventory.prepare")).is_ok());
        assert!(require_actor_flags(&no_approve, None).is_ok());
        assert!(require_actor_flags(&actor(), Some("inventory.prepare")).is_ok());
    }

    fn proof_json() -> String {
        serde_json::json!({
            "kind": "initial-physical-stock-count",
            "chartId": "chart-1", "inventoryAccountId": "inv-1",
            "varianceAccountId": "var-1", "currency": "THB",
        })
        .to_string()
    }

    fn config_json() -> Value {
        serde_json::json!({
            "chart_id": "chart-1", "inventory_account_id": "inv-1",
            "variance_account_id": "var-1", "currency": "THB",
        })
    }

    #[test]
    fn posting_guard_binds_config_to_captured_proof() {
        assert!(require_posting_source(&proof_json(), Some(&config_json())).is_ok());
        for key in [
            "chart_id",
            "inventory_account_id",
            "variance_account_id",
            "currency",
        ] {
            let mut config = config_json();
            config[key] = serde_json::json!("changed");
            let error = require_posting_source(&proof_json(), Some(&config)).expect_err("denied");
            assert_eq!(error.code, "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED", "{key}");
            assert_eq!(
                error.message,
                "Posting must retain the original captured Count chart, inventory, variance and currency."
            );
        }
        let error = require_posting_source(&proof_json(), None).expect_err("denied");
        assert_eq!(error.code, "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED");

        let mut numeric = config_json();
        numeric["chart_id"] = serde_json::json!(1);
        let mut proof = serde_json::from_str::<Value>(&proof_json()).unwrap();
        proof["chartId"] = serde_json::json!(1);
        assert!(require_posting_source(&proof.to_string(), Some(&numeric)).is_ok());

        let error = require_posting_source("not json", Some(&config_json())).expect_err("denied");
        assert_eq!(error.code, "INVENTORY_INITIAL_PHYSICAL_COMMAND_UNAVAILABLE");
    }

    #[test]
    fn completion_guards_compare_exact_retained_text() {
        assert!(require_finance_image_unchanged("img", "img").is_ok());
        let error = require_finance_image_unchanged("img", "other").expect_err("denied");
        assert_eq!(error.code, "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED");
        assert_eq!(
            error.message,
            "The original Count posting references changed."
        );

        assert!(require_proof_unchanged("proof", Some("proof")).is_ok());
        for after in [Some("changed"), None] {
            let error = require_proof_unchanged("proof", after).expect_err("denied");
            assert_eq!(error.code, "INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED");
            assert_eq!(
                error.message,
                "The original Count source changed before completion."
            );
        }
    }

    fn captured(key: &str) -> Value {
        serde_json::json!({
            "input": {
                "warehouseId": "warehouse-1", "countDate": "2026-09-06",
                "reason": "Opening physical count",
                "lines": [{"productId": "product-1", "countedQuantity": "12.500"}],
            },
            "seed": {
                "kind": "initial",
                "proof": {
                    "kind": "initial-physical-stock-count",
                    "countId": format!("count-{key}"),
                    "companyId": "company-1", "warehouseId": "warehouse-1",
                    "branchId": "branch-1", "productId": "product-1",
                    "countCommandId": key, "goodsSetupCommandId": "setup-1",
                    "goodsSetupRequestHash": "hash-1", "chartId": "chart-1",
                    "inventoryAccountId": "inv-1", "varianceAccountId": "var-1",
                    "currency": "THB",
                },
            },
        })
    }

    #[test]
    fn seed_chain_merges_validated_capture_into_create_body() {
        let body = chain_seed_capture(MarkedCountKind::Initial, &captured("command-1"), "command-1").unwrap();
        assert_eq!(body["warehouseId"], "warehouse-1");
        assert_eq!(body["lines"][0]["productId"], "product-1");
        assert_eq!(body["seed"]["kind"], "initial");
        assert_eq!(body["seed"]["proof"]["countId"], "count-command-1");
        assert_eq!(body["seed"]["proof"]["countCommandId"], "command-1");

        let wrong_key =
            chain_seed_capture(MarkedCountKind::Initial, &captured("command-1"), "command-2").expect_err("denied");
        assert_eq!(wrong_key.code, "COUNT_SEED_PROOF_INVALID");

        let mut wrong_kind = captured("command-1");
        wrong_kind["seed"]["kind"] = serde_json::json!("manufacturing");
        assert_eq!(
            chain_seed_capture(MarkedCountKind::Initial, &wrong_kind, "command-1")
                .expect_err("denied")
                .code,
            "COUNT_SEED_PROOF_INVALID"
        );

        let mut wrong_proof_kind = captured("command-1");
        wrong_proof_kind["seed"]["proof"]["kind"] = serde_json::json!("other");
        assert_eq!(
            chain_seed_capture(MarkedCountKind::Initial, &wrong_proof_kind, "command-1")
                .expect_err("denied")
                .code,
            "COUNT_SEED_PROOF_INVALID"
        );

        let mut no_input = captured("command-1");
        no_input["input"] = serde_json::json!("text");
        assert_eq!(
            chain_seed_capture(MarkedCountKind::Initial, &no_input, "command-1")
                .expect_err("denied")
                .code,
            "COUNT_SEED_PROOF_INVALID"
        );
        assert_eq!(
            chain_seed_capture(MarkedCountKind::Initial, &serde_json::json!(["x"]), "command-1")
                .expect_err("denied")
                .code,
            "COUNT_SEED_PROOF_INVALID"
        );
    }

    #[test]
    fn seed_chain_pos_capture_merges_and_rejects_sales_pair() {
        let mut pos = captured("command-1");
        pos["seed"]["kind"] = serde_json::json!("pos");
        pos["seed"]["proof"]["kind"] =
            serde_json::json!("pos-initial-physical-stock-count");
        let body = chain_seed_capture(MarkedCountKind::Pos, &pos, "command-1").unwrap();
        assert_eq!(body["seed"]["kind"], "pos");
        assert_eq!(
            body["seed"]["proof"]["kind"],
            "pos-initial-physical-stock-count"
        );
        assert_eq!(
            chain_seed_capture(MarkedCountKind::Pos, &captured("command-1"), "command-1")
                .expect_err("denied")
                .code,
            "COUNT_SEED_PROOF_INVALID"
        );
        assert_eq!(
            chain_seed_capture(MarkedCountKind::Initial, &pos, "command-1")
                .expect_err("denied")
                .code,
            "COUNT_SEED_PROOF_INVALID"
        );
    }

    #[test]
    fn manufacturing_seed_requires_matching_source_and_caller() {
        let mut seed = captured("command-1");
        let kind = MarkedCountKind::Manufacturing;
        seed["seed"]["kind"] = serde_json::json!("manufacturing");
        assert!(chain_seed_capture(kind, &seed, "command-1").is_err());
        seed["seed"]["proof"]["kind"] =
            serde_json::json!("manufacturing-initial-physical-stock-count");
        let body = chain_seed_capture(kind, &seed, "command-1").unwrap();
        assert_eq!(body["seed"], seed["seed"]);
        for other in [MarkedCountKind::Initial, MarkedCountKind::Pos, MarkedCountKind::Service] {
            assert!(chain_seed_capture(other, &seed, "command-1").is_err());
        }
    }

    #[test]
    fn seed_receipt_requires_the_chained_draft() {
        let ok = serde_json::json!({"id": "count-command-1", "status": "draft", "version": 1});
        assert!(require_seed_receipt(&ok, "command-1").is_ok());
        for bad in [
            serde_json::json!({"id": "count-other", "status": "draft", "version": 1}),
            serde_json::json!({"id": "count-command-1", "status": "submitted", "version": 1}),
            serde_json::json!({"id": "count-command-1", "status": "draft", "version": 0}),
            serde_json::json!({"id": "count-command-1", "status": "draft", "version": "1"}),
            serde_json::json!({"id": "count-command-1", "status": "draft"}),
            serde_json::json!(["not", "an", "object"]),
        ] {
            let error = require_seed_receipt(&bad, "command-1").expect_err("denied");
            assert_eq!(
                error.code, "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID",
                "{bad}"
            );
        }
    }

    #[test]
    fn unavailable_ports_satisfy_their_traits() {
        fn transition_port<T: InitialCommandTransitionPort>() {}
        fn flow_port<T: InitialCommandFlowPort>() {}
        transition_port::<UnavailableInitialCommandTransitionPort>();
        flow_port::<UnavailableInitialCommandFlowPort>();
    }
}
