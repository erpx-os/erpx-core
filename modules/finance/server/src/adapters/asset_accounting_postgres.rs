//! Postgres `AssetAccountingPorts` for the Finance asset accounting unit.
//!
//! The composition owner builds one instance per command (or per request)
//! from the Holding `PgPool`; [`PgAssetAccountingPorts::transaction`] opens
//! the serializable owner unit here, and every port below runs on that same
//! connection. Nested `transaction` calls (the disposal flows open one
//! inside the backend's unit) run directly via a task-local, mirroring the
//! TS `providedOwned` branch. Commits reuse the admitted `collab_asset_*`
//! owner-write plans from `finance-assets.ts` through
//! [`PgFinanceOwnerWriteRepository`], so DML, the `command_receipts`
//! idempotency ledger, audit and outbox share the caller's unit;
//! [`PgAssetAccountingPorts::replay`] reads that same ledger back.
//!
//! Cross-owner preparation fails closed until composition injects the real
//! port: Identity authorization (`require`), journal planning
//! (`prepare_journal`, which must also persist the journal through
//! `PgJournalStore` on the unit connection), Money snapshots
//! (`prepare_money`), reviewed book-policy disposals
//! (`prepare_policy_disposal`) and the Workflow reviewed-decision effect
//! (`commit_activate`/`commit_disposal`). The session authority and the
//! posting-setup (configuration) prerequisite are likewise traits with
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, PgPool, Row, Transaction};

use super::asset_accounting_backend::unavailable;
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use crate::application::assets_accounting::{
    AssetAccountIds, AssetAccountingActor, AssetAccountingPorts, AssetPermission, AssetPortFuture,
    AssetWork, CommitActivate, CommitCancel, CommitCreate, CommitDepreciation, CommitDisposal,
    CommitEdit, CommitPrepareDisposal, DepreciationHistoryRow, DisposalAction,
    JournalPreparationInput, MoneySnapshotInput, PolicyDisposalStatus, PreparedJournal,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::domain::assets_accounting::{
    Asset, AssetAccount, AssetDisposalInput, AssetPolicyDisposal, AssetPolicyDisposalInput,
    Disposal, DisposalAccount, changed,
};

tokio::task_local! {
    static INSIDE_ASSET_UNIT: ();
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

/// TS `finance_guard_asset_version` binds id, company, version AND status;
/// the row lock alone is not the guard.
pub(crate) fn asset_guard_matches(current: Option<&(i64, String)>, asset: &Asset) -> bool {
    matches!(current, Some((version, status)) if *version == asset.version && *status == asset.status)
}

/// TS `finance_guard_asset_disposal_draft` binds id, company, the literal
/// `status='draft'`, and version.
pub(crate) fn disposal_guard_matches(current: Option<&(i64, String)>, disposal: &Disposal) -> bool {
    matches!(current, Some((version, status)) if *version == disposal.version && status == "draft")
}

/// TS `commitDepreciation` re-asserts `finance_guard_asset_policy_absent`
/// then `finance_guard_asset_draft_disposal_absent` in the commit batch,
/// after the asset guard. Same codes the application raises pre-commit.
pub(crate) fn depreciation_guard_error(
    policy_exists: bool,
    draft_disposal_exists: bool,
) -> Option<BusinessError> {
    if policy_exists {
        return Some(BusinessError::new(
            FailureKind::Conflict,
            "ASSET_POLICY_OWNER_REQUIRED",
            "Prepare and independently approve depreciation through the asset's reviewed book policies.",
        ));
    }
    if draft_disposal_exists {
        return Some(BusinessError::new(
            FailureKind::Conflict,
            "ASSET_DISPOSAL_PENDING",
            "Decide the prepared disposal before changing depreciation.",
        ));
    }
    None
}

/// Receipt fingerprint: sha256 of `{key,operation,recordId,input}` JSON,
/// identical to the in-memory ports and to the `request_hash` written by
/// the owner-write receipt ledger.
pub(crate) fn preflight_hash(key: &str, operation: &str, record_id: &str, input: &Value) -> String {
    let payload = json!({
        "key": key,
        "operation": operation,
        "recordId": record_id,
        "input": input,
    })
    .to_string();
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Pure replay decision over a stored receipt row.
pub(crate) fn replay_decision(
    stored_hash: Option<String>,
    stored_result: Option<Value>,
    expected_hash: &str,
    stored_company: Option<String>,
    company_id: &str,
) -> Result<Option<Value>, BusinessError> {
    match (stored_hash, stored_result) {
        (None, _) => Ok(None),
        (Some(hash), Some(result))
            if hash == expected_hash
                && !company_id.is_empty()
                && stored_company.as_deref() == Some(company_id) =>
        {
            Ok(Some(result))
        }
        _ => Err(conflict()),
    }
}

struct EventValues<'a> {
    key: &'a str,
    asset_id: &'a str,
    company_id: &'a str,
    event_type: &'a str,
    asset_version: i64,
    payload: Value,
    user_id: &'a str,
    now: i64,
}

fn event_values(values: EventValues) -> Vec<Value> {
    let EventValues {
        key,
        asset_id,
        company_id,
        event_type,
        asset_version,
        payload,
        user_id,
        now,
    } = values;
    vec![
        json!(format!("asset-event-{key}")),
        json!(asset_id),
        json!(company_id),
        json!(event_type),
        json!(asset_version),
        json!(key),
        json!(payload.to_string()),
        json!(user_id),
        json!(now),
    ]
}

fn input_json<T: serde::Serialize>(input: &T) -> Value {
    serde_json::to_value(input).unwrap_or(Value::Null)
}

/// `collab_asset_create` positional values (24), mirroring `finance-assets.ts`.
pub(crate) fn create_plan(facts: &CommitCreate) -> Vec<Value> {
    let mut values = vec![
        json!(facts.id),
        json!(facts.actor.company_id),
        json!(facts.input.asset_number),
        json!(facts.input.name),
        json!(facts.input.account_id),
        json!(facts.input.depreciation_account_id),
        json!(facts.input.depreciation_expense_account_id),
        json!(facts.input.currency),
        json!(facts.cost_minor),
        json!(facts.residual_minor),
        json!(facts.input.useful_life_months),
        json!(facts.input.in_service_date),
        json!(facts.actor.user_id),
        json!(facts.now),
        json!(facts.now),
    ];
    values.extend(event_values(EventValues {
        key: &facts.key,
        asset_id: &facts.id,
        company_id: &facts.actor.company_id,
        event_type: "created",
        asset_version: 1,
        payload: input_json(&facts.input),
        user_id: &facts.actor.user_id,
        now: facts.now,
    }));
    values
}

/// `collab_asset_edit` positional values (22).
pub(crate) fn edit_plan(facts: &CommitEdit) -> Vec<Value> {
    let input = facts.input.asset_input();
    let mut values = vec![
        json!(input.asset_number),
        json!(input.name),
        json!(input.account_id),
        json!(input.depreciation_account_id),
        json!(input.depreciation_expense_account_id),
        json!(input.currency),
        json!(facts.cost_minor),
        json!(facts.residual_minor),
        json!(input.useful_life_months),
        json!(input.in_service_date),
        json!(facts.next),
        json!(facts.now),
        json!(facts.id),
    ];
    values.extend(event_values(EventValues {
        key: &facts.key,
        asset_id: &facts.id,
        company_id: &facts.actor.company_id,
        event_type: "edited",
        asset_version: facts.next,
        payload: input_json(&facts.input),
        user_id: &facts.actor.user_id,
        now: facts.now,
    }));
    values
}

/// `collab_asset_cancel` positional values (12).
pub(crate) fn cancel_plan(facts: &CommitCancel) -> Vec<Value> {
    let version = facts
        .result
        .get("version")
        .and_then(Value::as_i64)
        .unwrap_or(facts.asset.version + 1);
    let mut values = vec![json!(version), json!(facts.now), json!(facts.id)];
    values.extend(event_values(EventValues {
        key: &facts.key,
        asset_id: &facts.id,
        company_id: &facts.actor.company_id,
        event_type: "cancelled",
        asset_version: version,
        payload: input_json(&facts.input),
        user_id: &facts.actor.user_id,
        now: facts.now,
    }));
    values
}

/// `collab_asset_activate` positional values (14).
pub(crate) fn activate_plan(facts: &CommitActivate) -> Vec<Value> {
    let mut payload = input_json(&facts.input);
    if let Some(object) = payload.as_object_mut() {
        object.insert("journalId".to_owned(), json!(facts.journal_id));
    }
    let mut values = vec![
        json!(facts.journal_id),
        json!(facts.actor.user_id),
        json!(facts.next),
        json!(facts.now),
        json!(facts.id),
    ];
    values.extend(event_values(EventValues {
        key: &facts.key,
        asset_id: &facts.id,
        company_id: &facts.actor.company_id,
        event_type: "activated",
        asset_version: facts.next,
        payload,
        user_id: &facts.actor.user_id,
        now: facts.now,
    }));
    values
}

/// `collab_asset_depreciate` positional values (25).
pub(crate) fn depreciation_plan(facts: &CommitDepreciation) -> Vec<Value> {
    let mut payload = input_json(&facts.input);
    if let Some(object) = payload.as_object_mut() {
        object.insert("amountMinor".to_owned(), json!(facts.amount_minor));
        object.insert("journalId".to_owned(), json!(facts.journal_id));
    }
    let company = facts.actor.company_id.clone();
    let mut values = vec![
        json!(format!("asset-depreciation-{}", facts.key)),
        json!(facts.id),
        json!(company),
        json!(facts.input.entry_date[..7].to_owned()),
        json!(facts.index + 1),
        json!(facts.input.period_id),
        json!(facts.input.entry_date),
        json!(facts.amount_minor),
        json!(facts.journal_id),
        json!(facts.next),
        json!(facts.key),
        json!(facts.now),
        json!(facts.target_minor),
        json!(facts.next),
        json!(facts.now),
        json!(facts.id),
    ];
    values.extend(event_values(EventValues {
        key: &facts.key,
        asset_id: &facts.id,
        company_id: &facts.actor.company_id,
        event_type: "depreciated",
        asset_version: facts.next,
        payload,
        user_id: &facts.actor.user_id,
        now: facts.now,
    }));
    values
}

/// `collab_asset_disposal_prepare` positional values (24).
pub(crate) fn disposal_prepare_plan(facts: &CommitPrepareDisposal) -> Vec<Value> {
    let mut payload = input_json(&facts.input);
    if let Some(object) = payload.as_object_mut() {
        object.insert("disposalId".to_owned(), json!(facts.disposal_id));
    }
    let mut values = vec![
        json!(facts.disposal_id),
        json!(facts.id),
        json!(facts.actor.company_id),
        json!(facts.asset.version),
        json!(facts.input.period_id),
        json!(facts.input.entry_date),
        json!(facts.proceeds_minor),
        json!(facts.input.proceeds_account_id),
        json!(facts.input.gain_account_id),
        json!(facts.input.loss_account_id),
        json!(facts.input.evidence_ref),
        json!(facts.actor.user_id),
        json!(facts.now),
        json!(facts.now),
        json!(facts.policy.hash),
    ];
    values.extend(event_values(EventValues {
        key: &facts.key,
        asset_id: &facts.id,
        company_id: &facts.actor.company_id,
        event_type: "disposal_prepared",
        asset_version: facts.asset.version,
        payload,
        user_id: &facts.actor.user_id,
        now: facts.now,
    }));
    values
}

pub(crate) fn disposal_decide_plan(facts: &CommitDisposal) -> Vec<Value> {
    let status = if facts.action == DisposalAction::Post {
        "posted"
    } else {
        "cancelled"
    };
    let version = facts
        .result
        .get("version")
        .and_then(Value::as_i64)
        .unwrap_or(facts.disposal.version + 1);
    let asset_version = facts
        .result
        .get("assetVersion")
        .and_then(Value::as_i64)
        .unwrap_or(facts.asset.version + i64::from(status == "posted"));
    let mut payload = input_json(&facts.input);
    if let Some(object) = payload.as_object_mut() {
        object.insert("disposalId".to_owned(), json!(facts.id));
        object.insert("journalId".to_owned(), json!(facts.journal_id));
        object.insert(
            "secondaryJournalIds".to_owned(),
            json!(facts.secondary_journal_ids),
        );
    }
    let mut values = vec![
        json!(facts.now),
        json!(facts.asset.id),
        json!(status),
        json!(facts.journal_id),
        json!(facts.actor.user_id),
        json!(version),
        json!(facts.now),
        json!(facts.id),
    ];
    values.extend(event_values(EventValues {
        key: &facts.key,
        asset_id: &facts.asset.id,
        company_id: &facts.actor.company_id,
        event_type: if facts.action == DisposalAction::Post {
            "disposed"
        } else {
            "disposal_cancelled"
        },
        asset_version,
        payload,
        user_id: &facts.actor.user_id,
        now: facts.now,
    }));
    values
}

/// Identity authorization for `require`. Cross-owner: composition injects
/// the Identity-backed port. The default (no port injected) fails closed.
pub trait AssetAuthorizationPort: Send + Sync {
    fn require(
        &self,
        actor: &AssetAccountingActor,
        permission: AssetPermission,
    ) -> Result<AssetAccountingActor, BusinessError>;
}

/// Journal planning + persistence on the unit connection. Cross-owner:
/// composition binds the Finance journal planner (`PgJournalStore`).
pub trait AssetJournalPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AssetAccountingActor,
        input: &'a JournalPreparationInput,
        key: &'a str,
    ) -> AssetPortFuture<'a, PreparedJournal>;
}

