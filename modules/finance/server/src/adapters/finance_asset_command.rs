//! Native Finance asset commands for the catch-all surface (create,
//! edit, cancel, activate, depreciate, disposal prepare/decide).
//!
//! These are the retained TS catch-all arms
//! (`adapters/finance-assets.ts` over `createAssets` in
//! `application/assets.ts`) for
//! `POST .../finance/assets`, `POST .../finance/assets/{id}/edit|cancel|activate|depreciate|disposals`
//! and `POST .../finance/asset-disposals/{id}/post|cancel`, served by
//! the landed Rust asset-accounting application (`AssetAccountingService`
//! over `AssetAccountingPorts`, the same application semantics the
//! Assets-app surface uses) with the catch-all purchase boundary
//! rechecked here per operation: `finance.accounting` or the retained
//! `finance.asset-recognition` / `finance.asset-disposal` alternatives
//! (depreciate has no alternative). Composition owns the session, the
//! authority-port actor minting, the purchase decision, the ports
//! (journal, money, policy disposal) and the owner unit the ports open;
//! this module only rechecks the decided purchase fact, validates the
//! catch-all request shape (unknown keys stripped, like Zod), and runs
//! the service. It never mints authority and never takes a Company or
//! scope from the request body.
use crate::application::assets_accounting::{
    AssetAccountingActor, AssetAccountingPorts, AssetAccountingService, DisposalAction,
};
use crate::domain::assets_accounting::{
    AssetActivationInput, AssetDecisionInput, AssetDepreciationInput, AssetDisposalInput,
    AssetEditInput, AssetInput, validate_activation_input, validate_asset_edit_input,
    validate_asset_input, validate_decision_input, validate_depreciation_input,
    validate_disposal_input,
};
use erpx_assets_server::public::asset_accounting_http::{
    ASSETS_ACCOUNTING_UNAVAILABLE_CODE, ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Facts composition already proved: the `finance.accounting` (or the
/// operation's retained alternative-capability) purchase decision for
/// the command purpose. When package enforcement is disabled the
/// purchase fact is ignored, exactly like the TS boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AssetCommandFacts {
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "An accounting product or included foundation is required.",
    )
}

fn authorize_purchase(facts: &AssetCommandFacts) -> Result<(), BusinessError> {
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(package_required());
    }
    Ok(())
}

/// Lenient catch-all mirror of `assetSchema` (unknown keys stripped,
/// like Zod; the domain struct's strict variant serves the Assets app).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetCreateInput {
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: Option<String>,
    pub cost: String,
    pub residual: Option<String>,
    pub useful_life_months: i64,
    pub in_service_date: String,
}

impl AssetCreateInput {
    pub fn into_validated(self) -> Result<AssetInput, BusinessError> {
        let mut input = AssetInput {
            asset_number: self.asset_number,
            name: self.name,
            account_id: self.account_id,
            depreciation_account_id: self.depreciation_account_id,
            depreciation_expense_account_id: self.depreciation_expense_account_id,
            currency: self.currency.unwrap_or_else(|| "USD".to_owned()),
            cost: self.cost,
            residual: self.residual.unwrap_or_else(|| "0".to_owned()),
            useful_life_months: self.useful_life_months,
            in_service_date: self.in_service_date,
        };
        validate_asset_input(&mut input)?;
        Ok(input)
    }
}

/// Lenient catch-all mirror of `assetEditSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetEditInputMirror {
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: Option<String>,
    pub cost: String,
    pub residual: Option<String>,
    pub useful_life_months: i64,
    pub in_service_date: String,
    pub expected_version: i64,
    pub reason: String,
}

