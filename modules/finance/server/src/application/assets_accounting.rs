//! Finance asset accounting application service.
//!
//! Ports `application/assets.ts` (`createAssets` over `AssetPorts`) to this
//! crate. Every method mirrors the TS check order and error codes. Ports are
//! in-transaction operations: the adapter opens the serializable owner unit
//! (see `AssetAccountingPorts::transaction`) and no port commits, retries or
//! opens another connection on its own. Cross-owner preparation (journal
//! planning, money snapshots, reviewed book-policy disposals, posting
//! prerequisites) is behind ports whose default adapters fail closed.
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::domain::assets_accounting::{
    Asset, AssetAccount, AssetActivationInput, AssetDecisionInput, AssetDepreciationInput,
    AssetDisposalInput, AssetEditInput, AssetInput, AssetPolicyDisposal,
    AssetPolicyDisposalInput, Disposal, DisposalAccount, asset_values, check_version,
    decimal_to_minor, depreciation_amounts, minor_to_decimal, month_ordinal,
    validate_depreciation_input,
};
use crate::domain::assets_posting_setup::AssetPostingSetupRequest;

pub type AssetPortFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Work run inside the serializable owner unit. Re-entrant: when a unit is
/// already open (the backend opens one for every command), `transaction`
/// runs the work directly, mirroring the TS `providedOwned` branch.
pub type AssetWork<'a> =
    Box<dyn FnOnce() -> AssetPortFuture<'a, Value> + Send + 'a>;

/// Adapter-owned actor facts. Never a permission grant and never inbound
/// request data: the authority port mints it from the verified session and
/// the registered target Company.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetAccountingActor {
    pub user_id: String,
    pub company_id: String,
    /// Other user ids of the same person (TS `iam.personUserIds`).
    pub person_user_ids: Vec<String>,
    pub permissions: Vec<String>,
}

impl AssetAccountingActor {
    pub fn new(user_id: impl Into<String>, company_id: impl Into<String>) -> Self {
        Self {
            user_id: user_id.into(),
            company_id: company_id.into(),
            person_user_ids: Vec::new(),
            permissions: Vec::new(),
        }
    }