/// Money snapshot preparation + persistence on the unit connection.
pub trait AssetMoneyPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AssetAccountingActor,
        input: &'a MoneySnapshotInput,
    ) -> AssetPortFuture<'a, ()>;
}

/// Reviewed book-policy disposal preparation on the unit connection.
pub trait AssetPolicyDisposalPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
        input: &'a AssetPolicyDisposalInput,
        key: &'a str,
        status: PolicyDisposalStatus,
    ) -> AssetPortFuture<'a, AssetPolicyDisposal>;
}

pub struct AssetDecisionRecord<'a> {
    pub decision_id: &'a str,
    pub key: &'a str,
    pub record_id: &'a str,
    pub action: &'a str,
    pub reviewed_version: i64,
    pub decision_hash: &'a str,
    pub now: i64,
}

/// Workflow reviewed-decision effect (`appendReviewedDecision` in TS).
pub trait AssetDecisionPort: Send + Sync {
    fn record<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AssetAccountingActor,
        record: AssetDecisionRecord<'a>,
    ) -> AssetPortFuture<'a, ()>;
}

/// Optional cross-owner ports. Every `None` fails its operation closed.
#[derive(Default)]
pub struct PgAssetAccountingPortsOptions {
    pub authorization: Option<Arc<dyn AssetAuthorizationPort>>,
    pub journal: Option<Arc<dyn AssetJournalPort>>,
    pub money: Option<Arc<dyn AssetMoneyPort>>,
    pub policy: Option<Arc<dyn AssetPolicyDisposalPort>>,
    pub decision: Option<Arc<dyn AssetDecisionPort>>,
    /// Fixed clock for tests; wall-clock milliseconds otherwise.
    pub fixed_now: Option<i64>,
}

/// Postgres ports over one Holding pool. One instance serves one command
/// unit at a time (the unit gate serializes outer transactions);
/// composition should still build a fresh instance per command.
pub struct PgAssetAccountingPorts {
    pool: Option<PgPool>,
    options: PgAssetAccountingPortsOptions,
    slot: Arc<tokio::sync::Mutex<Option<Transaction<'static, sqlx::Postgres>>>>,
    gate: Arc<tokio::sync::Mutex<()>>,
}

