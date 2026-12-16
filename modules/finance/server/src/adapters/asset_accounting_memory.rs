//! In-memory `AssetAccountingPorts` for tests and owner-unit refereeing.
//!
//! This is a test double, not a Postgres adapter: `transaction` runs the
//! work directly and each commit mutates the store under a mutex. It proves
//! the application semantics (replay, guards, journal/money preparation and
//! commit effects) without a database; the composition owner replaces it
//! with serializable Postgres ports reusing the `collab_asset_*` owner-write
//! plans.
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::application::assets_accounting::{
    AssetAccountIds, AssetAccountingActor, AssetAccountingPorts, AssetPermission, AssetPortFuture,
    AssetWork, CommitActivate, CommitCancel, CommitCreate, CommitDepreciation, CommitDisposal,
    CommitEdit, CommitPrepareDisposal, DepreciationHistoryRow, DisposalAction,
    JournalPreparationInput, MoneySnapshotInput, PolicyDisposalStatus, PreparedJournal,
};
use crate::domain::assets_accounting::{
    Asset, AssetAccount, AssetDisposalInput, AssetPolicyDisposal, AssetPolicyDisposalInput,
    Disposal, DisposalAccount, changed,
};

#[derive(Default)]
struct MemoryInner {
    assets: BTreeMap<String, Asset>,
    disposals: BTreeMap<String, Disposal>,
    accounts: BTreeMap<String, AssetAccount>,
    secondary_charts: HashSet<String>,
    reviewed_policies: HashSet<String>,
    depreciation_history: BTreeMap<String, Vec<DepreciationHistoryRow>>,
    latest_depreciation: BTreeMap<String, String>,
    disposal_accounts: BTreeMap<String, DisposalAccount>,
    retained_policy_hashes: BTreeMap<String, Option<String>>,
    policy_disposals: BTreeMap<String, AssetPolicyDisposal>,
    replay: BTreeMap<(String, String, String), (String, Value)>,
    journals: Vec<JournalPreparationInput>,
    money: Vec<MoneySnapshotInput>,
    decisions: Vec<(String, String)>,
    ready_fails: bool,
}