    pub(crate) fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id || self.person_user_ids.iter().any(|id| id == user_id)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetPermission {
    Read,
    Write,
    Approve,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssetAccountIds {
    pub cost: String,
    pub accumulated: Option<String>,
    pub expense: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepreciationHistoryRow {
    pub ordinal: i64,
    pub amount_minor: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyDisposalStatus {
    Draft,
    Posted,
}

/// `JournalInput` shape handed to journal planning (`prepareJournal` port).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalPreparationInput {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub currency: String,
    pub memo: String,
    pub source_type: String,
    pub source_id: String,
    pub is_opening: bool,
    pub lines: Vec<JournalPreparationLine>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalPreparationLine {
    pub account_id: String,
    pub debit: String,
    pub credit: String,
    pub dimensions: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedJournal {
    pub journal_id: String,
}

/// `SnapshotInput` shape handed to the money-snapshot port (`prepareMoney`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneySnapshotInput {
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
    pub transaction_date: String,
    pub currency: String,
    pub currency_scale: u8,
    pub amount_units: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitCreate {
    pub actor: AssetAccountingActor,
    pub input: AssetInput,
    pub key: String,
    pub id: String,
    pub cost_minor: i64,
    pub residual_minor: i64,
    pub now: i64,
    pub result: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitEdit {
    pub actor: AssetAccountingActor,
    pub input: AssetEditInput,
    pub key: String,
    pub id: String,
    pub asset: Asset,
    pub cost_minor: i64,
    pub residual_minor: i64,
    pub next: i64,
    pub now: i64,
    pub result: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitCancel {
    pub actor: AssetAccountingActor,
    pub input: AssetDecisionInput,
    pub key: String,
    pub id: String,
    pub asset: Asset,
    pub now: i64,
    pub result: Value,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitActivate {
    pub actor: AssetAccountingActor,
    pub input: AssetActivationInput,
    pub key: String,
    pub id: String,
    pub asset: Asset,
    pub next: i64,
    pub now: i64,
    pub result: Value,
    pub journal_id: String,
    pub decision_id: String,
    pub decision_hash: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitDepreciation {
    pub actor: AssetAccountingActor,
    pub input: AssetDepreciationInput,
    pub key: String,
    pub id: String,
    pub asset: Asset,
    pub next: i64,
    pub index: i64,
    pub amount_minor: i64,
    pub target_minor: i64,
    pub now: i64,
    pub result: Value,
    pub journal_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitPrepareDisposal {
    pub actor: AssetAccountingActor,
    pub input: AssetDisposalInput,
    pub key: String,
    pub id: String,
    pub asset: Asset,
    pub disposal_id: String,
    pub proceeds_minor: i64,
    pub now: i64,
    pub result: Value,
    pub policy: AssetPolicyDisposal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DisposalAction {
    Post,
    Cancel,
}

impl DisposalAction {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Self::Post => "post",
            Self::Cancel => "cancel",
        }
    }

    pub(crate) fn operation(&self) -> &'static str {
        match self {
            Self::Post => "finance.asset.disposal.post",
            Self::Cancel => "finance.asset.disposal.cancel",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommitDisposal {
    pub actor: AssetAccountingActor,
    pub input: AssetDecisionInput,
    pub key: String,
    pub id: String,
    pub action: DisposalAction,
    pub operation: &'static str,
    pub disposal: Disposal,
    pub asset: Asset,
    pub journal_id: Option<String>,
    pub secondary_journal_ids: Vec<String>,
    pub now: i64,
    pub result: Value,
    pub decision_id: String,
    pub decision_hash: String,
}

/// In-transaction owner ports (`AssetPorts` in TS). All reads and writes use
/// the calling unit's Company scope; `require` revalidates the actor's
/// current authority and `ready` proves the unit is usable, before any
/// replay lookup. Commit ports persist the row change, the idempotency
/// receipt, audit/event effects and the reviewed decision (where applicable)
/// in the same unit and return the stored result.
pub trait AssetAccountingPorts: Send + Sync {
    fn require(
        &self,
        actor: &AssetAccountingActor,
        permission: AssetPermission,
    ) -> Result<AssetAccountingActor, BusinessError>;
    fn ready<'a>(&'a self, actor: &'a AssetAccountingActor) -> AssetPortFuture<'a, ()>;
    /// Run `work` in the serializable owner unit. When a unit is already
    /// open for this actor, run the work directly (no nesting).
    fn transaction<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        work: AssetWork<'a>,
    ) -> AssetPortFuture<'a, Value>;
    fn now(&self) -> i64;
    fn new_id(&self) -> String;
    fn replay<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> AssetPortFuture<'a, Option<Value>>;
    fn asset<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        id: &'a str,
    ) -> AssetPortFuture<'a, Option<Asset>>;
    fn account_rows<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        ids: &'a AssetAccountIds,
    ) -> AssetPortFuture<'a, Vec<AssetAccount>>;
    fn secondary_chart<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        chart_id: &'a str,
    ) -> AssetPortFuture<'a, bool>;
    fn reviewed_policy<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool>;
    fn pending_disposal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool>;
    fn depreciation_history<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, Vec<DepreciationHistoryRow>>;
    fn latest_depreciation<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>>;
    fn disposal_accounts<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        chart_id: &'a str,
        input: &'a AssetDisposalInput,
    ) -> AssetPortFuture<'a, Vec<DisposalAccount>>;
    fn disposal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        id: &'a str,
    ) -> AssetPortFuture<'a, Option<Disposal>>;
    fn retained_policy_hash<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        disposal_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>>;
    fn prepare_policy_disposal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        asset_id: &'a str,
        input: &'a AssetPolicyDisposalInput,
        key: &'a str,
        status: PolicyDisposalStatus,
    ) -> AssetPortFuture<'a, AssetPolicyDisposal>;
    fn prepare_journal<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        input: &'a JournalPreparationInput,
        key: &'a str,
    ) -> AssetPortFuture<'a, PreparedJournal>;
    fn prepare_money<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        input: &'a MoneySnapshotInput,
    ) -> AssetPortFuture<'a, ()>;
    /// Record the disposal decision guards (asset row lock/version and draft
    /// disposal version) without committing anything.
    fn prepare_decision<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        disposal_id: &'a str,
        key: &'a str,
        asset: &'a Asset,
        disposal: &'a Disposal,
    ) -> AssetPortFuture<'a, ()>;
    fn commit_create<'a>(&'a self, facts: CommitCreate) -> AssetPortFuture<'a, Value>;
    fn commit_edit<'a>(&'a self, facts: CommitEdit) -> AssetPortFuture<'a, Value>;
    fn commit_cancel<'a>(&'a self, facts: CommitCancel) -> AssetPortFuture<'a, Value>;
    fn commit_activate<'a>(&'a self, facts: CommitActivate) -> AssetPortFuture<'a, Value>;
    fn commit_depreciation<'a>(
        &'a self,
        facts: CommitDepreciation,
    ) -> AssetPortFuture<'a, Value>;
    fn commit_prepare_disposal<'a>(
        &'a self,
        facts: CommitPrepareDisposal,
    ) -> AssetPortFuture<'a, Value>;
    fn commit_disposal<'a>(&'a self, facts: CommitDisposal) -> AssetPortFuture<'a, Value>;
}