impl PgAssetAccountingPorts {
    #[allow(dead_code)] // composition entry point, wired by the lead
    pub fn new(pool: PgPool, options: PgAssetAccountingPortsOptions) -> Self {
        Self {
            pool: Some(pool),
            options,
            slot: Arc::new(tokio::sync::Mutex::new(None)),
            gate: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// No pool and no cross-owner ports: every operation fails closed.
    pub fn fail_closed() -> Self {
        Self {
            pool: None,
            options: PgAssetAccountingPortsOptions::default(),
            slot: Arc::new(tokio::sync::Mutex::new(None)),
            gate: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    async fn connection_ready_on(connection: &mut PgConnection) -> Result<(), BusinessError> {
        if !connection.is_in_transaction() {
            return Err(unavailable());
        }
        let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        if isolation != "serializable" {
            return Err(unavailable());
        }
        Ok(())
    }

    async fn connection_ready(&self) -> Result<(), BusinessError> {
        let mut slot = self.slot.lock().await;
        let Some(connection) = slot.as_mut() else {
            return Err(unavailable());
        };
        Self::connection_ready_on(&mut **connection).await
    }

    /// Row guard realized on the unit connection (the TS `assetGuards`
    /// lock + `finance_guard_asset_version`): the row is locked
    /// `FOR UPDATE` and its version AND status must still equal the
    /// prepared fact.
    async fn guard_asset(
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        asset: &Asset,
    ) -> Result<(), BusinessError> {
        let current: Option<(i64, String)> = sqlx::query_as(
            "SELECT version,status FROM finance_assets WHERE id=$1 AND company_id=$2 FOR UPDATE",
        )
        .bind(&asset.id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        if asset_guard_matches(current.as_ref(), asset) {
            Ok(())
        } else {
            Err(changed())
        }
    }

    async fn guard_disposal(
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        disposal: &Disposal,
    ) -> Result<(), BusinessError> {
        let current: Option<(i64, String)> = sqlx::query_as(
            "SELECT version,status FROM finance_asset_disposals WHERE id=$1 AND company_id=$2 FOR UPDATE",
        )
        .bind(&disposal.id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        if disposal_guard_matches(current.as_ref(), disposal) {
            Ok(())
        } else {
            Err(changed())
        }
    }

    /// Run one admitted `collab_asset_*` plan plus its receipt envelope on
    /// the slot connection. This locks the slot briefly per commit.
    #[allow(clippy::too_many_arguments)]
    async fn execute_plan_on(
        &self,
        connection: &mut PgConnection,
        kind: &'static str,
        values: Vec<Value>,
        key: &str,
        now: i64,
        actor: &AssetAccountingActor,
        operation: &str,
        record_id: &str,
        input: &Value,
        result: Value,
    ) -> Result<Value, BusinessError> {
        let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
        let mut repository = PgFinanceOwnerWriteRepository::new(&mut *connection, company);
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(preflight_hash(key, operation, record_id, input));
        envelope.result = Some(result.clone());
        envelope.authority = Some(json!({
            "companyId": actor.company_id,
            "userId": actor.user_id,
        }));
        execute_command(kind, values, key, now, &mut repository).await?;
        Ok(result)
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_plan(
        &self,
        kind: &'static str,
        values: Vec<Value>,
        key: &str,
        now: i64,
        actor: &AssetAccountingActor,
        operation: &str,
        record_id: &str,
        input: &Value,
        result: Value,
    ) -> Result<Value, BusinessError> {
        let mut slot = self.slot.lock().await;
        let Some(connection) = slot.as_mut() else {
            return Err(unavailable());
        };
        self.execute_plan_on(&mut **connection, kind, values, key, now, actor, operation, record_id, input, result).await
    }

    async fn record_decision_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        record: AssetDecisionRecord<'_>,
    ) -> Result<(), BusinessError> {
        let Some(port) = &self.options.decision else {
            return Err(unavailable());
        };
        port.record(&mut *connection, actor, record).await
    }

    async fn record_decision(
        &self,
        actor: &AssetAccountingActor,
        record: AssetDecisionRecord<'_>,
    ) -> Result<(), BusinessError> {
        let Some(port) = &self.options.decision else {
            return Err(unavailable());
        };
        let mut slot = self.slot.lock().await;
        let Some(connection) = slot.as_mut() else {
            return Err(unavailable());
        };
        self.record_decision_on(&mut **connection, actor, record).await
    }
    async fn replay_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &Value,
    ) -> Result<Option<Value>, BusinessError> {
        let expected = preflight_hash(key, operation, record_id, input);
        let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT request_hash, result_json::text, authority_json FROM command_receipts \
             WHERE command_id=$1 AND operation=$2 AND record_id=$3",
        )
        .bind(key)
        .bind(operation)
        .bind(record_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        match row {
            None => Ok(None),
            Some((hash, result, authority)) => {
                let stored_company = authority
                    .as_deref()
                    .and_then(|value| serde_json::from_str::<Value>(value).ok())
                    .and_then(|value| {
                        value
                            .get("companyId")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    });
                let result = result
                    .map(|value| {
                        serde_json::from_str::<Value>(&value).map_err(|_| unavailable())
                    })
                    .transpose()?;
                replay_decision(
                    Some(hash),
                    result,
                    &expected,
                    stored_company,
                    &actor.company_id,
                )
            }
        }
    }

    async fn asset_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        id: &str,
    ) -> Result<Option<Asset>, BusinessError> {
        let row: Option<Value> = sqlx::query_scalar(
            "SELECT to_jsonb(a) FROM finance_assets a WHERE id=$1 AND company_id=$2",
        )
        .bind(id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        row.map(|value| serde_json::from_value(value).map_err(|_| unavailable()))
            .transpose()
    }

    async fn account_rows_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        ids: &AssetAccountIds,
    ) -> Result<Vec<AssetAccount>, BusinessError> {
        let rows = sqlx::query(
            "SELECT id,chart_id,category FROM finance_accounts \
             WHERE company_id=$1 AND status='active' AND id IN ($2,$3,$4)",
        )
        .bind(&actor.company_id)
        .bind(&ids.cost)
        .bind(&ids.accumulated)
        .bind(&ids.expense)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(AssetAccount {
                    id: row.try_get("id").map_err(|_| unavailable())?,
                    chart_id: row.try_get("chart_id").map_err(|_| unavailable())?,
                    category: row.try_get("category").map_err(|_| unavailable())?,
                })
            })
            .collect::<Result<Vec<_>, BusinessError>>()
    }

    async fn secondary_chart_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        chart_id: &str,
    ) -> Result<bool, BusinessError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_book_rules \
             WHERE company_id=$1 AND secondary_chart_id=$2 AND status='approved')",
        )
        .bind(&actor.company_id)
        .bind(chart_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())
    }

    async fn reviewed_policy_on(
        &self,
        connection: &mut PgConnection,
        asset_id: &str,
    ) -> Result<bool, BusinessError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_asset_policy_editions \
             WHERE asset_id=$1 AND status IN ('active','superseded'))",
        )
        .bind(asset_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())
    }
    async fn pending_disposal_on(
        &self,
        connection: &mut PgConnection,
        asset_id: &str,
    ) -> Result<bool, BusinessError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_asset_disposals \
             WHERE asset_id=$1 AND status='draft')",
        )
        .bind(asset_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())
    }

    async fn depreciation_history_on(
        &self,
        connection: &mut PgConnection,
        asset_id: &str,
    ) -> Result<Vec<DepreciationHistoryRow>, BusinessError> {
        let rows = sqlx::query(
            "SELECT ordinal,amount_minor FROM finance_asset_depreciations \
             WHERE asset_id=$1 ORDER BY ordinal",
        )
        .bind(asset_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(DepreciationHistoryRow {
                    ordinal: row.try_get("ordinal").map_err(|_| unavailable())?,
                    amount_minor: row.try_get("amount_minor").map_err(|_| unavailable())?,
                })
            })
            .collect::<Result<Vec<_>, BusinessError>>()
    }

    async fn latest_depreciation_on(
        &self,
        connection: &mut PgConnection,
        asset_id: &str,
    ) -> Result<Option<String>, BusinessError> {
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT MAX(entry_date)::text FROM finance_asset_depreciations WHERE asset_id=$1",
        )
        .bind(asset_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())
    }

    async fn disposal_accounts_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        chart_id: &str,
        input: &AssetDisposalInput,
    ) -> Result<Vec<DisposalAccount>, BusinessError> {
        let rows = sqlx::query(
            "SELECT id,category FROM finance_accounts \
             WHERE company_id=$1 AND chart_id=$2 AND status='active' AND id IN ($3,$4,$5)",
        )
        .bind(&actor.company_id)
        .bind(chart_id)
        .bind(&input.proceeds_account_id)
        .bind(&input.gain_account_id)
        .bind(&input.loss_account_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(DisposalAccount {
                    id: row.try_get("id").map_err(|_| unavailable())?,
                    category: row.try_get("category").map_err(|_| unavailable())?,
                })
            })
            .collect::<Result<Vec<_>, BusinessError>>()
    }

    async fn disposal_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        id: &str,
    ) -> Result<Option<Disposal>, BusinessError> {
        let row: Option<Value> = sqlx::query_scalar(
            "SELECT to_jsonb(d) FROM finance_asset_disposals d WHERE id=$1 AND company_id=$2",
        )
        .bind(id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        row.map(|value| serde_json::from_value(value).map_err(|_| unavailable()))
            .transpose()
    }
    async fn retained_policy_hash_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        disposal_id: &str,
    ) -> Result<Option<String>, BusinessError> {
        let row: Option<Option<String>> = sqlx::query_scalar(
            "SELECT policy_source_hash FROM finance_asset_disposals \
             WHERE id=$1 AND company_id=$2",
        )
        .bind(disposal_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        Ok(row.flatten())
    }

    async fn prepare_policy_disposal_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        asset_id: &str,
        input: &AssetPolicyDisposalInput,
        key: &str,
        status: PolicyDisposalStatus,
    ) -> Result<AssetPolicyDisposal, BusinessError> {
        let Some(port) = &self.options.policy else {
            return Err(unavailable());
        };
        port.prepare(&mut *connection, actor, asset_id, input, key, status)
            .await
    }

    async fn prepare_journal_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        input: &JournalPreparationInput,
        key: &str,
    ) -> Result<PreparedJournal, BusinessError> {
        let Some(port) = &self.options.journal else {
            return Err(unavailable());
        };
        port.prepare(&mut *connection, actor, input, key).await
    }

    async fn prepare_money_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        input: &MoneySnapshotInput,
    ) -> Result<(), BusinessError> {
        let Some(port) = &self.options.money else {
            return Err(unavailable());
        };
        port.prepare(&mut *connection, actor, input).await
    }

    async fn prepare_decision_on(
        &self,
        connection: &mut PgConnection,
        actor: &AssetAccountingActor,
        disposal_id: &str,
        asset: &Asset,
        disposal: &Disposal,
    ) -> Result<(), BusinessError> {
        Self::guard_asset(&mut *connection, actor, asset).await?;
        Self::guard_disposal(&mut *connection, actor, disposal).await?;
        if disposal.id != disposal_id {
            return Err(changed());
        }
        Ok(())
    }
    async fn commit_create_on(
        &self,
        connection: &mut PgConnection,
        facts: CommitCreate,
    ) -> Result<Value, BusinessError> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM finance_assets WHERE id=$1)")
                .bind(&facts.id)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
        if exists {
            return Err(changed());
        }
        let input = input_json(&facts.input);
        self.execute_plan_on(
            &mut *connection,
            "collab_asset_create",
            create_plan(&facts),
            &facts.key,
            facts.now,
            &facts.actor,
            "finance.asset.create",
            &facts.id.clone(),
            &input,
            facts.result,
        )
        .await
    }

    async fn commit_edit_on(
        &self,
        connection: &mut PgConnection,
        facts: CommitEdit,
    ) -> Result<Value, BusinessError> {
        Self::guard_asset(&mut *connection, &facts.actor, &facts.asset).await?;
        let input = input_json(&facts.input);
        self.execute_plan_on(
            &mut *connection,
            "collab_asset_edit",
            edit_plan(&facts),
            &facts.key,
            facts.now,
            &facts.actor,
            "finance.asset.edit",
            &facts.id.clone(),
            &input,
            facts.result,
        )
        .await
    }

    async fn commit_cancel_on(
        &self,
        connection: &mut PgConnection,
        facts: CommitCancel,
    ) -> Result<Value, BusinessError> {
        Self::guard_asset(&mut *connection, &facts.actor, &facts.asset).await?;
        let input = input_json(&facts.input);
        self.execute_plan_on(
            &mut *connection,
            "collab_asset_cancel",
            cancel_plan(&facts),
            &facts.key,
            facts.now,
            &facts.actor,
            "finance.asset.cancel",
            &facts.id.clone(),
            &input,
            facts.result,
        )
        .await
    }

    async fn commit_activate_on(
        &self,
        connection: &mut PgConnection,
        facts: CommitActivate,
    ) -> Result<Value, BusinessError> {
        if self.options.decision.is_none() {
            return Err(unavailable());
        }
        Self::guard_asset(&mut *connection, &facts.actor, &facts.asset).await?;
        let input = input_json(&facts.input);
        let result = self
            .execute_plan_on(
                &mut *connection,
                "collab_asset_activate",
                activate_plan(&facts),
                &facts.key,
                facts.now,
                &facts.actor,
                "finance.asset.activate",
                &facts.id.clone(),
                &input,
                facts.result,
            )
            .await?;
        self.record_decision_on(
            &mut *connection,
            &facts.actor,
            AssetDecisionRecord {
                decision_id: &facts.decision_id,
                key: &facts.key,
                record_id: &facts.id,
                action: "activate",
                reviewed_version: facts.asset.version,
                decision_hash: &facts.decision_hash,
                now: facts.now,
            },
        )
        .await?;
        Ok(result)
    }
    async fn commit_depreciation_on(
        &self,
        connection: &mut PgConnection,
        facts: CommitDepreciation,
    ) -> Result<Value, BusinessError> {
        Self::guard_asset(&mut *connection, &facts.actor, &facts.asset).await?;
        let policy_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_asset_policy_editions \
             WHERE asset_id=$1 AND status IN ('active','superseded'))",
        )
        .bind(&facts.id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        let draft_disposal_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_asset_disposals \
             WHERE asset_id=$1 AND status='draft')",
        )
        .bind(&facts.id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        if let Some(error) = depreciation_guard_error(policy_exists, draft_disposal_exists) {
            return Err(error);
        }
        let input = input_json(&facts.input);
        self.execute_plan_on(
            &mut *connection,
            "collab_asset_depreciate",
            depreciation_plan(&facts),
            &facts.key,
            facts.now,
            &facts.actor,
            "finance.asset.depreciate",
            &facts.id.clone(),
            &input,
            facts.result,
        )
        .await
    }

    async fn commit_prepare_disposal_on(
        &self,
        connection: &mut PgConnection,
        facts: CommitPrepareDisposal,
    ) -> Result<Value, BusinessError> {
        Self::guard_asset(&mut *connection, &facts.actor, &facts.asset).await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_asset_disposals WHERE id=$1)",
        )
        .bind(&facts.disposal_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        if exists {
            return Err(changed());
        }
        let input = input_json(&facts.input);
        self.execute_plan_on(
            &mut *connection,
            "collab_asset_disposal_prepare",
            disposal_prepare_plan(&facts),
            &facts.key,
            facts.now,
            &facts.actor,
            "finance.asset.disposal.prepare",
            &facts.disposal_id.clone(),
            &input,
            facts.result,
        )
        .await
    }

    async fn commit_disposal_on(
        &self,
        connection: &mut PgConnection,
        facts: CommitDisposal,
    ) -> Result<Value, BusinessError> {
        if self.options.decision.is_none() {
            return Err(unavailable());
        }
        Self::guard_asset(&mut *connection, &facts.actor, &facts.asset).await?;
        Self::guard_disposal(&mut *connection, &facts.actor, &facts.disposal).await?;
        let input = input_json(&facts.input);
        let result = self
            .execute_plan_on(
                &mut *connection,
                "collab_asset_disposal_decide",
                disposal_decide_plan(&facts),
                &facts.key,
                facts.now,
                &facts.actor,
                facts.operation,
                &facts.id.clone(),
                &input,
                facts.result,
            )
            .await?;
        self.record_decision_on(
            &mut *connection,
            &facts.actor,
            AssetDecisionRecord {
                decision_id: &facts.decision_id,
                key: &facts.key,
                record_id: &facts.id,
                action: facts.action.as_str(),
                reviewed_version: facts.disposal.version,
                decision_hash: &facts.decision_hash,
                now: facts.now,
            },
        )
        .await?;
        Ok(result)
    }
}