impl AssetEditInputMirror {
    pub fn into_validated(self) -> Result<AssetEditInput, BusinessError> {
        let mut input = AssetEditInput {
            asset_number: self.asset_number,
            name: self.name,
            account_id: self.account_id,
            depreciation_account_id: self.depreciation_account_id,
            depreciation_expense_account_id: self.depreciation_expense_account_id,
            currency: self.currency.unwrap_or_else(|| "USD".to_owned()),
            cost: self.cost,
            residual: self.residual.unwrap_or_else(|| "0".to_owned()),
            useful_life_months: self.useful_life_months,
            in_service_date: self.in_service_date,
            expected_version: self.expected_version,
            reason: self.reason,
        };
        validate_asset_edit_input(&mut input)?;
        Ok(input)
    }
}

/// Lenient catch-all mirror of `assetActivationSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetActivateInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub offset_account_id: String,
    pub evidence_ref: String,
    pub dimensions: Option<BTreeMap<String, String>>,
}

impl AssetActivateInput {
    pub fn into_validated(self) -> Result<AssetActivationInput, BusinessError> {
        let input = AssetActivationInput {
            expected_version: self.expected_version,
            period_id: self.period_id,
            entry_date: self.entry_date,
            offset_account_id: self.offset_account_id,
            evidence_ref: self.evidence_ref,
            dimensions: self.dimensions,
        };
        validate_activation_input(&input)?;
        Ok(input)
    }
}

/// Lenient catch-all mirror of `assetDepreciationSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetDepreciateInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub dimensions: Option<BTreeMap<String, String>>,
}

impl AssetDepreciateInput {
    pub fn into_validated(self) -> Result<AssetDepreciationInput, BusinessError> {
        let input = AssetDepreciationInput {
            expected_version: self.expected_version,
            period_id: self.period_id,
            entry_date: self.entry_date,
            dimensions: self.dimensions,
        };
        validate_depreciation_input(&input)?;
        Ok(input)
    }
}

/// Lenient catch-all mirror of `assetDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetCancelInput {
    pub expected_version: i64,
    pub reason: String,
}

impl AssetCancelInput {
    pub fn into_validated(self) -> Result<AssetDecisionInput, BusinessError> {
        let input = AssetDecisionInput {
            expected_version: self.expected_version,
            reason: self.reason,
        };
        validate_decision_input(&input)?;
        Ok(input)
    }
}

/// Lenient catch-all mirror of `assetDisposalSchema`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AssetPrepareDisposalInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub proceeds: Option<String>,
    pub proceeds_account_id: Option<String>,
    pub gain_account_id: String,
    pub loss_account_id: String,
    pub evidence_ref: String,
}

impl AssetPrepareDisposalInput {
    pub fn into_validated(self) -> Result<AssetDisposalInput, BusinessError> {
        let input = AssetDisposalInput {
            expected_version: self.expected_version,
            period_id: self.period_id,
            entry_date: self.entry_date,
            proceeds: self.proceeds.unwrap_or_else(|| "0".to_owned()),
            proceeds_account_id: self.proceeds_account_id,
            gain_account_id: self.gain_account_id,
            loss_account_id: self.loss_account_id,
            evidence_ref: self.evidence_ref,
        };
        validate_disposal_input(&input)?;
        Ok(input)
    }
}

/// Create a draft asset. Retained order: purchase (accounting or
/// asset-recognition), then the service (write permission, replay,
/// account/money proofs, commit).
pub async fn create_financial_asset_on<P: AssetAccountingPorts + Clone>(
    ports: P,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    key: &str,
    input: AssetCreateInput,
) -> Result<Value, BusinessError> {
    authorize_purchase(facts)?;
    let validated = input.into_validated()?;
    let mut result = AssetAccountingService::new(ports).create_asset(actor, &validated, key).await?;
    match result.as_object_mut() {
        Some(object) => {
            object.insert(
                "companyId".to_owned(),
                Value::String(actor.company_id.clone()),
            );
        }
        None => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
                ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
            ));
        }
    }
    Ok(result)
}

pub async fn create_financial_asset(
    ports: &Arc<dyn AssetAccountingPorts>,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    key: &str,
    input: AssetCreateInput,
) -> Result<Value, BusinessError> {
    create_financial_asset_on(ports.clone(), actor, facts, key, input).await
}

