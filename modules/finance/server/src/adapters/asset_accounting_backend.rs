//! `AssetAccountingBackend` adapter for the Finance asset accounting unit.
//!
//! Implements the port defined by the Assets owner at
//! `modules/assets/server/src/adapters/asset_accounting_http.rs:139`
//! (re-exported through `erpx_assets_server::public::asset_accounting_http`).
//! Transport facts (Host/Holding/Company/Origin/Idempotency-Key) were already
//! proven by the Assets router; this adapter parses and validates the strict
//! command body, mints the actor through the authority port, and runs the
//! command inside the serializable owner unit exposed by the ports. The
//! Company is always the registered target Company from the request; the
//! body can never supply it.
use std::sync::Arc;

use erpx_assets_server::public::asset_accounting_http::{
    ASSETS_ACCOUNTING_UNAVAILABLE_CODE, ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE, AccountingCommand,
    AssetAccountingBackend, AssetAccountingCommandRequest, AssetAccountingFuture, DisposalDecision,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::application::assets_accounting::{
    AssetAccountingActor, AssetAccountingAuthorityPort, AssetAccountingPorts,
    AssetAccountingService, AssetPortFuture, AssetPostingPrerequisitePort, DisposalAction,
};
use crate::domain::assets_accounting::{
    AssetActivationInput, AssetDecisionInput, AssetDisposalInput, AssetEditInput, AssetInput,
    invalid_input, validate_activation_input, validate_asset_edit_input, validate_asset_input,
    validate_decision_input, validate_disposal_input,
};
use crate::domain::assets_posting_setup::{AssetPostingSetupKind, validate_setup_request};

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
        ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
    )
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, BusinessError> {
    serde_json::from_slice(body).map_err(|_| invalid_input())
}

/// Finance owner backend for the nine Assets accounting POST commands.
/// Compose with real authority/ports/prerequisite adapters, or use
/// [`FinanceAssetAccountingBackend::fail_closed`] until the Postgres owner
/// ports are wired by the composition owner.
pub struct FinanceAssetAccountingBackend {
    authority: Arc<dyn AssetAccountingAuthorityPort>,
    ports: Arc<dyn AssetAccountingPorts>,
    prerequisites: Arc<dyn AssetPostingPrerequisitePort>,
}

impl FinanceAssetAccountingBackend {
    pub fn new(
        authority: Arc<dyn AssetAccountingAuthorityPort>,
        ports: Arc<dyn AssetAccountingPorts>,
        prerequisites: Arc<dyn AssetPostingPrerequisitePort>,
    ) -> Self {
        Self {
            authority,
            ports,
            prerequisites,
        }
    }

    /// Every command fails closed with `503 ASSETS_ACCOUNTING_UNAVAILABLE`
    /// before any body is trusted or any port runs.
    pub fn fail_closed() -> Self {
        Self {
            authority: Arc::new(UnavailableAssetAccountingAuthority),
            ports: Arc::new(UnavailableAssetAccountingPorts),
            prerequisites: Arc::new(UnavailableAssetPostingPrerequisites),
        }
    }

    fn service(&self) -> Arc<AssetAccountingService> {
        Arc::new(AssetAccountingService::new(self.ports.clone()))
    }
}

impl AssetAccountingBackend for FinanceAssetAccountingBackend {
    fn command<'a>(
        &'a self,
        request: AssetAccountingCommandRequest<'a>,
    ) -> AssetAccountingFuture<'a, Value> {
        Box::pin(async move {
            let key = request.key.as_str().to_owned();
            match request.command {
                AccountingCommand::CreateChart
                | AccountingCommand::CreateAccount
                | AccountingCommand::CreatePeriod
                | AccountingCommand::ConfirmRate => {
                    let kind = match request.command {
                        AccountingCommand::CreateChart => AssetPostingSetupKind::Chart,
                        AccountingCommand::CreateAccount => AssetPostingSetupKind::Account,
                        AccountingCommand::CreatePeriod => AssetPostingSetupKind::Period,
                        _ => AssetPostingSetupKind::Rate,
                    };
                    let raw: Value = parse(request.body)?;
                    let setup = validate_setup_request(kind, &raw)?;
                    let actor = self
                        .authority
                        .actor(request.company, request.headers)
                        .await?;
                    let prerequisites = self.prerequisites.clone();
                    let ports = self.ports.clone();
                    let actor_owned = actor.clone();
                    return ports
                        .transaction(
                            &actor,
                            Box::new(move || {
                                let prerequisites = prerequisites.clone();
                                Box::pin(async move {
                                    prerequisites.confirm(&actor_owned, &setup, &key).await
                                })
                            }),
                        )
                        .await;
                }
                _ => {}
            }
            let actor = self
                .authority
                .actor(request.company, request.headers)
                .await?;
            let service = self.service();
            let ports = self.ports.clone();
            let command = request.command.clone();
            let body = request.body.to_owned();
            let actor_owned = actor.clone();
            ports
                .transaction(
                    &actor,
                    Box::new(move || {
                        let service = service.clone();
                        Box::pin(async move {
                            dispatch_asset_command(&service, &actor_owned, &command, &body, &key)
                                .await
                        })
                    }),
                )
                .await
        })
    }
}