impl AssetAccountingPorts for PgAssetAccountingPorts {
    fn require(
        &self,
        actor: &AssetAccountingActor,
        permission: AssetPermission,
    ) -> Result<AssetAccountingActor, BusinessError> {
        match &self.options.authorization {
            Some(port) => port.require(actor, permission),
            None => Err(unavailable()),
        }
    }

    fn ready<'a>(&'a self, _actor: &'a AssetAccountingActor) -> AssetPortFuture<'a, ()> {
        Box::pin(async move { self.connection_ready().await })
    }

    fn transaction<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        work: AssetWork<'a>,
    ) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            if INSIDE_ASSET_UNIT.try_with(|_| ()).is_ok() {
                return work().await;
            }
            let Some(pool) = &self.pool else {
                return Err(unavailable());
            };
            let _gate = self.gate.lock().await;
            let transaction = pool
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .map_err(|_| unavailable())?;
            {
                let mut slot = self.slot.lock().await;
                *slot = Some(transaction);
            }
            let outcome = INSIDE_ASSET_UNIT.scope((), work()).await;
            let mut slot = self.slot.lock().await;
            if let Some(transaction) = slot.take() {
                match &outcome {
                    Ok(_) => {
                        transaction.commit().await.map_err(|_| unavailable())?;
                    }
                    Err(_) => {
                        let _ = transaction.rollback().await;
                    }
                }
            }
            outcome
        })
    }

    fn now(&self) -> i64 {
        match self.options.fixed_now {
            Some(now) => now,
            None => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
        }
    }

    fn new_id(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    fn replay<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> AssetPortFuture<'a, Option<Value>> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.replay_on(&mut **connection, actor, key, operation, record_id, input).await
        })
    }

    fn asset<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        id: &'a str,
    ) -> AssetPortFuture<'a, Option<Asset>> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.asset_on(&mut **connection, actor, id).await
        })
    }

    fn account_rows<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        ids: &'a AssetAccountIds,
    ) -> AssetPortFuture<'a, Vec<AssetAccount>> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.account_rows_on(&mut **connection, actor, ids).await
        })
    }

    fn secondary_chart<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        chart_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.secondary_chart_on(&mut **connection, actor, chart_id).await
        })
    }

    fn reviewed_policy<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.reviewed_policy_on(&mut **connection, asset_id).await
        })
    }

    fn pending_disposal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.pending_disposal_on(&mut **connection, asset_id).await
        })
    }

    fn depreciation_history<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, Vec<DepreciationHistoryRow>> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.depreciation_history_on(&mut **connection, asset_id).await
        })
    }

    fn latest_depreciation<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.latest_depreciation_on(&mut **connection, asset_id).await
        })
    }

    fn disposal_accounts<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        chart_id: &'a str,
        input: &'a AssetDisposalInput,
    ) -> AssetPortFuture<'a, Vec<DisposalAccount>> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.disposal_accounts_on(&mut **connection, actor, chart_id, input).await
        })
    }

    fn disposal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        id: &'a str,
    ) -> AssetPortFuture<'a, Option<Disposal>> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.disposal_on(&mut **connection, actor, id).await
        })
    }

    fn retained_policy_hash<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        disposal_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.retained_policy_hash_on(&mut **connection, actor, disposal_id).await
        })
    }

    fn prepare_policy_disposal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
        input: &'a AssetPolicyDisposalInput,
        key: &'a str,
        status: PolicyDisposalStatus,
    ) -> AssetPortFuture<'a, AssetPolicyDisposal> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.prepare_policy_disposal_on(&mut **connection, actor, asset_id, input, key, status).await
        })
    }

    fn prepare_journal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        input: &'a JournalPreparationInput,
        key: &'a str,
    ) -> AssetPortFuture<'a, PreparedJournal> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.prepare_journal_on(&mut **connection, actor, input, key).await
        })
    }

    fn prepare_money<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        input: &'a MoneySnapshotInput,
    ) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.prepare_money_on(&mut **connection, actor, input).await
        })
    }

    fn prepare_decision<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        disposal_id: &'a str,
        _key: &'a str,
        asset: &'a Asset,
        disposal: &'a Disposal,
    ) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.prepare_decision_on(&mut **connection, actor, disposal_id, asset, disposal).await
        })
    }

    fn commit_create<'a>(&'a self, facts: CommitCreate) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.commit_create_on(&mut **connection, facts).await
        })
    }

    fn commit_edit<'a>(&'a self, facts: CommitEdit) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.commit_edit_on(&mut **connection, facts).await
        })
    }

    fn commit_cancel<'a>(&'a self, facts: CommitCancel) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.commit_cancel_on(&mut **connection, facts).await
        })
    }

    fn commit_activate<'a>(&'a self, facts: CommitActivate) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.commit_activate_on(&mut **connection, facts).await
        })
    }

    fn commit_depreciation<'a>(&'a self, facts: CommitDepreciation) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.commit_depreciation_on(&mut **connection, facts).await
        })
    }

    fn commit_prepare_disposal<'a>(
        &'a self,
        facts: CommitPrepareDisposal,
    ) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.commit_prepare_disposal_on(&mut **connection, facts).await
        })
    }

    fn commit_disposal<'a>(&'a self, facts: CommitDisposal) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut slot = self.slot.lock().await;
            let Some(connection) = slot.as_mut() else {
                return Err(unavailable());
            };
            self.commit_disposal_on(&mut **connection, facts).await
        })
    }
}