/// Edit a draft asset. Retained order: purchase (accounting or
/// asset-recognition), then the service.
pub async fn edit_financial_asset_on<P: AssetAccountingPorts + Clone>(
    ports: P,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetEditInputMirror,
) -> Result<Value, BusinessError> {
    authorize_purchase(facts)?;
    let validated = input.into_validated()?;
    let mut result = AssetAccountingService::new(ports).edit_asset(actor, asset_id, &validated, key).await?;
    match result.as_object_mut() {
        Some(object) => {
            object.insert(
                "companyId".to_owned(),
                Value::String(actor.company_id.clone()),
            );
        }
        None => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
                ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
            ));
        }
    }
    Ok(result)
}

pub async fn edit_financial_asset(
    ports: &Arc<dyn AssetAccountingPorts>,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetEditInputMirror,
) -> Result<Value, BusinessError> {
    edit_financial_asset_on(ports.clone(), actor, facts, asset_id, key, input).await
}

/// Cancel a draft asset. Retained order: purchase (accounting or
/// asset-recognition), then the service.
pub async fn cancel_financial_asset_on<P: AssetAccountingPorts + Clone>(
    ports: P,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetCancelInput,
) -> Result<Value, BusinessError> {
    authorize_purchase(facts)?;
    let validated = input.into_validated()?;
    let mut result = AssetAccountingService::new(ports)
        .cancel_draft_asset(actor, asset_id, &validated, key)
        .await?;
    match result.as_object_mut() {
        Some(object) => {
            object.insert(
                "companyId".to_owned(),
                Value::String(actor.company_id.clone()),
            );
        }
        None => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
                ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
            ));
        }
    }
    Ok(result)
}

pub async fn cancel_financial_asset(
    ports: &Arc<dyn AssetAccountingPorts>,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetCancelInput,
) -> Result<Value, BusinessError> {
    cancel_financial_asset_on(ports.clone(), actor, facts, asset_id, key, input).await
}

/// Activate (recognize) an asset. Retained order: purchase (accounting
/// or asset-recognition), then the service.
pub async fn activate_financial_asset_on<P: AssetAccountingPorts + Clone>(
    ports: P,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetActivateInput,
) -> Result<Value, BusinessError> {
    authorize_purchase(facts)?;
    let validated = input.into_validated()?;
    let mut result = AssetAccountingService::new(ports)
        .activate_asset(actor, asset_id, &validated, key)
        .await?;
    match result.as_object_mut() {
        Some(object) => {
            object.insert(
                "companyId".to_owned(),
                Value::String(actor.company_id.clone()),
            );
        }
        None => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
                ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
            ));
        }
    }
    Ok(result)
}

pub async fn activate_financial_asset(
    ports: &Arc<dyn AssetAccountingPorts>,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetActivateInput,
) -> Result<Value, BusinessError> {
    activate_financial_asset_on(ports.clone(), actor, facts, asset_id, key, input).await
}

/// Depreciate an active asset. Retained order: purchase (`finance.accounting`
/// only, no alternative), then the service.
pub async fn depreciate_financial_asset_on<P: AssetAccountingPorts + Clone>(
    ports: P,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetDepreciateInput,
) -> Result<Value, BusinessError> {
    authorize_purchase(facts)?;
    let validated = input.into_validated()?;
    let mut result = AssetAccountingService::new(ports)
        .depreciate_asset(actor, asset_id, &validated, key)
        .await?;
    match result.as_object_mut() {
        Some(object) => {
            object.insert(
                "companyId".to_owned(),
                Value::String(actor.company_id.clone()),
            );
        }
        None => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
                ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
            ));
        }
    }
    Ok(result)
}

pub async fn depreciate_financial_asset(
    ports: &Arc<dyn AssetAccountingPorts>,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetDepreciateInput,
) -> Result<Value, BusinessError> {
    depreciate_financial_asset_on(ports.clone(), actor, facts, asset_id, key, input).await
}