async fn dispatch_asset_command(
    service: &AssetAccountingService,
    actor: &AssetAccountingActor,
    command: &AccountingCommand,
    body: &[u8],
    key: &str,
) -> Result<Value, BusinessError> {
    match command {
        AccountingCommand::Create => {
            let mut input: AssetInput = parse(body)?;
            validate_asset_input(&mut input)?;
            let mut result = service.create_asset(actor, &input, key).await?;
            match result.as_object_mut() {
                Some(object) => {
                    object.insert(
                        "companyId".to_owned(),
                        Value::String(actor.company_id.clone()),
                    );
                }
                None => return Err(unavailable()),
            }
            Ok(result)
        }
        AccountingCommand::Edit(id) => {
            let mut input: AssetEditInput = parse(body)?;
            validate_asset_edit_input(&mut input)?;
            let mut result = service.edit_asset(actor, id, &input, key).await?;
            match result.as_object_mut() {
                Some(object) => {
                    object.insert(
                        "companyId".to_owned(),
                        Value::String(actor.company_id.clone()),
                    );
                }
                None => return Err(unavailable()),
            }
            Ok(result)
        }
        AccountingCommand::Cancel(id) => {
            let input: AssetDecisionInput = parse(body)?;
            validate_decision_input(&input)?;
            let mut result = service.cancel_draft_asset(actor, id, &input, key).await?;
            match result.as_object_mut() {
                Some(object) => {
                    object.insert(
                        "companyId".to_owned(),
                        Value::String(actor.company_id.clone()),
                    );
                }
                None => return Err(unavailable()),
            }
            Ok(result)
        }
        AccountingCommand::Recognize(id) => {
            let input: AssetActivationInput = parse(body)?;
            validate_activation_input(&input)?;
            let mut result = service.activate_asset(actor, id, &input, key).await?;
            match result.as_object_mut() {
                Some(object) => {
                    object.insert(
                        "companyId".to_owned(),
                        Value::String(actor.company_id.clone()),
                    );
                }
                None => return Err(unavailable()),
            }
            Ok(result)
        }
        AccountingCommand::PrepareDisposal(id) => {
            let input: AssetDisposalInput = parse(body)?;
            validate_disposal_input(&input)?;
            let mut result = service.prepare_asset_disposal(actor, id, &input, key).await?;
            match result.as_object_mut() {
                Some(object) => {
                    object.insert(
                        "companyId".to_owned(),
                        Value::String(actor.company_id.clone()),
                    );
                }
                None => return Err(unavailable()),
            }
            Ok(result)
        }
        AccountingCommand::DecideDisposal {
            disposal_id,
            decision,
        } => {
            let input: AssetDecisionInput = parse(body)?;
            validate_decision_input(&input)?;
            let action = match decision {
                DisposalDecision::Post => DisposalAction::Post,
                DisposalDecision::Cancel => DisposalAction::Cancel,
            };
            let mut result = service
                .decide_asset_disposal(actor, disposal_id, action, &input, key)
                .await?;
            match result.as_object_mut() {
                Some(object) => {
                    object.insert(
                        "companyId".to_owned(),
                        Value::String(actor.company_id.clone()),
                    );
                }
                None => return Err(unavailable()),
            }
            Ok(result)
        }
        AccountingCommand::CreateChart
        | AccountingCommand::CreateAccount
        | AccountingCommand::CreatePeriod
        | AccountingCommand::ConfirmRate => Err(unavailable()),
    }
}

/// Fail-closed authority: no session, no actor, no command.
pub struct UnavailableAssetAccountingAuthority;

impl AssetAccountingAuthorityPort for UnavailableAssetAccountingAuthority {
    fn actor<'a>(
        &'a self,
        _company: &'a str,
        _headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> AssetPortFuture<'a, AssetAccountingActor> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Fail-closed prerequisites: chart/account/period/rate setup persistence is
/// the configuration owner unit, not yet wired into this backend.
pub struct UnavailableAssetPostingPrerequisites;

impl AssetPostingPrerequisitePort for UnavailableAssetPostingPrerequisites {
    fn confirm<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _request: &'a crate::domain::assets_posting_setup::AssetPostingSetupRequest,
        _key: &'a str,
    ) -> AssetPortFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Fail-closed owner ports: the serializable transaction never opens, so no
/// replay lookup, journal preparation or commit can run.
pub struct UnavailableAssetAccountingPorts;

macro_rules! unavailable_future {
    () => {
        Box::pin(async move { Err(unavailable()) })
    };
}

impl AssetAccountingPorts for UnavailableAssetAccountingPorts {
    fn require(
        &self,
        _actor: &AssetAccountingActor,
        _permission: crate::application::assets_accounting::AssetPermission,
    ) -> Result<AssetAccountingActor, BusinessError> {
        Err(unavailable())
    }

    fn ready<'a>(&'a self, _actor: &'a AssetAccountingActor) -> AssetPortFuture<'a, ()> {
        unavailable_future!()
    }