pub struct ScopedAssetAccountingPorts<'c> {
    inner: &'c PgAssetAccountingPorts,
    connection: tokio::sync::Mutex<&'c mut PgConnection>,
}

impl<'c> ScopedAssetAccountingPorts<'c> {
    pub fn new(inner: &'c PgAssetAccountingPorts, connection: &'c mut PgConnection) -> Self {
        Self {
            inner,
            connection: tokio::sync::Mutex::new(connection),
        }
    }
}

impl AssetAccountingPorts for ScopedAssetAccountingPorts<'_> {
    fn require(
        &self,
        actor: &AssetAccountingActor,
        permission: AssetPermission,
    ) -> Result<AssetAccountingActor, BusinessError> {
        self.inner.require(actor, permission)
    }

    fn ready<'a>(&'a self, _actor: &'a AssetAccountingActor) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            PgAssetAccountingPorts::connection_ready_on(&mut **guarded).await
        })
    }

    fn transaction<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        work: AssetWork<'a>,
    ) -> AssetPortFuture<'a, Value> {
        Box::pin(async move { work().await })
    }

    fn now(&self) -> i64 {
        self.inner.now()
    }

    fn new_id(&self) -> String {
        self.inner.new_id()
    }

    fn replay<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> AssetPortFuture<'a, Option<Value>> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .replay_on(&mut **guarded, actor, key, operation, record_id, input)
                .await
        })
    }

    fn asset<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        id: &'a str,
    ) -> AssetPortFuture<'a, Option<Asset>> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.asset_on(&mut **guarded, actor, id).await
        })
    }

    fn account_rows<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        ids: &'a AssetAccountIds,
    ) -> AssetPortFuture<'a, Vec<AssetAccount>> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.account_rows_on(&mut **guarded, actor, ids).await
        })
    }

    fn secondary_chart<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        chart_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .secondary_chart_on(&mut **guarded, actor, chart_id)
                .await
        })
    }

    fn reviewed_policy<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .reviewed_policy_on(&mut **guarded, asset_id)
                .await
        })
    }

    fn pending_disposal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .pending_disposal_on(&mut **guarded, asset_id)
                .await
        })
    }

    fn depreciation_history<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, Vec<DepreciationHistoryRow>> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .depreciation_history_on(&mut **guarded, asset_id)
                .await
        })
    }

    fn latest_depreciation<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .latest_depreciation_on(&mut **guarded, asset_id)
                .await
        })
    }

    fn disposal_accounts<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        chart_id: &'a str,
        input: &'a AssetDisposalInput,
    ) -> AssetPortFuture<'a, Vec<DisposalAccount>> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .disposal_accounts_on(&mut **guarded, actor, chart_id, input)
                .await
        })
    }

    fn disposal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        id: &'a str,
    ) -> AssetPortFuture<'a, Option<Disposal>> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.disposal_on(&mut **guarded, actor, id).await
        })
    }

    fn retained_policy_hash<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        disposal_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .retained_policy_hash_on(&mut **guarded, actor, disposal_id)
                .await
        })
    }

    fn prepare_policy_disposal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
        input: &'a AssetPolicyDisposalInput,
        key: &'a str,
        status: PolicyDisposalStatus,
    ) -> AssetPortFuture<'a, AssetPolicyDisposal> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .prepare_policy_disposal_on(&mut **guarded, actor, asset_id, input, key, status)
                .await
        })
    }

    fn prepare_journal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        input: &'a JournalPreparationInput,
        key: &'a str,
    ) -> AssetPortFuture<'a, PreparedJournal> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .prepare_journal_on(&mut **guarded, actor, input, key)
                .await
        })
    }

    fn prepare_money<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        input: &'a MoneySnapshotInput,
    ) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .prepare_money_on(&mut **guarded, actor, input)
                .await
        })
    }

    fn prepare_decision<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        disposal_id: &'a str,
        _key: &'a str,
        asset: &'a Asset,
        disposal: &'a Disposal,
    ) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .prepare_decision_on(&mut **guarded, actor, disposal_id, asset, disposal)
                .await
        })
    }

    fn commit_create<'a>(&'a self, facts: CommitCreate) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.commit_create_on(&mut **guarded, facts).await
        })
    }

    fn commit_edit<'a>(&'a self, facts: CommitEdit) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.commit_edit_on(&mut **guarded, facts).await
        })
    }

    fn commit_cancel<'a>(&'a self, facts: CommitCancel) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.commit_cancel_on(&mut **guarded, facts).await
        })
    }

    fn commit_activate<'a>(&'a self, facts: CommitActivate) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.commit_activate_on(&mut **guarded, facts).await
        })
    }

    fn commit_depreciation<'a>(
        &'a self,
        facts: CommitDepreciation,
    ) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.commit_depreciation_on(&mut **guarded, facts).await
        })
    }

    fn commit_prepare_disposal<'a>(
        &'a self,
        facts: CommitPrepareDisposal,
    ) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner
                .commit_prepare_disposal_on(&mut **guarded, facts)
                .await
        })
    }

    fn commit_disposal<'a>(&'a self, facts: CommitDisposal) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut guarded = self.connection.lock().await;
            self.inner.commit_disposal_on(&mut **guarded, facts).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::asset_accounting_backend::{
        UnavailableAssetAccountingAuthority, UnavailableAssetPostingPrerequisites,
    };
    use super::*;
    use crate::application::assets_accounting::{
        AssetAccountingAuthorityPort, AssetPostingPrerequisitePort,
    };
    use crate::domain::assets_accounting::{
        AssetActivationInput, AssetDecisionInput, AssetDepreciationInput, AssetDisposalInput,
        AssetEditInput, AssetInput,
    };
    use crate::domain::assets_posting_setup::AssetPostingSetupRequest;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::collections::BTreeMap;

    fn actor() -> AssetAccountingActor {
        AssetAccountingActor::new("user-1", "company-1")
    }

    fn asset_input() -> AssetInput {
        AssetInput {
            asset_number: "A-1".to_owned(),
            name: "Press".to_owned(),
            account_id: "acc-cost".to_owned(),
            depreciation_account_id: Some("acc-dep".to_owned()),
            depreciation_expense_account_id: Some("acc-exp".to_owned()),
            currency: "THB".to_owned(),
            cost: "1000.00".to_owned(),
            residual: "0".to_owned(),
            useful_life_months: 12,
            in_service_date: "2026-01-01".to_owned(),
        }
    }

    fn asset() -> Asset {
        Asset {
            id: "asset-1".to_owned(),
            company_id: "company-1".to_owned(),
            asset_number: "A-1".to_owned(),
            name: "Press".to_owned(),
            account_id: "acc-cost".to_owned(),
            depreciation_account_id: Some("acc-dep".to_owned()),
            depreciation_expense_account_id: Some("acc-exp".to_owned()),
            currency: "THB".to_owned(),
            cost_minor: 100000,
            residual_minor: 0,
            useful_life_months: 12,
            in_service_date: "2026-01-01".to_owned(),
            accumulated_depreciation_minor: 0,
            activation_journal_id: None,
            status: "draft".to_owned(),
            created_by: "user-1".to_owned(),
            version: 1,
        }
    }

    #[test]
    fn create_plan_matches_collab_asset_create_layout() {
        let facts = CommitCreate {
            actor: actor(),
            input: asset_input(),
            key: "k1".to_owned(),
            id: "asset-k1".to_owned(),
            cost_minor: 100000,
            residual_minor: 0,
            now: 42,
            result: json!({"id": "asset-k1"}),
        };
        let plan = create_plan(&facts);
        assert_eq!(plan.len(), 24);
        assert_eq!(plan[0], json!("asset-k1"));
        assert_eq!(plan[8], json!(100000));
        assert_eq!(plan[12], json!("user-1"));
        assert_eq!(plan[15], json!("asset-event-k1"));
        assert_eq!(plan[18], json!("created"));
        assert_eq!(plan[20], json!("k1"));
    }

    #[test]
    fn edit_cancel_activate_plans_match_layouts() {
        let edit = CommitEdit {
            actor: actor(),
            input: AssetEditInput {
                asset_number: "A-2".to_owned(),
                name: "Press".to_owned(),
                account_id: "acc-cost".to_owned(),
                depreciation_account_id: None,
                depreciation_expense_account_id: None,
                currency: "THB".to_owned(),
                cost: "2000.00".to_owned(),
                residual: "0".to_owned(),
                useful_life_months: 24,
                in_service_date: "2026-02-01".to_owned(),
                expected_version: 1,
                reason: "fix".to_owned(),
            },
            key: "k2".to_owned(),
            id: "asset-1".to_owned(),
            asset: asset(),
            cost_minor: 200000,
            residual_minor: 0,
            next: 2,
            now: 43,
            result: json!({"version": 2}),
        };
        let plan = edit_plan(&edit);
        assert_eq!(plan.len(), 22);
        assert_eq!(plan[0], json!("A-2"));
        assert_eq!(plan[10], json!(2));
        assert_eq!(plan[16], json!("edited"));

        let cancel = CommitCancel {
            actor: actor(),
            input: AssetDecisionInput {
                expected_version: 1,
                reason: "no".to_owned(),
            },
            key: "k3".to_owned(),
            id: "asset-1".to_owned(),
            asset: asset(),
            now: 44,
            result: json!({"version": 2}),
        };
        let plan = cancel_plan(&cancel);
        assert_eq!(plan.len(), 12);
        assert_eq!(plan[0], json!(2));
        assert_eq!(plan[6], json!("cancelled"));

        let activate = CommitActivate {
            actor: actor(),
            input: AssetActivationInput {
                expected_version: 1,
                period_id: "p1".to_owned(),
                entry_date: "2026-01-01".to_owned(),
                offset_account_id: "acc-off".to_owned(),
                evidence_ref: "ev".to_owned(),
                dimensions: None,
            },
            key: "k4".to_owned(),
            id: "asset-1".to_owned(),
            asset: asset(),
            next: 2,
            now: 45,
            result: json!({"version": 2}),
            journal_id: "j1".to_owned(),
            decision_id: "d1".to_owned(),
            decision_hash: "h".to_owned(),
        };
        let plan = activate_plan(&activate);
        assert_eq!(plan.len(), 14);
        assert_eq!(plan[0], json!("j1"));
        assert_eq!(plan[8], json!("activated"));
        let payload: Value = serde_json::from_str(plan[11].as_str().unwrap()).unwrap();
        assert_eq!(payload["journalId"], json!("j1"));
    }

    #[test]
    fn depreciation_and_disposal_plans_match_layouts() {
        let depreciation = CommitDepreciation {
            actor: actor(),
            input: AssetDepreciationInput {
                expected_version: 2,
                period_id: "p1".to_owned(),
                entry_date: "2026-01-15".to_owned(),
                dimensions: Some(BTreeMap::new()),
            },
            key: "k5".to_owned(),
            id: "asset-1".to_owned(),
            asset: asset(),
            next: 3,
            index: 0,
            amount_minor: 8333,
            target_minor: 8333,
            now: 46,
            result: json!({"version": 3}),
            journal_id: "j2".to_owned(),
        };
        let plan = depreciation_plan(&depreciation);
        assert_eq!(plan.len(), 25);
        assert_eq!(plan[0], json!("asset-depreciation-k5"));
        assert_eq!(plan[3], json!("2026-01"));
        assert_eq!(plan[7], json!(8333));
        assert_eq!(plan[19], json!("depreciated"));

        let prepare = CommitPrepareDisposal {
            actor: actor(),
            input: AssetDisposalInput {
                expected_version: 2,
                period_id: "p1".to_owned(),
                entry_date: "2026-03-01".to_owned(),
                proceeds: "10.00".to_owned(),
                proceeds_account_id: Some("acc-proc".to_owned()),
                gain_account_id: "acc-gain".to_owned(),
                loss_account_id: "acc-loss".to_owned(),
                evidence_ref: "ev".to_owned(),
            },
            key: "k6".to_owned(),
            id: "asset-1".to_owned(),
            asset: asset(),
            disposal_id: "asset-disposal-k6".to_owned(),
            proceeds_minor: 1000,
            now: 47,
            result: json!({"id": "asset-disposal-k6"}),
            policy: AssetPolicyDisposal::default(),
        };
        let plan = disposal_prepare_plan(&prepare);
        assert_eq!(plan.len(), 24);
        assert_eq!(plan[3], json!(1));
        assert_eq!(plan[6], json!(1000));
        assert_eq!(plan[18], json!("disposal_prepared"));

        let disposal = Disposal {
            id: "asset-disposal-k6".to_owned(),
            asset_id: "asset-1".to_owned(),
            company_id: "company-1".to_owned(),
            asset_version: 1,
            period_id: "p1".to_owned(),
            entry_date: "2026-03-01".to_owned(),
            proceeds_minor: 1000,
            proceeds_account_id: Some("acc-proc".to_owned()),
            gain_account_id: "acc-gain".to_owned(),
            loss_account_id: "acc-loss".to_owned(),
            status: "draft".to_owned(),
            created_by: "user-1".to_owned(),
            version: 1,
        };
        let decide = CommitDisposal {
            actor: actor(),
            input: AssetDecisionInput {
                expected_version: 1,
                reason: "ok".to_owned(),
            },
            key: "k7".to_owned(),
            id: "asset-disposal-k6".to_owned(),
            action: DisposalAction::Post,
            operation: "finance.asset.disposal.post",
            disposal: disposal.clone(),
            asset: asset(),
            journal_id: Some("j3".to_owned()),
            secondary_journal_ids: vec!["sj1".to_owned()],
            now: 48,
            result: json!({"version": 2, "assetVersion": 2}),
            decision_id: "d2".to_owned(),
            decision_hash: "h2".to_owned(),
        };
        let plan = disposal_decide_plan(&decide);
        assert_eq!(plan.len(), 17);
        assert_eq!(plan[2], json!("posted"));
        assert_eq!(plan[3], json!("j3"));
        assert_eq!(plan[11], json!("disposed"));
    }

    #[test]
    fn replay_decision_hit_miss_and_conflict() {
        let input = json!({"a": 1});
        let hash = preflight_hash("k", "finance.asset.create", "asset-k", &input);
        assert_eq!(hash.len(), 64);
        let hit = replay_decision(
            Some(hash.clone()),
            Some(json!({"id": "x"})),
            &hash,
            Some("company-1".to_owned()),
            "company-1",
        )
        .unwrap();
        assert_eq!(hit, Some(json!({"id": "x"})));
        assert_eq!(
            replay_decision(None, None, &hash, None, "company-1").unwrap(),
            None
        );
        let err = replay_decision(
            Some("0".repeat(64)),
            Some(json!({})),
            &hash,
            Some("company-1".to_owned()),
            "company-1",
        )
        .unwrap_err();
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        let foreign = replay_decision(
            Some(hash.clone()),
            Some(json!({"id": "x"})),
            &hash,
            Some("company-2".to_owned()),
            "company-1",
        )
        .unwrap_err();
        assert_eq!(foreign.code, "IDEMPOTENCY_CONFLICT");
        let missing = replay_decision(
            Some(hash.clone()),
            Some(json!({"id": "x"})),
            &hash,
            None,
            "company-1",
        )
        .unwrap_err();
        assert_eq!(missing.code, "IDEMPOTENCY_CONFLICT");
        let empty = replay_decision(
            Some(hash.clone()),
            Some(json!({"id": "x"})),
            &hash,
            Some(String::new()),
            "",
        )
        .unwrap_err();
        assert_eq!(empty.code, "IDEMPOTENCY_CONFLICT");
        let disposal_input = json!({"expectedVersion": 1, "reason": "sold to buyer"});
        let disposal_hash = preflight_hash(
            "key-000014",
            "finance.asset.disposal.post",
            "disposal-1",
            &disposal_input,
        );
        let disposal_result = json!({
            "id": "disposal-1",
            "assetId": "asset-key-000001",
            "status": "posted",
            "version": 2,
            "journalId": "journal-key-000014",
            "secondaryJournalIds": ["secondary-1"],
            "assetVersion": 6,
        });
        assert_eq!(
            replay_decision(
                Some(disposal_hash.clone()),
                Some(disposal_result.clone()),
                &disposal_hash,
                Some("acme:co".to_owned()),
                "acme:co",
            )
            .unwrap(),
            Some(disposal_result)
        );
        let foreign_disposal = replay_decision(
            Some(disposal_hash.clone()),
            Some(json!({"id": "disposal-1", "journalId": "journal-key-000014"})),
            &disposal_hash,
            Some("other:co".to_owned()),
            "acme:co",
        )
        .unwrap_err();
        assert_eq!(foreign_disposal.code, "IDEMPOTENCY_CONFLICT");
        let empty_stored = replay_decision(
            Some(disposal_hash.clone()),
            Some(json!({"id": "disposal-1", "journalId": "journal-key-000014"})),
            &disposal_hash,
            Some(String::new()),
            "acme:co",
        )
        .unwrap_err();
        assert_eq!(empty_stored.code, "IDEMPOTENCY_CONFLICT");
        let empty_current = replay_decision(
            Some(disposal_hash.clone()),
            Some(json!({"id": "disposal-1", "journalId": "journal-key-000014"})),
            &disposal_hash,
            Some("acme:co".to_owned()),
            "",
        )
        .unwrap_err();
        assert_eq!(empty_current.code, "IDEMPOTENCY_CONFLICT");
        let other = preflight_hash("k", "finance.asset.create", "asset-k", &json!({"a": 2}));
        assert_ne!(other, hash);
    }

    #[test]
    fn replay_decision_depreciation_tenant_guard() {
        let input = json!({"entryDate": "2026-01-31", "expectedVersion": 2, "periodId": "period-1"});
        let hash = preflight_hash("dep-key", "finance.asset.depreciate", "asset-1", &input);
        let stored = json!({"amount": "100.00", "id": "asset-1", "journalId": "journal-1", "status": "posted", "version": 3});
        let hit = replay_decision(
            Some(hash.clone()),
            Some(stored.clone()),
            &hash,
            Some("company-1".to_owned()),
            "company-1",
        )
        .unwrap();
        assert_eq!(hit, Some(stored.clone()));
        let foreign = replay_decision(
            Some(hash.clone()),
            Some(stored.clone()),
            &hash,
            Some("company-2".to_owned()),
            "company-1",
        )
        .unwrap_err();
        assert_eq!(foreign.code, "IDEMPOTENCY_CONFLICT");
        let missing = replay_decision(Some(hash.clone()), Some(stored.clone()), &hash, None, "company-1")
            .unwrap_err();
        assert_eq!(missing.code, "IDEMPOTENCY_CONFLICT");
        let empty_current = replay_decision(
            Some(hash.clone()),
            Some(stored),
            &hash,
            Some("company-1".to_owned()),
            "",
        )
        .unwrap_err();
        assert_eq!(empty_current.code, "IDEMPOTENCY_CONFLICT");
    }

    #[test]
    fn guards_require_status_as_well_as_version() {
        let asset = asset();
        let hit = (asset.version, asset.status.clone());
        assert!(asset_guard_matches(Some(&hit), &asset));
        assert!(!asset_guard_matches(
            Some(&(asset.version, "in_service".to_owned())),
            &asset
        ));
        assert!(!asset_guard_matches(
            Some(&(asset.version + 1, asset.status.clone())),
            &asset
        ));
        assert!(!asset_guard_matches(None, &asset));

        let disposal = Disposal {
            id: "asset-disposal-k6".to_owned(),
            asset_id: "asset-1".to_owned(),
            company_id: "company-1".to_owned(),
            asset_version: 1,
            period_id: "p1".to_owned(),
            entry_date: "2026-03-01".to_owned(),
            proceeds_minor: 1000,
            proceeds_account_id: None,
            gain_account_id: "acc-gain".to_owned(),
            loss_account_id: "acc-loss".to_owned(),
            status: "draft".to_owned(),
            created_by: "user-1".to_owned(),
            version: 1,
        };
        assert!(disposal_guard_matches(
            Some(&(1, "draft".to_owned())),
            &disposal
        ));
        assert!(!disposal_guard_matches(
            Some(&(1, "posted".to_owned())),
            &disposal
        ));
        assert!(!disposal_guard_matches(None, &disposal));
    }

    #[test]
    fn depreciation_guards_match_ts_commit_order_and_codes() {
        assert!(depreciation_guard_error(false, false).is_none());
        let policy = depreciation_guard_error(true, true).unwrap();
        assert_eq!(policy.code, "ASSET_POLICY_OWNER_REQUIRED");
        assert_eq!(policy.kind, FailureKind::Conflict);
        let pending = depreciation_guard_error(false, true).unwrap();
        assert_eq!(pending.code, "ASSET_DISPOSAL_PENDING");
        assert_eq!(pending.kind, FailureKind::Conflict);
    }

    struct AllowAll;
    impl AssetAuthorizationPort for AllowAll {
        fn require(
            &self,
            actor: &AssetAccountingActor,
            _permission: AssetPermission,
        ) -> Result<AssetAccountingActor, BusinessError> {
            Ok(actor.clone())
        }
    }

    #[tokio::test]
    async fn fail_closed_without_pool_or_ports() {
        let ports = PgAssetAccountingPorts::fail_closed();
        let actor = actor();
        // require: no authorization port injected.
        assert!(ports.require(&actor, AssetPermission::Write).is_err());
        // ready / transaction / replay / reads: no connection.
        assert!(ports.ready(&actor).await.is_err());
        let tx = ports
            .transaction(
                &actor,
                Box::new(|| Box::pin(async move { Ok(json!({"ok": true})) })),
            )
            .await;
        assert!(tx.is_err());
        assert!(
            ports
                .replay(&actor, "k", "op", "r", &json!({}))
                .await
                .is_err()
        );
        assert!(ports.asset(&actor, "a1").await.is_err());
        assert!(ports.prepare_money(&actor, &money_input()).await.is_err());
        assert!(
            ports
                .prepare_journal(&actor, &journal_input(), "k")
                .await
                .is_err()
        );
        // Session authority + configuration prerequisite defaults.
        let headers = HeaderMap::new();
        assert!(
            UnavailableAssetAccountingAuthority
                .actor("company-1", &headers)
                .await
                .is_err()
        );
        assert!(
            UnavailableAssetPostingPrerequisites
                .confirm(
                    &actor,
                    &AssetPostingSetupRequest {
                        kind: crate::domain::assets_posting_setup::AssetPostingSetupKind::Chart,
                        context_key: "ctx".to_owned(),
                        input: json!({}),
                    },
                    "k",
                )
                .await
                .is_err()
        );
        // Clock / id minting remain usable. `fail_closed()` has no fixed
        // clock, so `now()` samples the wall clock on every call and two
        // samples may straddle a millisecond boundary. Sample once and
        // bracket it by this test's own reads instead of equating samples.
        let wall_ms = || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0)
        };
        let before = wall_ms();
        let now = ports.now();
        let after = wall_ms();
        assert!(
            before <= now && now <= after,
            "{before} <= {now} <= {after}"
        );
        assert_ne!(ports.new_id(), ports.new_id());
    }

    #[test]
    fn new_id_is_unique_across_instances_and_keeps_uuid_format() {
        let first = PgAssetAccountingPorts::fail_closed();
        let second = PgAssetAccountingPorts::fail_closed();
        let a = first.new_id();
        let b = second.new_id();
        assert_ne!(a, b);
        assert_ne!(a, first.new_id());
        for id in [&a, &b] {
            assert_eq!(id.len(), 36);
            assert_eq!(id.as_bytes()[14], b'4');
            assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
            assert_eq!(id.matches('-').count(), 4);
        }
    }

    fn money_input() -> MoneySnapshotInput {
        MoneySnapshotInput {
            source_type: "finance_asset".to_owned(),
            source_id: "asset-k".to_owned(),
            amount_kind: "cost".to_owned(),
            transaction_date: "2026-01-01".to_owned(),
            currency: "THB".to_owned(),
            currency_scale: 2,
            amount_units: "100000".to_owned(),
        }
    }

    fn journal_input() -> JournalPreparationInput {
        JournalPreparationInput {
            chart_id: "chart-1".to_owned(),
            period_id: "p1".to_owned(),
            entry_date: "2026-01-01".to_owned(),
            currency: "THB".to_owned(),
            memo: "m".to_owned(),
            source_type: "asset_acquisition".to_owned(),
            source_id: "asset-1".to_owned(),
            is_opening: false,
            lines: vec![],
        }
    }

    #[tokio::test]
    async fn require_delegates_to_injected_authorization() {
        let ports = PgAssetAccountingPorts {
            pool: None,
            options: PgAssetAccountingPortsOptions {
                authorization: Some(Arc::new(AllowAll)),
                fixed_now: Some(7),
                ..Default::default()
            },
            slot: Arc::new(tokio::sync::Mutex::new(None)),
            gate: Arc::new(tokio::sync::Mutex::new(())),
        };
        assert_eq!(
            ports.require(&actor(), AssetPermission::Write).unwrap(),
            actor()
        );
        assert_eq!(ports.now(), 7);
    }
}