impl<T: AssetAccountingPorts + ?Sized> AssetAccountingPorts for Arc<T> {
    fn require(&self, actor: &AssetAccountingActor, permission: AssetPermission) -> Result<AssetAccountingActor, BusinessError> { (**self).require(actor, permission) }
    fn ready<'a>(&'a self, actor: &'a AssetAccountingActor) -> AssetPortFuture<'a, ()> { (**self).ready(actor) }
    fn transaction<'a>(&'a self, actor: &'a AssetAccountingActor, work: AssetWork<'a>) -> AssetPortFuture<'a, Value> { (**self).transaction(actor, work) }
    fn now(&self) -> i64 { (**self).now() }
    fn new_id(&self) -> String { (**self).new_id() }
    fn replay<'a>(&'a self, actor: &'a AssetAccountingActor, key: &'a str, operation: &'a str, record_id: &'a str, input: &'a Value) -> AssetPortFuture<'a, Option<Value>> { (**self).replay(actor, key, operation, record_id, input) }
    fn asset<'a>(&'a self, actor: &'a AssetAccountingActor, id: &'a str) -> AssetPortFuture<'a, Option<Asset>> { (**self).asset(actor, id) }
    fn account_rows<'a>(&'a self, actor: &'a AssetAccountingActor, ids: &'a AssetAccountIds) -> AssetPortFuture<'a, Vec<AssetAccount>> { (**self).account_rows(actor, ids) }
    fn secondary_chart<'a>(&'a self, actor: &'a AssetAccountingActor, chart_id: &'a str) -> AssetPortFuture<'a, bool> { (**self).secondary_chart(actor, chart_id) }
    fn reviewed_policy<'a>(&'a self, actor: &'a AssetAccountingActor, asset_id: &'a str) -> AssetPortFuture<'a, bool> { (**self).reviewed_policy(actor, asset_id) }
    fn pending_disposal<'a>(&'a self, actor: &'a AssetAccountingActor, asset_id: &'a str) -> AssetPortFuture<'a, bool> { (**self).pending_disposal(actor, asset_id) }
    fn depreciation_history<'a>(&'a self, actor: &'a AssetAccountingActor, asset_id: &'a str) -> AssetPortFuture<'a, Vec<DepreciationHistoryRow>> { (**self).depreciation_history(actor, asset_id) }
    fn latest_depreciation<'a>(&'a self, actor: &'a AssetAccountingActor, asset_id: &'a str) -> AssetPortFuture<'a, Option<String>> { (**self).latest_depreciation(actor, asset_id) }
    fn disposal_accounts<'a>(&'a self, actor: &'a AssetAccountingActor, chart_id: &'a str, input: &'a AssetDisposalInput) -> AssetPortFuture<'a, Vec<DisposalAccount>> { (**self).disposal_accounts(actor, chart_id, input) }
    fn disposal<'a>(&'a self, actor: &'a AssetAccountingActor, id: &'a str) -> AssetPortFuture<'a, Option<Disposal>> { (**self).disposal(actor, id) }
    fn retained_policy_hash<'a>(&'a self, actor: &'a AssetAccountingActor, disposal_id: &'a str) -> AssetPortFuture<'a, Option<String>> { (**self).retained_policy_hash(actor, disposal_id) }
    fn prepare_policy_disposal<'a>(&'a self, actor: &'a AssetAccountingActor, asset_id: &'a str, input: &'a AssetPolicyDisposalInput, key: &'a str, status: PolicyDisposalStatus) -> AssetPortFuture<'a, AssetPolicyDisposal> { (**self).prepare_policy_disposal(actor, asset_id, input, key, status) }
    fn prepare_journal<'a>(&'a self, actor: &'a AssetAccountingActor, input: &'a JournalPreparationInput, key: &'a str) -> AssetPortFuture<'a, PreparedJournal> { (**self).prepare_journal(actor, input, key) }
    fn prepare_money<'a>(&'a self, actor: &'a AssetAccountingActor, input: &'a MoneySnapshotInput) -> AssetPortFuture<'a, ()> { (**self).prepare_money(actor, input) }
    fn prepare_decision<'a>(&'a self, actor: &'a AssetAccountingActor, disposal_id: &'a str, key: &'a str, asset: &'a Asset, disposal: &'a Disposal) -> AssetPortFuture<'a, ()> { (**self).prepare_decision(actor, disposal_id, key, asset, disposal) }
    fn commit_create<'a>(&'a self, facts: CommitCreate) -> AssetPortFuture<'a, Value> { (**self).commit_create(facts) }
    fn commit_edit<'a>(&'a self, facts: CommitEdit) -> AssetPortFuture<'a, Value> { (**self).commit_edit(facts) }
    fn commit_cancel<'a>(&'a self, facts: CommitCancel) -> AssetPortFuture<'a, Value> { (**self).commit_cancel(facts) }
    fn commit_activate<'a>(&'a self, facts: CommitActivate) -> AssetPortFuture<'a, Value> { (**self).commit_activate(facts) }
    fn commit_depreciation<'a>(&'a self, facts: CommitDepreciation) -> AssetPortFuture<'a, Value> { (**self).commit_depreciation(facts) }
    fn commit_prepare_disposal<'a>(&'a self, facts: CommitPrepareDisposal) -> AssetPortFuture<'a, Value> { (**self).commit_prepare_disposal(facts) }
    fn commit_disposal<'a>(&'a self, facts: CommitDisposal) -> AssetPortFuture<'a, Value> { (**self).commit_disposal(facts) }
}

/// Posting-prerequisite setups (chart/account/period/rate). The validated
/// normalized input is handed over unchanged; persistence, context-key
/// freshness and the idempotency receipt belong to this port's unit.
pub trait AssetPostingPrerequisitePort: Send + Sync {
    fn confirm<'a>(
        &'a self,
        actor: &'a AssetAccountingActor,
        request: &'a AssetPostingSetupRequest,
        key: &'a str,
    ) -> AssetPortFuture<'a, Value>;
}

/// Mints the actor from the verified session for one registered target.
/// Implementations must never accept a Company or user id from the body.
pub trait AssetAccountingAuthorityPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        company: &'a str,
        headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> AssetPortFuture<'a, AssetAccountingActor>;
}