fn fingerprint(key: &str, operation: &str, record_id: &str, input: &Value) -> String {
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

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// Configurable in-memory ports. Defaults: all permissions granted, fixed
/// clock, empty store. Tests seed accounts/assets/disposals directly.
pub struct InMemoryAssetAccountingPorts {
    inner: Mutex<MemoryInner>,
    permissions: Vec<AssetPermission>,
    now: i64,
    journal_counter: AtomicI64,
    id_counter: AtomicI64,
}

impl Default for InMemoryAssetAccountingPorts {
    fn default() -> Self {
        Self::new()
    }
}

impl InMemoryAssetAccountingPorts {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(MemoryInner::default()),
            permissions: vec![
                AssetPermission::Read,
                AssetPermission::Write,
                AssetPermission::Approve,
            ],
            now: 1_700_000_000_000,
            journal_counter: AtomicI64::new(0),
            id_counter: AtomicI64::new(0),
        }
    }

    pub fn with_permissions(permissions: Vec<AssetPermission>) -> Self {
        Self {
            permissions,
            ..Self::new()
        }
    }

    pub fn add_account(&self, account: AssetAccount) {
        self.inner
            .lock()
            .unwrap()
            .accounts
            .insert(account.id.clone(), account);
    }

    pub fn add_asset(&self, asset: Asset) {
        self.inner
            .lock()
            .unwrap()
            .assets
            .insert(asset.id.clone(), asset);
    }

    pub fn add_disposal(&self, disposal: Disposal) {
        self.inner
            .lock()
            .unwrap()
            .disposals
            .insert(disposal.id.clone(), disposal);
    }

    pub fn set_secondary_chart(&self, chart_id: &str) {
        self.inner
            .lock()
            .unwrap()
            .secondary_charts
            .insert(chart_id.to_owned());
    }

    pub fn set_reviewed_policy(&self, asset_id: &str) {
        self.inner
            .lock()
            .unwrap()
            .reviewed_policies
            .insert(asset_id.to_owned());
    }

    pub fn set_depreciation_history(&self, asset_id: &str, rows: Vec<DepreciationHistoryRow>) {
        self.inner
            .lock()
            .unwrap()
            .depreciation_history
            .insert(asset_id.to_owned(), rows);
    }

    pub fn set_latest_depreciation(&self, asset_id: &str, date: &str) {
        self.inner
            .lock()
            .unwrap()
            .latest_depreciation
            .insert(asset_id.to_owned(), date.to_owned());
    }

    pub fn add_disposal_account(&self, account: DisposalAccount) {
        self.inner
            .lock()
            .unwrap()
            .disposal_accounts
            .insert(account.id.clone(), account);
    }

    pub fn set_retained_policy_hash(&self, disposal_id: &str, hash: Option<String>) {
        self.inner
            .lock()
            .unwrap()
            .retained_policy_hashes
            .insert(disposal_id.to_owned(), hash);
    }

    pub fn set_policy_disposal(&self, id: &str, policy: AssetPolicyDisposal) {
        self.inner
            .lock()
            .unwrap()
            .policy_disposals
            .insert(id.to_owned(), policy);
    }

    pub fn set_ready_fails(&self, fails: bool) {
        self.inner.lock().unwrap().ready_fails = fails;
    }

    pub fn asset(&self, id: &str) -> Option<Asset> {
        self.inner.lock().unwrap().assets.get(id).cloned()
    }

    pub fn disposal(&self, id: &str) -> Option<Disposal> {
        self.inner.lock().unwrap().disposals.get(id).cloned()
    }

    pub fn journals(&self) -> Vec<JournalPreparationInput> {
        self.inner.lock().unwrap().journals.clone()
    }

    pub fn money(&self) -> Vec<MoneySnapshotInput> {
        self.inner.lock().unwrap().money.clone()
    }

    pub fn decisions(&self) -> Vec<(String, String)> {
        self.inner.lock().unwrap().decisions.clone()
    }

    fn record_replay(
        inner: &mut MemoryInner,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &Value,
        result: &Value,
    ) {
        inner.replay.insert(
            (key.to_owned(), operation.to_owned(), record_id.to_owned()),
            (
                fingerprint(key, operation, record_id, input),
                result.clone(),
            ),
        );
    }

    fn guard_asset(inner: &MemoryInner, asset: &Asset) -> Result<(), BusinessError> {
        match inner.assets.get(&asset.id) {
            Some(current) if current.version == asset.version => Ok(()),
            _ => Err(changed()),
        }
    }
}