    fn transaction<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _work: crate::application::assets_accounting::AssetWork<'a>,
    ) -> AssetPortFuture<'a, Value> {
        unavailable_future!()
    }

    fn now(&self) -> i64 {
        0
    }

    fn new_id(&self) -> String {
        "unavailable".to_owned()
    }

    fn replay<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _key: &'a str,
        _operation: &'a str,
        _record_id: &'a str,
        _input: &'a Value,
    ) -> AssetPortFuture<'a, Option<Value>> {
        unavailable_future!()
    }

    fn asset<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _id: &'a str,
    ) -> AssetPortFuture<'a, Option<crate::domain::assets_accounting::Asset>> {
        unavailable_future!()
    }

    fn account_rows<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _ids: &'a crate::application::assets_accounting::AssetAccountIds,
    ) -> AssetPortFuture<'a, Vec<crate::domain::assets_accounting::AssetAccount>> {
        unavailable_future!()
    }

    fn secondary_chart<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _chart_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        unavailable_future!()
    }

    fn reviewed_policy<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        unavailable_future!()
    }

    fn pending_disposal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _asset_id: &'a str,
    ) -> AssetPortFuture<'a, bool> {
        unavailable_future!()
    }

    fn depreciation_history<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _asset_id: &'a str,
    ) -> AssetPortFuture<'a, Vec<crate::application::assets_accounting::DepreciationHistoryRow>>
    {
        unavailable_future!()
    }

    fn latest_depreciation<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _asset_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>> {
        unavailable_future!()
    }

    fn disposal_accounts<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _chart_id: &'a str,
        _input: &'a AssetDisposalInput,
    ) -> AssetPortFuture<'a, Vec<crate::domain::assets_accounting::DisposalAccount>> {
        unavailable_future!()
    }

    fn disposal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _id: &'a str,
    ) -> AssetPortFuture<'a, Option<crate::domain::assets_accounting::Disposal>> {
        unavailable_future!()
    }

    fn retained_policy_hash<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _disposal_id: &'a str,
    ) -> AssetPortFuture<'a, Option<String>> {
        unavailable_future!()
    }

    fn prepare_policy_disposal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _asset_id: &'a str,
        _input: &'a crate::domain::assets_accounting::AssetPolicyDisposalInput,
        _key: &'a str,
        _status: crate::application::assets_accounting::PolicyDisposalStatus,
    ) -> AssetPortFuture<'a, crate::domain::assets_accounting::AssetPolicyDisposal> {
        unavailable_future!()
    }

    fn prepare_journal<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _input: &'a crate::application::assets_accounting::JournalPreparationInput,
        _key: &'a str,
    ) -> AssetPortFuture<'a, crate::application::assets_accounting::PreparedJournal> {
        unavailable_future!()
    }

    fn prepare_money<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _input: &'a crate::application::assets_accounting::MoneySnapshotInput,
    ) -> AssetPortFuture<'a, ()> {
        unavailable_future!()
    }

    fn prepare_decision<'a>(
        &'a self,
        _actor: &'a AssetAccountingActor,
        _disposal_id: &'a str,
        _key: &'a str,
        _asset: &'a crate::domain::assets_accounting::Asset,
        _disposal: &'a crate::domain::assets_accounting::Disposal,
    ) -> AssetPortFuture<'a, ()> {
        unavailable_future!()
    }

    fn commit_create<'a>(
        &'a self,
        _facts: crate::application::assets_accounting::CommitCreate,
    ) -> AssetPortFuture<'a, Value> {
        unavailable_future!()
    }

    fn commit_edit<'a>(
        &'a self,
        _facts: crate::application::assets_accounting::CommitEdit,
    ) -> AssetPortFuture<'a, Value> {
        unavailable_future!()
    }

    fn commit_cancel<'a>(
        &'a self,
        _facts: crate::application::assets_accounting::CommitCancel,
    ) -> AssetPortFuture<'a, Value> {
        unavailable_future!()
    }

    fn commit_activate<'a>(
        &'a self,
        _facts: crate::application::assets_accounting::CommitActivate,
    ) -> AssetPortFuture<'a, Value> {
        unavailable_future!()
    }

    fn commit_depreciation<'a>(
        &'a self,
        _facts: crate::application::assets_accounting::CommitDepreciation,
    ) -> AssetPortFuture<'a, Value> {
        unavailable_future!()
    }

    fn commit_prepare_disposal<'a>(
        &'a self,
        _facts: crate::application::assets_accounting::CommitPrepareDisposal,
    ) -> AssetPortFuture<'a, Value> {
        unavailable_future!()
    }

    fn commit_disposal<'a>(
        &'a self,
        _facts: crate::application::assets_accounting::CommitDisposal,
    ) -> AssetPortFuture<'a, Value> {
        unavailable_future!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::asset_accounting_memory::InMemoryAssetAccountingPorts;
    use crate::application::assets_accounting::{
        AssetAccountingAuthorityPort, AssetPermission, AssetPortFuture, DepreciationHistoryRow,
    };
    use crate::domain::assets_accounting::{
        Asset, AssetAccount, AssetDepreciationInput, AssetPolicyDisposal, Disposal, DisposalAccount,
    };
    use crate::domain::assets_posting_setup::AssetPostingSetupRequest;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_shared_server::public::CommandKey;
    use serde_json::json;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    struct StaticAuthority {
        actor: AssetAccountingActor,
    }

    impl AssetAccountingAuthorityPort for StaticAuthority {
        fn actor<'a>(
            &'a self,
            _company: &'a str,
            _headers: &'a HeaderMap,
        ) -> AssetPortFuture<'a, AssetAccountingActor> {
            Box::pin(async move { Ok(self.actor.clone()) })
        }
    }

    #[derive(Default)]
    struct RecordingPrerequisites {
        seen: Mutex<Vec<AssetPostingSetupRequest>>,
    }

    impl AssetPostingPrerequisitePort for RecordingPrerequisites {
        fn confirm<'a>(
            &'a self,
            _actor: &'a AssetAccountingActor,
            request: &'a AssetPostingSetupRequest,
            _key: &'a str,
        ) -> AssetPortFuture<'a, Value> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(request.clone());
                Ok(json!({"id": "setup-1", "kind": match request.kind {
                    crate::domain::assets_posting_setup::AssetPostingSetupKind::Chart => "chart",
                    crate::domain::assets_posting_setup::AssetPostingSetupKind::Account => "account",
                    crate::domain::assets_posting_setup::AssetPostingSetupKind::Period => "period",
                    crate::domain::assets_posting_setup::AssetPostingSetupKind::Rate => "rate",
                }}))
            })
        }
    }

    fn account(id: &str, category: &str) -> AssetAccount {
        AssetAccount {
            id: id.to_owned(),
            chart_id: "chart-1".to_owned(),
            category: category.to_owned(),
        }
    }

    fn seeded_memory() -> Arc<InMemoryAssetAccountingPorts> {
        let memory = Arc::new(InMemoryAssetAccountingPorts::new());
        for row in [
            account("cost-acct", "asset"),
            account("acc-acct", "asset"),
            account("exp-acct", "expense"),
            account("offset-acct", "liability"),
            account("bank-acct", "asset"),
            account("gain-acct", "revenue"),
            account("loss-acct", "expense"),
        ] {
            memory.add_account(row);
        }
        for row in [
            DisposalAccount {
                id: "bank-acct".into(),
                category: "asset".into(),
            },
            DisposalAccount {
                id: "gain-acct".into(),
                category: "revenue".into(),
            },
            DisposalAccount {
                id: "loss-acct".into(),
                category: "expense".into(),
            },
        ] {
            memory.add_disposal_account(row);
        }
        memory
    }

    fn actor(user_id: &str) -> AssetAccountingActor {
        AssetAccountingActor::new(user_id, "acme:co")
    }

    fn backend(
        memory: &Arc<InMemoryAssetAccountingPorts>,
        user_id: &str,
    ) -> FinanceAssetAccountingBackend {
        let ports: Arc<dyn AssetAccountingPorts> = memory.clone();
        FinanceAssetAccountingBackend::new(
            Arc::new(StaticAuthority {
                actor: actor(user_id),
            }),
            ports,
            Arc::new(RecordingPrerequisites::default()),
        )
    }

    async fn call(
        backend: &FinanceAssetAccountingBackend,
        command: &AccountingCommand,
        body: &str,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let headers = HeaderMap::new();
        let command_key = CommandKey::new(key).unwrap();
        backend
            .command(AssetAccountingCommandRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                company: "acme:co",
                headers: &headers,
                command,
                body: body.as_bytes(),
                key: &command_key,
            })
            .await
    }

    fn seeded_asset(id: &str, status: &str, created_by: &str, version: i64) -> Asset {
        Asset {
            id: id.to_owned(),
            company_id: "acme:co".to_owned(),
            asset_number: "A-1".to_owned(),
            name: "Pump".to_owned(),
            account_id: "cost-acct".to_owned(),
            depreciation_account_id: Some("acc-acct".to_owned()),
            depreciation_expense_account_id: Some("exp-acct".to_owned()),
            currency: "USD".to_owned(),
            cost_minor: 120_000,
            residual_minor: 0,
            useful_life_months: 12,
            in_service_date: "2026-01-15".to_owned(),
            accumulated_depreciation_minor: 0,
            activation_journal_id: if status == "draft" {
                None
            } else {
                Some("journal-0".to_owned())
            },
            status: status.to_owned(),
            created_by: created_by.to_owned(),
            version,
        }
    }

    fn create_body() -> Value {
        json!({
            "assetNumber": "A-1",
            "name": "Pump",
            "accountId": "cost-acct",
            "depreciationAccountId": "acc-acct",
            "depreciationExpenseAccountId": "exp-acct",
            "currency": "usd",
            "cost": "1200.00",
            "residual": "0",
            "usefulLifeMonths": 12,
            "inServiceDate": "2026-01-15",
        })
    }

    #[tokio::test]
    async fn lifecycle_create_edit_recognize_depreciate_dispose() {
        let memory = seeded_memory();
        let creator = backend(&memory, "user-creator");
        let reviewer = backend(&memory, "user-reviewer");
        let create_body_str = create_body().to_string();

        let created = call(
            &creator,
            &AccountingCommand::Create,
            &create_body_str,
            "key-000001",
        )
        .await
        .unwrap();
        assert_eq!(
            created,
            json!({"id": "asset-key-000001", "status": "draft", "version": 1, "cost": "1200.00", "companyId": "acme:co"})
        );
        // Exact replay returns the stored result without a second asset.
        let replayed = call(
            &creator,
            &AccountingCommand::Create,
            &create_body_str,
            "key-000001",
        )
        .await
        .unwrap();
        assert_eq!(replayed, created);
        assert_eq!(InMemoryAssetAccountingPorts::asset(&*memory, "asset-key-000001").unwrap().version, 1);
        // Same key, different request: idempotency conflict.
        let mut changed = create_body();
        changed["name"] = json!("Other pump");
        let error = call(
            &creator,
            &AccountingCommand::Create,
            &changed.to_string(),
            "key-000001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");

        // Edit with the current version, then a stale edit conflicts.
        let mut edit = create_body();
        edit["expectedVersion"] = json!(1);
        edit["reason"] = json!("correct the name");
        let edited = call(
            &creator,
            &AccountingCommand::Edit("asset-key-000001".into()),
            &edit.to_string(),
            "key-000002",
        )
        .await
        .unwrap();
        assert_eq!(edited["version"], json!(2));
        assert_eq!(edited["companyId"], json!("acme:co"));
        let stale = call(
            &creator,
            &AccountingCommand::Edit("asset-key-000001".into()),
            &edit.to_string(),
            "key-000003",
        )
        .await
        .unwrap_err();
        assert_eq!(stale.code, "ASSET_CHANGED");

        // Recognition: creator is self-approval; late entry date rejected;
        // the reviewer succeeds at or before the in-service date.
        let recognize = |entry_date: &str| {
            json!({
                "expectedVersion": 2,
                "periodId": "period-1",
                "entryDate": entry_date,
                "offsetAccountId": "offset-acct",
                "evidenceRef": "invoice-42",
            })
            .to_string()
        };
        let error = call(
            &creator,
            &AccountingCommand::Recognize("asset-key-000001".into()),
            &recognize("2026-01-15"),
            "key-000004",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "SELF_APPROVAL");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let error = call(
            &reviewer,
            &AccountingCommand::Recognize("asset-key-000001".into()),
            &recognize("2026-02-01"),
            "key-000005",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_RECOGNITION_DATE");
        let recognized = call(
            &reviewer,
            &AccountingCommand::Recognize("asset-key-000001".into()),
            &recognize("2026-01-15"),
            "key-000006",
        )
        .await
        .unwrap();
        assert_eq!(recognized["status"], json!("in_service"));
        assert_eq!(recognized["version"], json!(3));
        assert_eq!(recognized["journalId"], json!("journal-key-000006"));
        assert_eq!(recognized["companyId"], json!("acme:co"));

        // Depreciation has no Assets-router command kind; the application
        // service is exercised directly (TS depreciateAsset).
        let ports: Arc<dyn AssetAccountingPorts> = memory.clone();
        let service = AssetAccountingService::new(ports);
        let depreciate = |entry_date: &str, expected: i64| AssetDepreciationInput {
            expected_version: expected,
            period_id: "period-1".to_owned(),
            entry_date: entry_date.to_owned(),
            dimensions: None,
        };
        let first = service
            .depreciate_asset(
                &actor("user-creator"),
                "asset-key-000001",
                &depreciate("2026-01-20", 3),
                "key-000007",
            )
            .await
            .unwrap();
        assert_eq!(first["amount"], json!("100.00"));
        assert_eq!(first["version"], json!(4));
        // Replay of the same depreciation does not post twice.
        let replay = service
            .depreciate_asset(
                &actor("user-creator"),
                "asset-key-000001",
                &depreciate("2026-01-20", 3),
                "key-000007",
            )
            .await
            .unwrap();
        assert_eq!(replay, first);
        let second = service
            .depreciate_asset(
                &actor("user-creator"),
                "asset-key-000001",
                &depreciate("2026-02-01", 4),
                "key-000008",
            )
            .await
            .unwrap();
        assert_eq!(second["amount"], json!("100.00"));
        let error = service
            .depreciate_asset(
                &actor("user-creator"),
                "asset-key-000001",
                &depreciate("2026-04-01", 5),
                "key-000009",
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_DEPRECIATION_SEQUENCE");

        // Prepare disposal, then the pending disposal blocks depreciation.
        let prepare = json!({
            "expectedVersion": 5,
            "periodId": "period-1",
            "entryDate": "2026-03-01",
            "proceeds": "1500.00",
            "proceedsAccountId": "bank-acct",
            "gainAccountId": "gain-acct",
            "lossAccountId": "loss-acct",
            "evidenceRef": "sale-7",
        })
        .to_string();
        let prepared = call(
            &creator,
            &AccountingCommand::PrepareDisposal("asset-key-000001".into()),
            &prepare,
            "key-000010",
        )
        .await
        .unwrap();
        let disposal_id = prepared["id"].as_str().unwrap().to_owned();
        assert_eq!(prepared["status"], json!("draft"));
        assert_eq!(prepared["companyId"], json!("acme:co"));
        let error = service
            .depreciate_asset(
                &actor("user-creator"),
                "asset-key-000001",
                &depreciate("2026-03-01", 5),
                "key-000011",
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_DISPOSAL_PENDING");

        // Post: creator is self-approval; a changed policy hash conflicts;
        // the reviewer then posts with gain lines and retires the asset.
        let decide = json!({"expectedVersion": 1, "reason": "sold to buyer"}).to_string();
        let decide_command = AccountingCommand::DecideDisposal {
            disposal_id: disposal_id.clone(),
            decision: DisposalDecision::Post,
        };
        let error = call(&creator, &decide_command, &decide, "key-000012")
            .await
            .unwrap_err();
        assert_eq!(error.code, "SELF_APPROVAL");
        memory.set_policy_disposal(
            &disposal_id,
            AssetPolicyDisposal {
                hash: Some("h1".to_owned()),
                dimensions: BTreeMap::new(),
                journal_ids: vec!["secondary-1".to_owned()],
            },
        );
        memory.set_retained_policy_hash(&disposal_id, Some("h2".to_owned()));
        let error = call(&reviewer, &decide_command, &decide, "key-000013")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_DISPOSAL_POLICY_CHANGED");
        memory.set_retained_policy_hash(&disposal_id, Some("h1".to_owned()));
        let posted = call(&reviewer, &decide_command, &decide, "key-000014")
            .await
            .unwrap();
        assert_eq!(posted["status"], json!("posted"));
        assert_eq!(posted["companyId"], json!("acme:co"));
        assert_eq!(posted["assetVersion"], json!(6));
        assert_eq!(posted["secondaryJournalIds"], json!(["secondary-1"]));
        let asset = InMemoryAssetAccountingPorts::asset(&*memory, "asset-key-000001").unwrap();
        assert_eq!(asset.status, "retired");
        assert_eq!(asset.version, 6);
        let disposal_journal = memory
            .journals()
            .into_iter()
            .find(|journal| journal.source_type == "asset_disposal")
            .expect("disposal journal prepared");
        let lines: Vec<(String, String, String)> = disposal_journal
            .lines
            .iter()
            .map(|line| {
                (
                    line.account_id.clone(),
                    line.debit.clone(),
                    line.credit.clone(),
                )
            })
            .collect();
        assert_eq!(
            lines,
            vec![
                ("cost-acct".to_owned(), "0".to_owned(), "1200.00".to_owned()),
                ("acc-acct".to_owned(), "200.00".to_owned(), "0".to_owned()),
                ("bank-acct".to_owned(), "1500.00".to_owned(), "0".to_owned()),
                ("gain-acct".to_owned(), "0".to_owned(), "500.00".to_owned()),
            ]
        );
        let journal_count = memory.journals().len();
        let decision_count = memory.decisions().len();
        let replayed = call(&reviewer, &decide_command, &decide, "key-000014")
            .await
            .unwrap();
        assert_eq!(replayed, posted);
        assert_eq!(memory.journals().len(), journal_count);
        assert_eq!(memory.decisions().len(), decision_count);
        assert_eq!(InMemoryAssetAccountingPorts::asset(&*memory, "asset-key-000001").unwrap().version, 6);
        // A decided disposal is final (version check passes first).
        let decide_final = json!({"expectedVersion": 2, "reason": "sold to buyer"}).to_string();
        let error = call(&reviewer, &decide_command, &decide_final, "key-000015")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_DISPOSAL_FINAL");
    }

    #[tokio::test]
    async fn create_account_and_value_errors() {
        let memory = seeded_memory();
        let creator = backend(&memory, "user-creator");

        // Cost account must be an asset account.
        let mut body = create_body();
        body["accountId"] = json!("exp-acct");
        body["depreciationAccountId"] = Value::Null;
        body["depreciationExpenseAccountId"] = Value::Null;
        let error = call(
            &creator,
            &AccountingCommand::Create,
            &body.to_string(),
            "key-100001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ACCOUNT_INVALID");

        // Accumulated account must differ from cost.
        let mut body = create_body();
        body["depreciationAccountId"] = json!("cost-acct");
        let error = call(
            &creator,
            &AccountingCommand::Create,
            &body.to_string(),
            "key-100002",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_ACCUMULATED_ACCOUNT_REQUIRED");

        // Expense account must be a separate expense account.
        let mut body = create_body();
        body["depreciationExpenseAccountId"] = json!("cost-acct");
        let error = call(
            &creator,
            &AccountingCommand::Create,
            &body.to_string(),
            "key-100003",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_EXPENSE_ACCOUNT_REQUIRED");

        // Secondary chart books cannot originate the primary asset.
        memory.set_secondary_chart("chart-1");
        let error = call(
            &creator,
            &AccountingCommand::Create,
            &create_body().to_string(),
            "key-100004",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_PRIMARY_BOOK_REQUIRED");

        // Value rule: zero cost.
        let memory = seeded_memory();
        let creator = backend(&memory, "user-creator");
        let mut body = create_body();
        body["cost"] = json!("0");
        let error = call(
            &creator,
            &AccountingCommand::Create,
            &body.to_string(),
            "key-100005",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_VALUE_INVALID");

        // Strict body: unknown field and malformed JSON are input errors.
        let mut body = create_body();
        body["surprise"] = json!(true);
        let error = call(
            &creator,
            &AccountingCommand::Create,
            &body.to_string(),
            "key-100006",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_INPUT_INVALID");
        let error = call(&creator, &AccountingCommand::Create, "{nope", "key-100007")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_INPUT_INVALID");
    }

    #[tokio::test]
    async fn cancel_and_recognition_mapping_errors() {
        let memory = seeded_memory();
        let creator = backend(&memory, "user-creator");
        let reviewer = backend(&memory, "user-reviewer");

        // Draft cancel retires the asset.
        memory.add_asset(seeded_asset("asset-draft", "draft", "user-creator", 1));
        let body = json!({"expectedVersion": 1, "reason": "created in error"}).to_string();
        let cancelled = call(
            &creator,
            &AccountingCommand::Cancel("asset-draft".into()),
            &body,
            "key-200001",
        )
        .await
        .unwrap();
        assert_eq!(cancelled["status"], json!("retired"));
        assert_eq!(cancelled["cancelled"], json!(true));
        assert_eq!(cancelled["companyId"], json!("acme:co"));

        // Recognized assets cannot be cancelled as drafts.
        memory.add_asset(seeded_asset("asset-live", "in_service", "user-creator", 3));
        let body = json!({"expectedVersion": 3, "reason": "too late"}).to_string();
        let error = call(
            &creator,
            &AccountingCommand::Cancel("asset-live".into()),
            &body,
            "key-200002",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_NOT_DRAFT");

        // Unknown asset id.
        let error = call(
            &creator,
            &AccountingCommand::Cancel("asset-missing".into()),
            &body,
            "key-200003",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);

        // Recognition requires depreciation mappings (checked after
        // self-approval, so the reviewer reaches the mapping error).
        let mut unmapped = seeded_asset("asset-unmapped", "draft", "user-creator", 1);
        unmapped.depreciation_account_id = None;
        memory.add_asset(unmapped);
        let body = json!({
            "expectedVersion": 1,
            "periodId": "period-1",
            "entryDate": "2026-01-15",
            "offsetAccountId": "offset-acct",
            "evidenceRef": "invoice-9",
        })
        .to_string();
        let error = call(
            &reviewer,
            &AccountingCommand::Recognize("asset-unmapped".into()),
            &body,
            "key-200004",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_DEPRECIATION_MAPPING_REQUIRED");

        // Offset must not reuse one of the asset accounts.
        memory.add_asset(seeded_asset("asset-draft", "draft", "user-creator", 1));
        let mut body_value: Value = serde_json::from_str(&body).unwrap();
        body_value["offsetAccountId"] = json!("acc-acct");
        let error = call(
            &reviewer,
            &AccountingCommand::Recognize("asset-draft".into()),
            &body_value.to_string(),
            "key-200005",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_OFFSET_INVALID");
    }

    #[tokio::test]
    async fn depreciation_error_paths() {
        let memory = seeded_memory();
        let ports: Arc<dyn AssetAccountingPorts> = memory.clone();
        let service = AssetAccountingService::new(ports);
        let actor = actor("user-creator");
        let input = |entry_date: &str, expected: i64| AssetDepreciationInput {
            expected_version: expected,
            period_id: "period-1".to_owned(),
            entry_date: entry_date.to_owned(),
            dimensions: None,
        };

        // Reviewed book policies own depreciation preparation.
        memory.add_asset(seeded_asset("asset-live", "in_service", "user-creator", 2));
        memory.set_reviewed_policy("asset-live");
        let error = service
            .depreciate_asset(&actor, "asset-live", &input("2026-01-20", 2), "key-300001")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_POLICY_OWNER_REQUIRED");

        // History does not reconcile with the stored accumulated amount.
        let memory = seeded_memory();
        let ports: Arc<dyn AssetAccountingPorts> = memory.clone();
        let service = AssetAccountingService::new(ports);
        memory.add_asset(seeded_asset("asset-live", "in_service", "user-creator", 2));
        memory.set_depreciation_history(
            "asset-live",
            vec![DepreciationHistoryRow {
                ordinal: 1,
                amount_minor: 10_000,
            }],
        );
        let error = service
            .depreciate_asset(&actor, "asset-live", &input("2026-02-01", 2), "key-300002")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_HISTORY_RECONCILIATION_REQUIRED");

        // Fully depreciated schedule.
        let memory = seeded_memory();
        let ports: Arc<dyn AssetAccountingPorts> = memory.clone();
        let service = AssetAccountingService::new(ports);
        let mut done = seeded_asset("asset-live", "in_service", "user-creator", 13);
        done.accumulated_depreciation_minor = 120_000;
        memory.add_asset(done);
        memory.set_depreciation_history(
            "asset-live",
            (0..12)
                .map(|index| DepreciationHistoryRow {
                    ordinal: index + 1,
                    amount_minor: 10_000,
                })
                .collect(),
        );
        let error = service
            .depreciate_asset(&actor, "asset-live", &input("2027-01-01", 13), "key-300003")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_FULLY_DEPRECIATED");

        // Cost too small for a positive monthly amount.
        let memory = seeded_memory();
        let ports: Arc<dyn AssetAccountingPorts> = memory.clone();
        let service = AssetAccountingService::new(ports);
        let mut tiny = seeded_asset("asset-live", "in_service", "user-creator", 2);
        tiny.cost_minor = 2;
        memory.add_asset(tiny);
        let error = service
            .depreciate_asset(&actor, "asset-live", &input("2026-01-20", 2), "key-300004")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_DEPRECIATION_PRECISION");

        // Unrecognized assets cannot depreciate.
        let memory = seeded_memory();
        let ports: Arc<dyn AssetAccountingPorts> = memory.clone();
        let service = AssetAccountingService::new(ports);
        memory.add_asset(seeded_asset("asset-draft", "draft", "user-creator", 1));
        let error = service
            .depreciate_asset(&actor, "asset-draft", &input("2026-01-20", 1), "key-300005")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSET_NOT_RECOGNIZED");
    }

    #[tokio::test]
    async fn disposal_prepare_and_cancel_errors() {
        let memory = seeded_memory();
        let creator = backend(&memory, "user-creator");
        memory.add_asset(seeded_asset("asset-live", "in_service", "user-creator", 4));
        memory.add_disposal(Disposal {
            id: "disposal-1".to_owned(),
            asset_id: "asset-live".to_owned(),
            company_id: "acme:co".to_owned(),
            asset_version: 4,
            period_id: "period-1".to_owned(),
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 0,
            proceeds_account_id: None,
            gain_account_id: "gain-acct".to_owned(),
            loss_account_id: "loss-acct".to_owned(),
            status: "draft".to_owned(),
            created_by: "user-creator".to_owned(),
            version: 1,
        });

        // Cancel by the preparer is allowed (write, not approve).
        let body = json!({"expectedVersion": 1, "reason": "changed mind"}).to_string();
        let cancelled = call(
            &creator,
            &AccountingCommand::DecideDisposal {
                disposal_id: "disposal-1".to_owned(),
                decision: DisposalDecision::Cancel,
            },
            &body,
            "key-400001",
        )
        .await
        .unwrap();
        assert_eq!(cancelled["status"], json!("cancelled"));
        assert_eq!(cancelled["companyId"], json!("acme:co"));
        assert_eq!(cancelled["assetVersion"], json!(4));
        assert_eq!(InMemoryAssetAccountingPorts::asset(&*memory, "asset-live").unwrap().status, "in_service");

        // Unknown disposal.
        let error = call(
            &creator,
            &AccountingCommand::DecideDisposal {
                disposal_id: "disposal-missing".to_owned(),
                decision: DisposalDecision::Cancel,
            },
            &body,
            "key-400002",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_DISPOSAL_NOT_FOUND");
    }

    #[tokio::test]
    async fn disposal_prepare_validation_errors() {
        let memory = seeded_memory();
        let creator = backend(&memory, "user-creator");
        memory.add_asset(seeded_asset("asset-live", "in_service", "user-creator", 4));
        memory.set_latest_depreciation("asset-live", "2026-02-01");
        let prepare = |entry_date: &str, proceeds: &str, proceeds_account: Option<&str>| {
            let mut value = json!({
                "expectedVersion": 4,
                "periodId": "period-1",
                "entryDate": entry_date,
                "proceeds": proceeds,
                "gainAccountId": "gain-acct",
                "lossAccountId": "loss-acct",
                "evidenceRef": "sale-1",
            });
            if let Some(account_id) = proceeds_account {
                value["proceedsAccountId"] = json!(account_id);
            }
            value.to_string()
        };
        let command = AccountingCommand::PrepareDisposal("asset-live".to_owned());

        // Positive proceeds need a destination account.
        let error = call(
            &creator,
            &command,
            &prepare("2026-03-01", "10.00", None),
            "key-500001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_PROCEEDS_INVALID");

        // Disposal cannot precede posted depreciation.
        let error = call(
            &creator,
            &command,
            &prepare("2026-01-20", "0", None),
            "key-500002",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_DISPOSAL_DATE");

        // Zero-proceeds disposal before the in-service date is also rejected
        // by the first date check with a distinct key after latest passes.
        // (Latest is 2026-02-01, in-service is 2026-01-15.)
        let error = call(
            &creator,
            &command,
            &prepare("2026-01-10", "0", None),
            "key-500003",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_DISPOSAL_DATE");
    }

    #[tokio::test]
    async fn prerequisites_and_fail_closed_backend() {
        // Recording prerequisite port receives the normalized strict input.
        let memory = seeded_memory();
        let prerequisites = Arc::new(RecordingPrerequisites::default());
        let ports: Arc<dyn AssetAccountingPorts> = memory.clone();
        let backend = FinanceAssetAccountingBackend::new(
            Arc::new(StaticAuthority {
                actor: actor("user-creator"),
            }),
            ports,
            prerequisites.clone(),
        );
        let wrap = |input: Value| {
            json!({
                "expectedVersion": 0,
                "contextKey": "a".repeat(64),
                "input": input,
            })
            .to_string()
        };
        let result = call(
            &backend,
            &AccountingCommand::CreateChart,
            &wrap(json!({"name": " Main ", "baseCurrency": "thb"})),
            "key-600001",
        )
        .await
        .unwrap();
        assert_eq!(result["kind"], json!("chart"));
        {
            let seen = prerequisites.seen.lock().unwrap();
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0].input["name"], json!("Main"));
            assert_eq!(seen[0].input["baseCurrency"], json!("THB"));
            assert_eq!(seen[0].input["accountingBasis"], json!("IFRS"));
        }
        // Step-up expectedVersion is rejected before the port runs.
        let mut bad: Value =
            serde_json::from_str(&wrap(json!({"name": "Main", "baseCurrency": "THB"}))).unwrap();
        bad["expectedVersion"] = json!(1);
        let error = call(
            &backend,
            &AccountingCommand::CreateChart,
            &bad.to_string(),
            "key-600002",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_INPUT_INVALID");
        assert_eq!(prerequisites.seen.lock().unwrap().len(), 1);

        // Fail-closed backend: every command kind reports unavailable.
        let closed = FinanceAssetAccountingBackend::fail_closed();
        let setup_body = wrap(json!({"name": "Main", "baseCurrency": "THB"}));
        let period_body =
            wrap(json!({"name": "2026", "startDate": "2026-01-01", "endDate": "2026-12-31"}));
        let rate_body =
            wrap(json!({"currency": "THB", "effectiveDate": "2026-01-01", "currencyPerUsd": "35"}));
        for (index, (command, body)) in [
            (AccountingCommand::Create, create_body().to_string()),
            (AccountingCommand::CreateChart, setup_body.clone()),
            (
                AccountingCommand::CreateAccount,
                wrap(json!({"chartId": "c1", "code": "1000", "name": "Cash", "category": "asset"})),
            ),
            (AccountingCommand::CreatePeriod, period_body),
            (AccountingCommand::ConfirmRate, rate_body),
            (
                AccountingCommand::Edit("asset-1".into()),
                json!({"expectedVersion": 1, "reason": "edit reason"}).to_string(),
            ),
            (
                AccountingCommand::Cancel("asset-1".into()),
                json!({"expectedVersion": 1, "reason": "cancel reason"}).to_string(),
            ),
            (
                AccountingCommand::Recognize("asset-1".into()),
                json!({"expectedVersion": 1, "periodId": "p1", "entryDate": "2026-01-01", "offsetAccountId": "o1", "evidenceRef": "evidence"}).to_string(),
            ),
            (
                AccountingCommand::PrepareDisposal("asset-1".into()),
                json!({"expectedVersion": 1, "periodId": "p1", "entryDate": "2026-01-01", "gainAccountId": "g1", "lossAccountId": "l1", "evidenceRef": "evidence"}).to_string(),
            ),
            (
                AccountingCommand::DecideDisposal {
                    disposal_id: "d-1".to_owned(),
                    decision: DisposalDecision::Post,
                },
                json!({"expectedVersion": 1, "reason": "post reason"}).to_string(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let key = format!("key-700{:03}", index + 1);
            let error = call(&closed, &command, &body, &key).await.unwrap_err();
            assert_eq!(error.code, "ASSETS_ACCOUNTING_UNAVAILABLE", "command {command:?}");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[tokio::test]
    async fn permission_and_ready_fail_before_replay() {
        // No write permission.
        let memory = Arc::new(InMemoryAssetAccountingPorts::with_permissions(vec![
            AssetPermission::Read,
        ]));
        memory.add_account(account("cost-acct", "asset"));
        let backend_read_only = backend(&memory, "user-creator");
        let error = call(
            &backend_read_only,
            &AccountingCommand::Create,
            &create_body().to_string(),
            "key-800001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);

        // Unit not ready.
        let memory = seeded_memory();
        memory.set_ready_fails(true);
        let backend_ready = backend(&memory, "user-creator");
        let error = call(
            &backend_ready,
            &AccountingCommand::Create,
            &create_body().to_string(),
            "key-800002",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "READY_FAILED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}