fn error(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn decision_hash<T: Serialize, U: Serialize>(first: &T, second: &U) -> String {
    let value = json!({
        "first": serde_json::to_value(first).unwrap_or(Value::Null),
        "second": serde_json::to_value(second).unwrap_or(Value::Null),
    });
    sha256_hex(&value.to_string())
}

/// TS `createAssets` over `AssetAccountingPorts`. Inputs must already be
/// validated and normalized by the domain validators (the backend adapter
/// does this before dispatch); check order and codes mirror TS exactly.
pub struct AssetAccountingService<P: AssetAccountingPorts = Arc<dyn AssetAccountingPorts>> {
    ports: P,
}

impl<P: AssetAccountingPorts + Clone> AssetAccountingService<P> {
    pub fn new(ports: P) -> Self {
        Self { ports }
    }

    async fn resources(
        &self,
        actor: &AssetAccountingActor,
        permission: AssetPermission,
    ) -> Result<AssetAccountingActor, BusinessError> {
        let actor = self.ports.require(actor, permission)?;
        self.ports.ready(&actor).await?;
        Ok(actor)
    }

    async fn get_asset(
        &self,
        actor: &AssetAccountingActor,
        id: &str,
    ) -> Result<Asset, BusinessError> {
        self.ports
            .asset(actor, id)
            .await?
            .ok_or_else(|| error(FailureKind::NotFound, "ASSET_NOT_FOUND", "Asset not found."))
    }

    async fn replay(
        &self,
        actor: &AssetAccountingActor,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &Value,
    ) -> Result<Option<Value>, BusinessError> {
        self.ports.replay(actor, key, operation, record_id, input).await
    }

    /// TS `accounts()`: cost must be an asset account; accumulated/expense,
    /// when present, must be same-chart asset/expense accounts respectively,
    /// and the chart must not be an approved secondary book chart.
    async fn accounts(
        &self,
        actor: &AssetAccountingActor,
        ids: &AssetAccountIds,
    ) -> Result<String, BusinessError> {
        let rows = self.ports.account_rows(actor, ids).await?;
        let by_id = |id: &str| rows.iter().find(|row| row.id == id);
        let cost = by_id(&ids.cost).filter(|row| row.category == "asset");
        let invalid_chart = match cost {
            None => true,
            Some(cost) => [ids.accumulated.as_deref(), ids.expense.as_deref()]
                .into_iter()
                .flatten()
                .any(|id| by_id(id).is_none_or(|row| row.chart_id != cost.chart_id)),
        };
        if invalid_chart {
            return Err(error(
                FailureKind::InvalidInput,
                "ACCOUNT_INVALID",
                "Asset accounts must be active and belong to one company chart.",
            ));
        }
        let cost = cost.expect("cost checked above");
        if let Some(accumulated) = &ids.accumulated
            && (accumulated == &ids.cost
                || by_id(accumulated).is_none_or(|row| row.category != "asset"))
        {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_ACCUMULATED_ACCOUNT_REQUIRED",
                "Use a separate accumulated depreciation asset account.",
            ));
        }
        if let Some(expense) = &ids.expense
            && (expense == &ids.cost
                || ids.accumulated.as_deref() == Some(expense.as_str())
                || by_id(expense).is_none_or(|row| row.category != "expense"))
        {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_EXPENSE_ACCOUNT_REQUIRED",
                "Use a separate depreciation expense account.",
            ));
        }
        if self.ports.secondary_chart(actor, &cost.chart_id).await? {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_PRIMARY_BOOK_REQUIRED",
                "Prepare the business asset in the primary book; approved book policies retain its secondary carrying schedules.",
            ));
        }
        Ok(cost.chart_id.clone())
    }

    fn account_ids(input: &AssetInput) -> AssetAccountIds {
        AssetAccountIds {
            cost: input.account_id.clone(),
            accumulated: input.depreciation_account_id.clone(),
            expense: input.depreciation_expense_account_id.clone(),
        }
    }

    fn asset_account_ids(asset: &Asset) -> AssetAccountIds {
        AssetAccountIds {
            cost: asset.account_id.clone(),
            accumulated: asset.depreciation_account_id.clone(),
            expense: asset.depreciation_expense_account_id.clone(),
        }
    }
}

fn money_snapshot(
    source_type: &str,
    source_id: &str,
    amount_kind: &str,
    transaction_date: &str,
    currency: &str,
    amount_units: i64,
) -> MoneySnapshotInput {
    MoneySnapshotInput {
        source_type: source_type.to_owned(),
        source_id: source_id.to_owned(),
        amount_kind: amount_kind.to_owned(),
        transaction_date: transaction_date.to_owned(),
        currency: currency.to_owned(),
        currency_scale: 2,
        amount_units: amount_units.to_string(),
    }
}

fn dimensions_of(dimensions: &Option<BTreeMap<String, String>>) -> BTreeMap<String, String> {
    dimensions.clone().unwrap_or_default()
}

impl<P: AssetAccountingPorts + Clone> AssetAccountingService<P> {
    pub async fn create_asset(
        &self,
        actor: &AssetAccountingActor,
        input: &AssetInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let actor = self.resources(actor, AssetPermission::Write).await?;
        let id = format!("asset-{key}");
        let replay_input = serde_json::to_value(input).unwrap_or(Value::Null);
        if let Some(prior) = self
            .replay(&actor, key, "finance.asset.create", &id, &replay_input)
            .await?
        {
            return Ok(prior);
        }
        let (cost, residual) = asset_values(input)?;
        self.accounts(&actor, &Self::account_ids(input)).await?;
        self.ports
            .prepare_money(
                &actor,
                &money_snapshot(
                    "finance_asset",
                    &id,
                    "cost",
                    &input.in_service_date,
                    &input.currency,
                    cost,
                ),
            )
            .await?;
        let result = json!({
            "id": id,
            "status": "draft",
            "version": 1,
            "cost": minor_to_decimal(cost),
        });
        self.ports
            .commit_create(CommitCreate {
                actor,
                input: input.clone(),
                key: key.to_owned(),
                id,
                cost_minor: cost,
                residual_minor: residual,
                now: self.ports.now(),
                result,
            })
            .await
    }