impl AssetAccountingPorts for InMemoryAssetAccountingPorts {
    fn require(
        &self,
        actor: &AssetAccountingActor,
        permission: AssetPermission,
    ) -> Result<AssetAccountingActor, BusinessError> {
        if self.permissions.contains(&permission) {
            Ok(actor.clone())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Finance permission is required.",
            ))
        }
    }

    fn ready<'a>(&'a self, _actor: &'a AssetAccountingActor) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            if self.inner.lock().unwrap().ready_fails {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "READY_FAILED",
                    "The owner unit is not ready.",
                ))
            } else {
                Ok(())
            }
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
        self.now
    }

    fn new_id(&self) -> String {
        let next = self.id_counter.fetch_add(1, Ordering::SeqCst) + 1;
        format!("00000000-0000-4000-8000-{next:012}")
    }

    fn replay<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> AssetPortFuture<'a, Option<Value>> {
        Box::pin(async move {
            let inner = self.inner.lock().unwrap();
            let lookup = (key.to_owned(), operation.to_owned(), record_id.to_owned());
            match inner.replay.get(&lookup) {
                None => Ok(None),
                Some((stored, result))
                    if *stored == fingerprint(key, operation, record_id, input) =>
                {
                    Ok(Some(result.clone()))
                }
                Some(_) => Err(conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                )),
            }
        })
    }

    fn asset<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        id: &'a str,
    ) -> AssetPortFuture<'a, Option<Asset>> {
        Box::pin(async move { Ok(self.inner.lock().unwrap().assets.get(id).cloned()) })
    }

    fn account_rows<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        ids: &'a AssetAccountIds,
    ) -> AssetPortFuture<'a, Vec<AssetAccount>> {
        Box::pin(async move {
            let inner = self.inner.lock().unwrap();
            let wanted = [
                Some(ids.cost.as_str()),
                ids.accumulated.as_deref(),
                ids.expense.as_deref(),
            ];
            Ok(wanted
                .into_iter()
                .flatten()
                .filter_map(|id| inner.accounts.get(id).cloned())
                .collect())
        })
    }

    fn secondary_chart<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        chart_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            Ok(self
                .inner
                .lock()
                .unwrap()
                .secondary_charts
                .contains(chart_id))
        })
    }

    fn reviewed_policy<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            Ok(self
                .inner
                .lock()
                .unwrap()
                .reviewed_policies
                .contains(asset_id))
        })
    }

    fn pending_disposal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        Box::pin(async move {
            let inner = self.inner.lock().unwrap();
            Ok(inner
                .disposals
                .values()
                .any(|row| row.asset_id == asset_id && row.status == "draft"))
        })
    }

    fn depreciation_history<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, Vec<DepreciationHistoryRow>> {
        Box::pin(async move {
            Ok(self
                .inner
                .lock()
                .unwrap()
                .depreciation_history
                .get(asset_id)
                .cloned()
                .unwrap_or_default())
        })
    }

    fn latest_depreciation<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        asset_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>> {
        Box::pin(async move {
            Ok(self
                .inner
                .lock()
                .unwrap()
                .latest_depreciation
                .get(asset_id)
                .cloned())
        })
    }

    fn disposal_accounts<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _chart_id: &'a str,
        input: &'a AssetDisposalInput,
    ) -> AssetPortFuture<'a, Vec<DisposalAccount>> {
        Box::pin(async move {
            let inner = self.inner.lock().unwrap();
            let wanted = [
                input.proceeds_account_id.as_deref(),
                Some(input.gain_account_id.as_str()),
                Some(input.loss_account_id.as_str()),
            ];
            Ok(wanted
                .into_iter()
                .flatten()
                .filter_map(|id| inner.disposal_accounts.get(id).cloned())
                .collect())
        })
    }

    fn disposal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        id: &'a str,
    ) -> AssetPortFuture<'a, Option<Disposal>> {
        Box::pin(async move { Ok(self.inner.lock().unwrap().disposals.get(id).cloned()) })
    }

    fn retained_policy_hash<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        disposal_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>> {
        Box::pin(async move {
            Ok(self
                .inner
                .lock()
                .unwrap()
                .retained_policy_hashes
                .get(disposal_id)
                .cloned()
                .unwrap_or_default())
        })
    }

    fn prepare_policy_disposal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _asset_id: &'a str,
        input: &'a AssetPolicyDisposalInput,
        _key: &'a str,
        _status: PolicyDisposalStatus,
    ) -> AssetPortFuture<'a, AssetPolicyDisposal> {
        Box::pin(async move {
            Ok(self
                .inner
                .lock()
                .unwrap()
                .policy_disposals
                .get(&input.id)
                .cloned()
                .unwrap_or_default())
        })
    }

    fn prepare_journal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        input: &'a JournalPreparationInput,
        key: &'a str,
    ) -> AssetPortFuture<'a, PreparedJournal> {
        Box::pin(async move {
            self.inner.lock().unwrap().journals.push(input.clone());
            let next = self.journal_counter.fetch_add(1, Ordering::SeqCst) + 1;
            let journal_id = if next == 1 {
                format!("journal-{key}")
            } else {
                format!("journal-{key}-{next}")
            };
            Ok(PreparedJournal { journal_id })
        })
    }

    fn prepare_money<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        input: &'a MoneySnapshotInput,
    ) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            self.inner.lock().unwrap().money.push(input.clone());
            Ok(())
        })
    }

    fn prepare_decision<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        disposal_id: &'a str,
        _key: &'a str,
        asset: &'a Asset,
        disposal: &'a Disposal,
    ) -> AssetPortFuture<'a, ()> {
        Box::pin(async move {
            let inner = self.inner.lock().unwrap();
            Self::guard_asset(&inner, asset)?;
            match inner.disposals.get(disposal_id) {
                Some(current) if current.version == disposal.version => Ok(()),
                _ => Err(changed()),
            }
        })
    }

    fn commit_create<'a>(&'a self, facts: CommitCreate) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut inner = self.inner.lock().unwrap();
            if inner.assets.contains_key(&facts.id) {
                return Err(changed());
            }
            inner.assets.insert(
                facts.id.clone(),
                Asset {
                    id: facts.id.clone(),
                    company_id: facts.actor.company_id.clone(),
                    asset_number: facts.input.asset_number.clone(),
                    name: facts.input.name.clone(),
                    account_id: facts.input.account_id.clone(),
                    depreciation_account_id: facts.input.depreciation_account_id.clone(),
                    depreciation_expense_account_id: facts
                        .input
                        .depreciation_expense_account_id
                        .clone(),
                    currency: facts.input.currency.clone(),
                    cost_minor: facts.cost_minor,
                    residual_minor: facts.residual_minor,
                    useful_life_months: facts.input.useful_life_months,
                    in_service_date: facts.input.in_service_date.clone(),
                    accumulated_depreciation_minor: 0,
                    activation_journal_id: None,
                    status: "draft".to_owned(),
                    created_by: facts.actor.user_id.clone(),
                    version: 1,
                },
            );
            let input = serde_json::to_value(&facts.input).unwrap_or(Value::Null);
            Self::record_replay(
                &mut inner,
                &facts.key,
                "finance.asset.create",
                &facts.id,
                &input,
                &facts.result,
            );
            Ok(facts.result)
        })
    }

    fn commit_edit<'a>(&'a self, facts: CommitEdit) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut inner = self.inner.lock().unwrap();
            Self::guard_asset(&inner, &facts.asset)?;
            let asset_input = facts.input.asset_input();
            if let Some(current) = inner.assets.get_mut(&facts.id) {
                current.asset_number = asset_input.asset_number;
                current.name = asset_input.name;
                current.account_id = asset_input.account_id;
                current.depreciation_account_id = asset_input.depreciation_account_id;
                current.depreciation_expense_account_id =
                    asset_input.depreciation_expense_account_id;
                current.currency = asset_input.currency;
                current.cost_minor = facts.cost_minor;
                current.residual_minor = facts.residual_minor;
                current.useful_life_months = asset_input.useful_life_months;
                current.in_service_date = asset_input.in_service_date;
                current.version = facts.next;
            }
            let input = serde_json::to_value(&facts.input).unwrap_or(Value::Null);
            Self::record_replay(
                &mut inner,
                &facts.key,
                "finance.asset.edit",
                &facts.id,
                &input,
                &facts.result,
            );
            Ok(facts.result)
        })
    }

    fn commit_cancel<'a>(&'a self, facts: CommitCancel) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut inner = self.inner.lock().unwrap();
            Self::guard_asset(&inner, &facts.asset)?;
            let version = facts
                .result
                .get("version")
                .and_then(Value::as_i64)
                .unwrap_or(facts.asset.version + 1);
            if let Some(current) = inner.assets.get_mut(&facts.id) {
                current.status = "retired".to_owned();
                current.version = version;
            }
            let input = serde_json::to_value(&facts.input).unwrap_or(Value::Null);
            Self::record_replay(
                &mut inner,
                &facts.key,
                "finance.asset.cancel",
                &facts.id,
                &input,
                &facts.result,
            );
            Ok(facts.result)
        })
    }

    fn commit_activate<'a>(&'a self, facts: CommitActivate) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut inner = self.inner.lock().unwrap();
            Self::guard_asset(&inner, &facts.asset)?;
            if let Some(current) = inner.assets.get_mut(&facts.id) {
                current.status = "in_service".to_owned();
                current.activation_journal_id = Some(facts.journal_id.clone());
                current.version = facts.next;
            }
            inner
                .decisions
                .push((facts.decision_id.clone(), "activate".to_owned()));
            let input = serde_json::to_value(&facts.input).unwrap_or(Value::Null);
            Self::record_replay(
                &mut inner,
                &facts.key,
                "finance.asset.activate",
                &facts.id,
                &input,
                &facts.result,
            );
            Ok(facts.result)
        })
    }

    fn commit_depreciation<'a>(&'a self, facts: CommitDepreciation) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut inner = self.inner.lock().unwrap();
            Self::guard_asset(&inner, &facts.asset)?;
            if let Some(current) = inner.assets.get_mut(&facts.id) {
                current.accumulated_depreciation_minor = facts.target_minor;
                current.version = facts.next;
            }
            inner
                .depreciation_history
                .entry(facts.id.clone())
                .or_default()
                .push(DepreciationHistoryRow {
                    ordinal: facts.index + 1,
                    amount_minor: facts.amount_minor,
                });
            inner
                .latest_depreciation
                .insert(facts.id.clone(), facts.input.entry_date.clone());
            let input = serde_json::to_value(&facts.input).unwrap_or(Value::Null);
            Self::record_replay(
                &mut inner,
                &facts.key,
                "finance.asset.depreciate",
                &facts.id,
                &input,
                &facts.result,
            );
            Ok(facts.result)
        })
    }

    fn commit_prepare_disposal<'a>(
        &'a self,
        facts: CommitPrepareDisposal,
    ) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut inner = self.inner.lock().unwrap();
            Self::guard_asset(&inner, &facts.asset)?;
            if inner.disposals.contains_key(&facts.disposal_id) {
                return Err(changed());
            }
            inner.disposals.insert(
                facts.disposal_id.clone(),
                Disposal {
                    id: facts.disposal_id.clone(),
                    asset_id: facts.id.clone(),
                    company_id: facts.actor.company_id.clone(),
                    asset_version: facts.asset.version,
                    period_id: facts.input.period_id.clone(),
                    entry_date: facts.input.entry_date.clone(),
                    proceeds_minor: facts.proceeds_minor,
                    proceeds_account_id: facts.input.proceeds_account_id.clone(),
                    gain_account_id: facts.input.gain_account_id.clone(),
                    loss_account_id: facts.input.loss_account_id.clone(),
                    status: "draft".to_owned(),
                    created_by: facts.actor.user_id.clone(),
                    version: 1,
                },
            );
            let input = serde_json::to_value(&facts.input).unwrap_or(Value::Null);
            Self::record_replay(
                &mut inner,
                &facts.key,
                "finance.asset.disposal.prepare",
                &facts.disposal_id,
                &input,
                &facts.result,
            );
            Ok(facts.result)
        })
    }

    fn commit_disposal<'a>(&'a self, facts: CommitDisposal) -> AssetPortFuture<'a, Value> {
        Box::pin(async move {
            let mut inner = self.inner.lock().unwrap();
            Self::guard_asset(&inner, &facts.asset)?;
            match inner.disposals.get(&facts.id) {
                Some(current) if current.version == facts.disposal.version => {}
                _ => return Err(changed()),
            }
            let version = facts
                .result
                .get("version")
                .and_then(Value::as_i64)
                .unwrap_or(facts.disposal.version + 1);
            let posted = facts.action == DisposalAction::Post;
            if let Some(current) = inner.disposals.get_mut(&facts.id) {
                current.status = if posted { "posted" } else { "cancelled" }.to_owned();
                current.version = version;
            }
            if posted && let Some(current) = inner.assets.get_mut(&facts.asset.id) {
                current.status = "retired".to_owned();
                current.version += 1;
            }
            inner
                .decisions
                .push((facts.decision_id.clone(), facts.action.as_str().to_owned()));
            let input = serde_json::to_value(&facts.input).unwrap_or(Value::Null);
            Self::record_replay(
                &mut inner,
                &facts.key,
                facts.operation,
                &facts.id,
                &input,
                &facts.result,
            );
            Ok(facts.result)
        })
    }
}