/// Prepare an asset disposal. Retained order: purchase (accounting or
/// asset-disposal), then the service.
pub async fn prepare_financial_asset_disposal_on<P: AssetAccountingPorts + Clone>(
    ports: P,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetPrepareDisposalInput,
) -> Result<Value, BusinessError> {
    authorize_purchase(facts)?;
    let validated = input.into_validated()?;
    let mut result = AssetAccountingService::new(ports)
        .prepare_asset_disposal(actor, asset_id, &validated, key)
        .await?;
    match result.as_object_mut() {
        Some(object) => {
            object.insert(
                "companyId".to_owned(),
                Value::String(actor.company_id.clone()),
            );
        }
        None => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
                ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
            ));
        }
    }
    Ok(result)
}

pub async fn prepare_financial_asset_disposal(
    ports: &Arc<dyn AssetAccountingPorts>,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    asset_id: &str,
    key: &str,
    input: AssetPrepareDisposalInput,
) -> Result<Value, BusinessError> {
    prepare_financial_asset_disposal_on(ports.clone(), actor, facts, asset_id, key, input).await
}

/// Decide a prepared disposal (`post` / `cancel`). Retained order:
/// purchase (accounting or asset-disposal), then the service.
pub async fn decide_financial_asset_disposal_on<P: AssetAccountingPorts + Clone>(
    ports: P,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    disposal_id: &str,
    action: DisposalAction,
    key: &str,
    input: AssetCancelInput,
) -> Result<Value, BusinessError> {
    authorize_purchase(facts)?;
    let validated = input.into_validated()?;
    let mut result = AssetAccountingService::new(ports)
        .decide_asset_disposal(actor, disposal_id, action, &validated, key)
        .await?;
    match result.as_object_mut() {
        Some(object) => {
            object.insert(
                "companyId".to_owned(),
                Value::String(actor.company_id.clone()),
            );
        }
        None => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
                ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
            ));
        }
    }
    Ok(result)
}