    pub async fn edit_asset(
        &self,
        actor: &AssetAccountingActor,
        id: &str,
        input: &AssetEditInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let actor = self.resources(actor, AssetPermission::Write).await?;
        let replay_input = serde_json::to_value(input).unwrap_or(Value::Null);
        if let Some(prior) = self
            .replay(&actor, key, "finance.asset.edit", id, &replay_input)
            .await?
        {
            return Ok(prior);
        }
        let asset = self.get_asset(&actor, id).await?;
        check_version(asset.version, input.expected_version)?;
        if asset.status != "draft" {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_NOT_DRAFT",
                "Only a draft asset can be edited.",
            ));
        }
        let asset_input = input.asset_input();
        let (cost, residual) = asset_values(&asset_input)?;
        self.accounts(&actor, &Self::account_ids(&asset_input))
            .await?;
        let next = asset.version + 1;
        self.ports
            .prepare_money(
                &actor,
                &money_snapshot(
                    "finance_asset_revision",
                    &format!("{id}:{next}"),
                    "cost",
                    &input.in_service_date,
                    &input.currency,
                    cost,
                ),
            )
            .await?;
        let result = json!({
            "id": id,
            "status": "draft",
            "version": next,
            "cost": minor_to_decimal(cost),
        });
        self.ports
            .commit_edit(CommitEdit {
                actor,
                input: input.clone(),
                key: key.to_owned(),
                id: id.to_owned(),
                asset,
                cost_minor: cost,
                residual_minor: residual,
                next,
                now: self.ports.now(),
                result,
            })
            .await
    }

    pub async fn cancel_draft_asset(
        &self,
        actor: &AssetAccountingActor,
        id: &str,
        input: &AssetDecisionInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let actor = self.resources(actor, AssetPermission::Write).await?;
        let replay_input = serde_json::to_value(input).unwrap_or(Value::Null);
        if let Some(prior) = self
            .replay(&actor, key, "finance.asset.cancel", id, &replay_input)
            .await?
        {
            return Ok(prior);
        }
        let asset = self.get_asset(&actor, id).await?;
        check_version(asset.version, input.expected_version)?;
        if asset.status != "draft" {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_NOT_DRAFT",
                "Only an unrecognized draft asset can be cancelled.",
            ));
        }
        let result = json!({
            "id": id,
            "status": "retired",
            "version": asset.version + 1,
            "cancelled": true,
        });
        self.ports
            .commit_cancel(CommitCancel {
                actor,
                input: input.clone(),
                key: key.to_owned(),
                id: id.to_owned(),
                asset,
                now: self.ports.now(),
                result,
            })
            .await
    }

    pub async fn activate_asset(
        &self,
        actor: &AssetAccountingActor,
        id: &str,
        input: &AssetActivationInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let actor = self.resources(actor, AssetPermission::Approve).await?;
        let replay_input = serde_json::to_value(input).unwrap_or(Value::Null);
        if let Some(prior) = self
            .replay(&actor, key, "finance.asset.activate", id, &replay_input)
            .await?
        {
            return Ok(prior);
        }
        let asset = self.get_asset(&actor, id).await?;
        check_version(asset.version, input.expected_version)?;
        if asset.status != "draft" || asset.activation_journal_id.is_some() {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_NOT_DRAFT",
                "Only an unrecognized draft asset can be activated.",
            ));
        }
        if actor.same_person(&asset.created_by) {
            return Err(error(
                FailureKind::Forbidden,
                "SELF_APPROVAL",
                "Another finance reviewer must recognize the asset.",
            ));
        }
        if asset.depreciation_account_id.is_none()
            || asset.depreciation_expense_account_id.is_none()
        {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_DEPRECIATION_MAPPING_REQUIRED",
                "Configure accumulated depreciation and expense accounts before recognition.",
            ));
        }
        if input.entry_date > asset.in_service_date {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_RECOGNITION_DATE",
                "Recognize acquisition on or before its in-service date.",
            ));
        }
        let chart = self
            .accounts(&actor, &Self::asset_account_ids(&asset))
            .await?;
        if [
            asset.account_id.as_str(),
            asset.depreciation_account_id.as_deref().unwrap_or_default(),
            asset
                .depreciation_expense_account_id
                .as_deref()
                .unwrap_or_default(),
        ]
        .contains(&input.offset_account_id.as_str())
        {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_OFFSET_INVALID",
                "Use a separate acquisition offset account.",
            ));
        }
        let dimensions = dimensions_of(&input.dimensions);
        let journal = self
            .ports
            .prepare_journal(
                &actor,
                &JournalPreparationInput {
                    chart_id: chart,
                    period_id: input.period_id.clone(),
                    entry_date: input.entry_date.clone(),
                    currency: asset.currency.clone(),
                    memo: format!("Acquisition {}: {}", asset.asset_number, input.evidence_ref),
                    source_type: "asset_acquisition".to_owned(),
                    source_id: id.to_owned(),
                    is_opening: false,
                    lines: vec![
                        JournalPreparationLine {
                            account_id: asset.account_id.clone(),
                            debit: minor_to_decimal(asset.cost_minor),
                            credit: "0".to_owned(),
                            dimensions: dimensions.clone(),
                        },
                        JournalPreparationLine {
                            account_id: input.offset_account_id.clone(),
                            debit: "0".to_owned(),
                            credit: minor_to_decimal(asset.cost_minor),
                            dimensions,
                        },
                    ],
                },
                key,
            )
            .await?;
        let next = asset.version + 1;
        let result = json!({
            "id": id,
            "status": "in_service",
            "version": next,
            "journalId": journal.journal_id,
        });
        let decision_hash = decision_hash(&asset, input);
        self.ports
            .commit_activate(CommitActivate {
                actor,
                input: input.clone(),
                key: key.to_owned(),
                id: id.to_owned(),
                asset,
                next,
                now: self.ports.now(),
                result,
                journal_id: journal.journal_id,
                decision_id: self.ports.new_id(),
                decision_hash,
            })
            .await
    }

    pub async fn depreciate_asset(
        &self,
        actor: &AssetAccountingActor,
        id: &str,
        input: &AssetDepreciationInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        validate_depreciation_input(input)?;
        let actor = self.resources(actor, AssetPermission::Write).await?;
        let replay_input = serde_json::to_value(input).unwrap_or(Value::Null);
        if let Some(prior) = self
            .replay(&actor, key, "finance.asset.depreciate", id, &replay_input)
            .await?
        {
            return Ok(prior);
        }
        if self.ports.reviewed_policy(&actor, id).await? {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_POLICY_OWNER_REQUIRED",
                "Prepare and independently approve depreciation through the asset's reviewed book policies.",
            ));
        }
        let asset = self.get_asset(&actor, id).await?;
        check_version(asset.version, input.expected_version)?;
        if asset.status != "in_service" || asset.activation_journal_id.is_none() {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_NOT_RECOGNIZED",
                "Recognize the asset before depreciation.",
            ));
        }
        if asset.depreciation_account_id.is_none()
            || asset.depreciation_expense_account_id.is_none()
        {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_DEPRECIATION_MAPPING_REQUIRED",
                "Configure accumulated depreciation and expense accounts.",
            ));
        }
        if self.ports.pending_disposal(&actor, id).await? {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_DISPOSAL_PENDING",
                "Decide the prepared disposal before changing depreciation.",
            ));
        }
        let prior_rows = self.ports.depreciation_history(&actor, id).await?;
        let index = prior_rows.len() as i64;
        if index >= asset.useful_life_months {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_FULLY_DEPRECIATED",
                "The scheduled depreciation is complete.",
            ));
        }
        if month_ordinal(&input.entry_date)
            != month_ordinal(&asset.in_service_date) + index
            || input.entry_date < asset.in_service_date
        {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_DEPRECIATION_SEQUENCE",
                "Post each in-service calendar month once, in sequence.",
            ));
        }
        let (amount, target) = depreciation_amounts(
            asset.cost_minor,
            asset.residual_minor,
            asset.useful_life_months,
            index,
        );
        let previous = target - amount;
        let history_sum: i64 = prior_rows.iter().map(|row| row.amount_minor).sum();
        if asset.accumulated_depreciation_minor != previous || history_sum != previous {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_HISTORY_RECONCILIATION_REQUIRED",
                "The retained asset history needs reconciliation before another depreciation.",
            ));
        }
        if amount <= 0 {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_DEPRECIATION_PRECISION",
                "Cost is too small for a positive monthly posting under this convention.",
            ));
        }
        let chart = self
            .accounts(&actor, &Self::asset_account_ids(&asset))
            .await?;
        let dimensions = dimensions_of(&input.dimensions);
        let month = &input.entry_date[..7];
        let journal = self
            .ports
            .prepare_journal(
                &actor,
                &JournalPreparationInput {
                    chart_id: chart,
                    period_id: input.period_id.clone(),
                    entry_date: input.entry_date.clone(),
                    currency: asset.currency.clone(),
                    memo: format!(
                        "Full-month straight-line depreciation {}",
                        asset.asset_number
                    ),
                    source_type: "asset_depreciation".to_owned(),
                    source_id: format!("{id}:{month}"),
                    is_opening: false,
                    lines: vec![
                        JournalPreparationLine {
                            account_id: asset
                                .depreciation_expense_account_id
                                .clone()
                                .unwrap_or_default(),
                            debit: minor_to_decimal(amount),
                            credit: "0".to_owned(),
                            dimensions: dimensions.clone(),
                        },
                        JournalPreparationLine {
                            account_id: asset
                                .depreciation_account_id
                                .clone()
                                .unwrap_or_default(),
                            debit: "0".to_owned(),
                            credit: minor_to_decimal(amount),
                            dimensions,
                        },
                    ],
                },
                key,
            )
            .await?;
        self.ports
            .prepare_money(
                &actor,
                &money_snapshot(
                    "asset_depreciation",
                    &format!("{id}:{month}"),
                    "depreciation",
                    &input.entry_date,
                    &asset.currency,
                    amount,
                ),
            )
            .await?;
        let next = asset.version + 1;
        let result = json!({
            "id": id,
            "status": "posted",
            "version": next,
            "journalId": journal.journal_id,
            "amount": minor_to_decimal(amount),
        });
        self.ports
            .commit_depreciation(CommitDepreciation {
                actor,
                input: input.clone(),
                key: key.to_owned(),
                id: id.to_owned(),
                asset,
                next,
                index,
                amount_minor: amount,
                target_minor: target,
                now: self.ports.now(),
                result,
                journal_id: journal.journal_id,
            })
            .await
    }

    pub async fn prepare_asset_disposal(
        &self,
        actor: &AssetAccountingActor,
        id: &str,
        input: &AssetDisposalInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let actor = self.resources(actor, AssetPermission::Write).await?;
        let ports = self.ports.clone();
        let actor_owned = actor.clone();
        let id_owned = id.to_owned();
        let input_owned = input.clone();
        let key_owned = key.to_owned();
        self.ports
            .transaction(
                &actor,
                Box::new(move || {
                    let service = AssetAccountingService {
                        ports: ports.clone(),
                    };
                    Box::pin(async move {
                        service
                            .prepare_disposal_in_unit(
                                &actor_owned,
                                &id_owned,
                                &input_owned,
                                &key_owned,
                            )
                            .await
                    })
                }),
            )
            .await
    }

    async fn prepare_disposal_in_unit(
        &self,
        actor: &AssetAccountingActor,
        id: &str,
        input: &AssetDisposalInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let disposal_id = format!("asset-disposal-{key}");
        let replay_input = serde_json::to_value(input).unwrap_or(Value::Null);
        if let Some(prior) = self
            .replay(
                actor,
                key,
                "finance.asset.disposal.prepare",
                &disposal_id,
                &replay_input,
            )
            .await?
        {
            return Ok(prior);
        }
        let asset = self.get_asset(actor, id).await?;
        check_version(asset.version, input.expected_version)?;
        if asset.status != "in_service" || asset.activation_journal_id.is_none() {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_NOT_RECOGNIZED",
                "Only a recognized in-service asset can be disposed.",
            ));
        }
        let amount = decimal_to_minor(&input.proceeds).map_err(|_| {
            error(
                FailureKind::InvalidInput,
                "ASSET_PROCEEDS_INVALID",
                "Positive disposal proceeds require a destination account.",
            )
        })?;
        if amount < 0 || (amount > 0 && input.proceeds_account_id.is_none()) {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_PROCEEDS_INVALID",
                "Positive disposal proceeds require a destination account.",
            ));
        }
        if input.entry_date < asset.in_service_date {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_DISPOSAL_DATE",
                "Disposal cannot precede the in-service date.",
            ));
        }
        if let Some(latest) = self.ports.latest_depreciation(actor, id).await?
            && input.entry_date < latest
        {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_DISPOSAL_DATE",
                "Disposal cannot precede posted depreciation.",
            ));
        }
        let chart = self
            .accounts(actor, &Self::asset_account_ids(&asset))
            .await?;
        let mapped = self.ports.disposal_accounts(actor, &chart, input).await?;
        let category_of = |account_id: &str| {
            mapped
                .iter()
                .find(|row| row.id == account_id)
                .map(|row| row.category.as_str())
        };
        let proceeds_ok = amount == 0
            || input
                .proceeds_account_id
                .as_deref()
                .and_then(category_of)
                == Some("asset");
        if !matches!(category_of(&input.gain_account_id), Some("revenue" | "other_income"))
            || !matches!(
                category_of(&input.loss_account_id),
                Some("expense" | "other_expense")
            )
            || !proceeds_ok
        {
            return Err(error(
                FailureKind::InvalidInput,
                "ASSET_DISPOSAL_ACCOUNTS_INVALID",
                "Use same-chart asset proceeds, income gain and expense loss accounts.",
            ));
        }
        let policy_input = AssetPolicyDisposalInput {
            id: disposal_id.clone(),
            period_id: input.period_id.clone(),
            entry_date: input.entry_date.clone(),
            proceeds_minor: amount,
            gain_account_id: input.gain_account_id.clone(),
            loss_account_id: input.loss_account_id.clone(),
        };
        let policy = self
            .ports
            .prepare_policy_disposal(
                actor,
                id,
                &policy_input,
                key,
                PolicyDisposalStatus::Draft,
            )
            .await?;
        let result = json!({
            "id": disposal_id,
            "assetId": id,
            "status": "draft",
            "version": 1,
        });
        self.ports
            .commit_prepare_disposal(CommitPrepareDisposal {
                actor: actor.clone(),
                input: input.clone(),
                key: key.to_owned(),
                id: id.to_owned(),
                asset,
                disposal_id,
                proceeds_minor: amount,
                now: self.ports.now(),
                result,
                policy,
            })
            .await
    }

    pub async fn decide_asset_disposal(
        &self,
        actor: &AssetAccountingActor,
        disposal_id: &str,
        action: DisposalAction,
        input: &AssetDecisionInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let permission = match action {
            DisposalAction::Post => AssetPermission::Approve,
            DisposalAction::Cancel => AssetPermission::Write,
        };
        let actor = self.resources(actor, permission).await?;
        let ports = self.ports.clone();
        let actor_owned = actor.clone();
        let disposal_id_owned = disposal_id.to_owned();
        let input_owned = input.clone();
        let key_owned = key.to_owned();
        self.ports
            .transaction(
                &actor,
                Box::new(move || {
                    let service = AssetAccountingService {
                        ports: ports.clone(),
                    };
                    Box::pin(async move {
                        service
                            .decide_disposal_in_unit(
                                &actor_owned,
                                &disposal_id_owned,
                                action,
                                &input_owned,
                                &key_owned,
                            )
                            .await
                    })
                }),
            )
            .await
    }

    async fn decide_disposal_in_unit(
        &self,
        actor: &AssetAccountingActor,
        id: &str,
        action: DisposalAction,
        input: &AssetDecisionInput,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let operation = action.operation();
        let replay_input = serde_json::to_value(input).unwrap_or(Value::Null);
        if let Some(prior) = self
            .replay(actor, key, operation, id, &replay_input)
            .await?
        {
            return Ok(prior);
        }
        let disposal = self.ports.disposal(actor, id).await?.ok_or_else(|| {
            error(
                FailureKind::NotFound,
                "ASSET_DISPOSAL_NOT_FOUND",
                "Disposal not found.",
            )
        })?;
        check_version(disposal.version, input.expected_version)?;
        if disposal.status != "draft" {
            return Err(error(
                FailureKind::Conflict,
                "ASSET_DISPOSAL_FINAL",
                "This disposal was already decided.",
            ));
        }
        let asset = self.get_asset(actor, &disposal.asset_id).await?;
        check_version(asset.version, disposal.asset_version)?;
        if action == DisposalAction::Post && actor.same_person(&disposal.created_by) {
            return Err(error(
                FailureKind::Forbidden,
                "SELF_APPROVAL",
                "Another finance reviewer must post the disposal.",
            ));
        }
        self.ports.prepare_decision(actor, id, key, &asset, &disposal).await?;
        let mut journal_id: Option<String> = None;
        let mut secondary_journal_ids: Vec<String> = Vec::new();
        if action == DisposalAction::Post {
            if asset.status != "in_service"
                || asset.activation_journal_id.is_none()
                || asset.depreciation_account_id.is_none()
            {
                return Err(error(
                    FailureKind::Conflict,
                    "ASSET_NOT_RECOGNIZED",
                    "The current asset is unavailable for disposal.",
                ));
            }
            let book = asset.cost_minor - asset.accumulated_depreciation_minor;
            let gain = disposal.proceeds_minor - book;
            let chart = self
                .accounts(actor, &Self::asset_account_ids(&asset))
                .await?;
            let retained = self.ports.retained_policy_hash(actor, id).await?;
            let policy_input = AssetPolicyDisposalInput {
                id: id.to_owned(),
                period_id: disposal.period_id.clone(),
                entry_date: disposal.entry_date.clone(),
                proceeds_minor: disposal.proceeds_minor,
                gain_account_id: disposal.gain_account_id.clone(),
                loss_account_id: disposal.loss_account_id.clone(),
            };
            let policy = self
                .ports
                .prepare_policy_disposal(
                    actor,
                    &asset.id,
                    &policy_input,
                    key,
                    PolicyDisposalStatus::Posted,
                )
                .await?;
            if policy.hash != retained {
                return Err(error(
                    FailureKind::Conflict,
                    "ASSET_DISPOSAL_POLICY_CHANGED",
                    "Book carrying or policy evidence changed. Cancel and prepare a fresh disposal.",
                ));
            }
            secondary_journal_ids = policy.journal_ids.clone();
            let mut lines = vec![JournalPreparationLine {
                account_id: asset.account_id.clone(),
                debit: "0".to_owned(),
                credit: minor_to_decimal(asset.cost_minor),
                dimensions: policy.dimensions.clone(),
            }];
            if asset.accumulated_depreciation_minor > 0 {
                lines.push(JournalPreparationLine {
                    account_id: asset.depreciation_account_id.clone().unwrap_or_default(),
                    debit: minor_to_decimal(asset.accumulated_depreciation_minor),
                    credit: "0".to_owned(),
                    dimensions: policy.dimensions.clone(),
                });
            }
            if disposal.proceeds_minor > 0 {
                let proceeds_account =
                    disposal.proceeds_account_id.clone().ok_or_else(|| {
                        error(
                            FailureKind::InvalidInput,
                            "ASSET_DISPOSAL_ACCOUNTS_INVALID",
                            "Use same-chart asset proceeds, income gain and expense loss accounts.",
                        )
                    })?;
                lines.push(JournalPreparationLine {
                    account_id: proceeds_account,
                    debit: minor_to_decimal(disposal.proceeds_minor),
                    credit: "0".to_owned(),
                    dimensions: policy.dimensions.clone(),
                });
            }
            if gain > 0 {
                lines.push(JournalPreparationLine {
                    account_id: disposal.gain_account_id.clone(),
                    debit: "0".to_owned(),
                    credit: minor_to_decimal(gain),
                    dimensions: policy.dimensions.clone(),
                });
            } else if gain < 0 {
                lines.push(JournalPreparationLine {
                    account_id: disposal.loss_account_id.clone(),
                    debit: minor_to_decimal(-gain),
                    credit: "0".to_owned(),
                    dimensions: policy.dimensions.clone(),
                });
            }
            let journal = self
                .ports
                .prepare_journal(
                    actor,
                    &JournalPreparationInput {
                        chart_id: chart,
                        period_id: disposal.period_id.clone(),
                        entry_date: disposal.entry_date.clone(),
                        currency: asset.currency.clone(),
                        memo: format!("Disposal {}: {}", asset.asset_number, input.reason),
                        source_type: "asset_disposal".to_owned(),
                        source_id: id.to_owned(),
                        is_opening: false,
                        lines,
                    },
                    key,
                )
                .await?;
            journal_id = Some(journal.journal_id.clone());
            self.ports
                .prepare_money(
                    actor,
                    &money_snapshot(
                        "asset_disposal",
                        id,
                        "proceeds",
                        &disposal.entry_date,
                        &asset.currency,
                        disposal.proceeds_minor,
                    ),
                )
                .await?;
        }
        let posted = action == DisposalAction::Post;
        let result = json!({
            "id": id,
            "assetId": asset.id,
            "status": if posted { "posted" } else { "cancelled" },
            "version": disposal.version + 1,
            "journalId": journal_id,
            "secondaryJournalIds": secondary_journal_ids,
            "assetVersion": asset.version + i64::from(posted),
        });
        let combined_hash = {
            let value = json!({
                "disposal": serde_json::to_value(&disposal).unwrap_or(Value::Null),
                "asset": serde_json::to_value(&asset).unwrap_or(Value::Null),
                "input": serde_json::to_value(input).unwrap_or(Value::Null),
            });
            sha256_hex(&value.to_string())
        };
        self.ports
            .commit_disposal(CommitDisposal {
                actor: actor.clone(),
                input: input.clone(),
                key: key.to_owned(),
                id: id.to_owned(),
                action,
                operation,
                disposal,
                asset,
                journal_id,
                secondary_journal_ids,
                now: self.ports.now(),
                result,
                decision_id: self.ports.new_id(),
                decision_hash: combined_hash,
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::AssetAccountingActor;

    #[test]
    fn new_actor_carries_no_permissions() {
        let actor = AssetAccountingActor::new("user-1", "company-1");
        assert!(actor.permissions.is_empty());
        assert!(actor.person_user_ids.is_empty());
    }
}