pub async fn decide_financial_asset_disposal(
    ports: &Arc<dyn AssetAccountingPorts>,
    actor: &AssetAccountingActor,
    facts: &AssetCommandFacts,
    disposal_id: &str,
    action: DisposalAction,
    key: &str,
    input: AssetCancelInput,
) -> Result<Value, BusinessError> {
    decide_financial_asset_disposal_on(ports.clone(), actor, facts, disposal_id, action, key, input).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_strip_unknown_keys_and_apply_defaults() {
        let value: AssetCreateInput = serde_json::from_value(serde_json::json!({
            "assetNumber": "A-1",
            "name": "Generator",
            "accountId": "acct-1",
            "cost": "100.00",
            "usefulLifeMonths": 24,
            "inServiceDate": "2025-01-01",
            "unexpected": true
        }))
        .unwrap();
        let validated = value.into_validated().unwrap();
        assert_eq!(validated.currency, "USD");
        assert_eq!(validated.residual, "0");
    }

    #[test]
    fn decision_mirror_validates_reason_and_version() {
        let ok = AssetCancelInput {
            expected_version: 1,
            reason: "Duplicate entry".to_owned(),
        }
        .into_validated()
        .unwrap();
        assert_eq!(ok.expected_version, 1);
        assert!(
            AssetCancelInput {
                expected_version: 0,
                reason: "Duplicate entry".to_owned(),
            }
            .into_validated()
            .is_err()
        );
    }

    #[tokio::test]
    async fn depreciate_financial_asset_binds_actor_company() {
        use crate::adapters::asset_accounting_memory::InMemoryAssetAccountingPorts;
        use crate::domain::assets_accounting::{Asset, AssetAccount};

        let memory = Arc::new(InMemoryAssetAccountingPorts::new());
        for (id, category) in [
            ("cost-acct", "asset"),
            ("acc-acct", "asset"),
            ("exp-acct", "expense"),
        ] {
            memory.add_account(AssetAccount {
                id: id.to_owned(),
                chart_id: "chart-1".to_owned(),
                category: category.to_owned(),
            });
        }
        memory.add_asset(Asset {
            id: "asset-live".to_owned(),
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
            activation_journal_id: Some("journal-0".to_owned()),
            status: "in_service".to_owned(),
            created_by: "user-creator".to_owned(),
            version: 3,
        });
        let ports: Arc<dyn AssetAccountingPorts> = memory;
        let actor = AssetAccountingActor::new("user-creator", "acme:co");
        let result = depreciate_financial_asset(
            &ports,
            &actor,
            &AssetCommandFacts {
                purchased: true,
                enforcement_disabled: false,
            },
            "asset-live",
            "key-dep-company",
            AssetDepreciateInput {
                expected_version: 3,
                period_id: "period-1".to_owned(),
                entry_date: "2026-01-20".to_owned(),
                dimensions: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(result["companyId"].as_str(), Some(actor.company_id.as_str()));
    }

    #[tokio::test]
    async fn edit_cancel_activate_bind_actor_company() {
        use crate::adapters::asset_accounting_memory::InMemoryAssetAccountingPorts;
        use crate::domain::assets_accounting::{Asset, AssetAccount};

        let memory = Arc::new(InMemoryAssetAccountingPorts::new());
        for (id, category) in [
            ("cost-acct", "asset"),
            ("acc-acct", "asset"),
            ("exp-acct", "expense"),
            ("offset-acct", "liability"),
        ] {
            memory.add_account(AssetAccount {
                id: id.to_owned(),
                chart_id: "chart-1".to_owned(),
                category: category.to_owned(),
            });
        }
        let draft = |id: &str| Asset {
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
            activation_journal_id: None,
            status: "draft".to_owned(),
            created_by: "user-creator".to_owned(),
            version: 1,
        };
        memory.add_asset(draft("asset-edit"));
        memory.add_asset(draft("asset-cancel"));
        memory.add_asset(draft("asset-live"));
        let ports: Arc<dyn AssetAccountingPorts> = memory;
        let creator = AssetAccountingActor::new("user-creator", "acme:co");
        let reviewer = AssetAccountingActor::new("user-reviewer", "acme:co");
        let facts = AssetCommandFacts {
            purchased: true,
            enforcement_disabled: false,
        };
        let edited = edit_financial_asset(
            &ports,
            &creator,
            &facts,
            "asset-edit",
            "key-edit-company",
            AssetEditInputMirror {
                asset_number: "A-1".to_owned(),
                name: "Pump edited".to_owned(),
                account_id: "cost-acct".to_owned(),
                depreciation_account_id: Some("acc-acct".to_owned()),
                depreciation_expense_account_id: Some("exp-acct".to_owned()),
                currency: None,
                cost: "1200.00".to_owned(),
                residual: None,
                useful_life_months: 12,
                in_service_date: "2026-01-15".to_owned(),
                expected_version: 1,
                reason: "correct the name".to_owned(),
            },
        )
        .await
        .unwrap();
        assert_eq!(edited["companyId"].as_str(), Some("acme:co"));
        let cancelled = cancel_financial_asset(
            &ports,
            &creator,
            &facts,
            "asset-cancel",
            "key-cancel-company",
            AssetCancelInput {
                expected_version: 1,
                reason: "created in error".to_owned(),
            },
        )
        .await
        .unwrap();
        assert_eq!(cancelled["companyId"].as_str(), Some("acme:co"));
        let activated = activate_financial_asset(
            &ports,
            &reviewer,
            &facts,
            "asset-live",
            "key-activate-company",
            AssetActivateInput {
                expected_version: 1,
                period_id: "period-1".to_owned(),
                entry_date: "2026-01-15".to_owned(),
                offset_account_id: "offset-acct".to_owned(),
                evidence_ref: "invoice-42".to_owned(),
                dimensions: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(activated["companyId"].as_str(), Some("acme:co"));
    }
}
