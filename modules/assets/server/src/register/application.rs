//! Native Asset register, condition, placement, maintenance-lifecycle and
//! retirement use cases.
//!
//! The repository owns the current Holding transaction and SQL effects; this
//! layer owns the retained command order: current permission, exact replay,
//! current source, action policy, then the late expected-version guard. It
//! never mints Commercial purchase, IAM, Money or Workflow authority.
use crate::register::domain::{
    AssetAction, AssetChange, AssetChangeInput, AssetCostInput, AssetPurchaseDisposition,
    AssetPurchaseRequirements, AssetState, AssetTransition, NewAsset,
    asset_action_purchase_from_validated, asset_after, asset_create_purchase_from_validated,
    parse_asset_cost, require_independent_retirement_review, validate_currency, validate_reason,
};
use crate::maintenance::domain::{MaintenanceAssetCondition, MaintenanceAssetLifecycle};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, DecimalAmount, FailureKind, RecordId, UserId,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

pub type AssetFuture<'a, T, E = BusinessError> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}
fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ASSET_NOT_FOUND",
        "Asset not found in this scope.",
    )
}

/// Current authority supplied by the composition root. It is not a request
/// deserializer and grants no Commercial purchase by itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetActor {
    pub user_id: UserId,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}
impl AssetActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
    pub fn require(&self, permission: &str) -> Result<(), BusinessError> {
        if self.has(permission) {
            return Ok(());
        }
        Err(forbidden(
            "ASSETS_ACCESS_CHANGED",
            "Choose a current authorized Assets or Maintenance work role.",
        ))
    }
    pub fn require_module(&self) -> Result<(), BusinessError> {
        if self.modules.iter().any(|value| value == "assets") {
            return Ok(());
        }
        Err(forbidden(
            "MODULE_FORBIDDEN",
            "Your current role cannot access assets.",
        ))
    }
    pub fn can_read_finance(&self) -> bool {
        self.has("finance.read")
    }
    pub fn can_read_maintenance(&self) -> bool {
        self.modules.iter().any(|value| value == "maintenance")
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Asset {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub cost_minor: i64,
    pub acquired_date: Option<String>,
    pub warranty_end: Option<String>,
    pub finance_asset_id: Option<String>,
    pub finance_asset_version: Option<i64>,
    pub condition: String,
    pub lifecycle_status: String,
    pub placement: Option<String>,
    pub custodian_id: Option<String>,
    pub custodian_name: Option<String>,
    pub retirement_reason: Option<String>,
    pub version: i64,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub can_review: bool,
}
impl Asset {
    pub fn state(&self) -> Result<AssetState, BusinessError> {
        let invalid = || {
            BusinessError::new(
                FailureKind::Unavailable,
                "ASSET_SOURCE_INVALID",
                "The physical Asset record is unavailable.",
            )
        };
        let condition = match self.condition.as_str() {
            "good" => MaintenanceAssetCondition::Good,
            "degraded" => MaintenanceAssetCondition::Degraded,
            "unsafe" => MaintenanceAssetCondition::Unsafe,
            _ => return Err(invalid()),
        };
        let lifecycle = match self.lifecycle_status.as_str() {
            "registered" => MaintenanceAssetLifecycle::Registered,
            "in_service" => MaintenanceAssetLifecycle::InService,
            "maintenance" => MaintenanceAssetLifecycle::Maintenance,
            "retirement_pending" => MaintenanceAssetLifecycle::RetirementPending,
            "retired" => MaintenanceAssetLifecycle::Retired,
            _ => return Err(invalid()),
        };
        Ok(AssetState {
            version: self.version,
            condition,
            lifecycle,
            placement: self.placement.clone(),
            custodian_id: self.custodian_id.clone(),
            retirement_reason: self.retirement_reason.clone(),
            finance_asset_id: self.finance_asset_id.clone(),
            finance_asset_version: self.finance_asset_version,
            currency: self.currency.clone(),
            cost_minor: self.cost_minor,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AssetEvent {
    pub id: String,
    pub asset_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub condition: String,
    pub lifecycle_status: String,
    pub placement: Option<String>,
    pub custodian_id: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MaintenanceReference {
    pub id: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub owner_id: String,
    pub scheduled_at: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct FinanceAsset {
    pub id: String,
    pub asset_number: String,
    pub name: Option<String>,
    pub status: String,
    pub currency: String,
    pub cost_minor: i64,
    pub accumulated_depreciation_minor: Option<i64>,
    pub version: i64,
    pub activation_journal_id: Option<String>,
    pub has_posted_disposal: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct FinanceCandidate {
    pub id: String,
    pub asset_number: String,
    pub name: Option<String>,
    pub currency: String,
    pub cost_minor: i64,
    pub version: i64,
    pub status: String,
    pub activation_journal_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PersonOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct NodeOption {
    pub id: String,
    pub kind: String,
    pub display_name: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AssetWorkspaceData {
    pub items: Vec<Asset>,
    pub people: Vec<PersonOption>,
    pub nodes: Vec<NodeOption>,
    pub finance_assets: Vec<FinanceCandidate>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetWorkspace {
    pub items: Vec<Asset>,
    pub people: Vec<PersonOption>,
    pub nodes: Vec<NodeOption>,
    pub finance_assets: Vec<FinanceCandidate>,
    pub can_link_finance: bool,
    pub can_create: bool,
    pub actor_id: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssetRegisterFilter {
    pub search: String,
    pub category: String,
    pub status: String,
    pub unit: String,
}

const ASSET_REGISTER_FILTER_MAX_LEN: usize = 200;

fn asset_filter_part(value: &str) -> Result<String, BusinessError> {
    let trimmed = value.trim();
    if trimmed.chars().count() > ASSET_REGISTER_FILTER_MAX_LEN {
        return Err(BusinessError::invalid(
            "ASSET_REGISTER_FILTER_INVALID",
            "Register filters must be 200 characters or fewer.",
        ));
    }
    Ok(trimmed.to_owned())
}

impl AssetRegisterFilter {
    pub fn new(search: &str, category: &str, status: &str, unit: &str) -> Result<Self, BusinessError> {
        Ok(Self {
            search: asset_filter_part(search)?,
            category: asset_filter_part(category)?,
            status: asset_filter_part(status)?,
            unit: asset_filter_part(unit)?,
        })
    }

    fn found(&self, asset: &Asset) -> bool {
        let want = self.search.trim().to_lowercase();
        (want.is_empty()
            || [
                asset.code.as_str(),
                asset.name.as_str(),
                asset.lifecycle_status.as_str(),
            ]
            .iter()
            .any(|text| text.to_lowercase().contains(&want)))
            && (self.category.trim().is_empty() || asset.category.trim() == self.category.trim())
            && (self.status.trim().is_empty()
                || asset.lifecycle_status.trim() == self.status.trim())
    }

    pub fn matches(&self, asset: &Asset) -> bool {
        self.found(asset)
            && (self.unit.trim().is_empty()
                || asset.branch_id.trim() == self.unit.trim()
                || asset
                    .department_id
                    .as_deref()
                    .is_some_and(|value| value.trim() == self.unit.trim()))
    }

    fn unit_ids(&self, nodes: &[NodeOption], actor: &AssetActor) -> HashSet<String> {
        let unit = self.unit.trim();
        let mut ids = HashSet::new();
        if unit.is_empty() {
            return ids;
        }
        ids.insert(unit.to_owned());
        let branch = actor.branch_id.as_ref().map(|value| value.as_str());
        let department = actor.department_id.as_ref().map(|value| value.as_str());
        let scoped: Vec<&NodeOption> = nodes
            .iter()
            .filter(|node| {
                (branch.is_none()
                    || node.id.trim() == branch.unwrap()
                    || node
                        .branch_id
                        .as_deref()
                        .is_some_and(|value| value.trim() == branch.unwrap()))
                    && (department.is_none() || node.id.trim() == department.unwrap())
            })
            .collect();
        let mut growing = true;
        while growing {
            growing = false;
            for node in &scoped {
                if node
                    .branch_id
                    .as_deref()
                    .is_some_and(|value| ids.contains(value.trim()))
                    && !ids.contains(node.id.trim())
                {
                    ids.insert(node.id.trim().to_owned());
                    growing = true;
                }
            }
        }
        ids
    }

    pub fn apply_scoped(
        &self,
        items: Vec<Asset>,
        nodes: &[NodeOption],
        actor: &AssetActor,
    ) -> Vec<Asset> {
        let ids = self.unit_ids(nodes, actor);
        items
            .into_iter()
            .filter(|asset| {
                self.found(asset)
                    && (ids.is_empty()
                        || ids.contains(asset.branch_id.trim())
                        || asset
                            .department_id
                            .as_deref()
                            .is_some_and(|value| ids.contains(value.trim())))
            })
            .collect()
    }

    pub fn apply(&self, items: Vec<Asset>) -> Vec<Asset> {
        items.into_iter().filter(|asset| self.matches(asset)).collect()
    }

    pub fn sql_bindings(&self) -> (Option<String>, Option<String>, Option<String>, Option<String>) {
        fn part(value: &str) -> Option<String> {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        (
            part(&self.category),
            part(&self.status),
            part(&self.unit),
            part(&self.search).map(|value| value.to_lowercase()),
        )
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetDetail {
    pub items: Vec<Asset>,
    pub people: Vec<PersonOption>,
    pub nodes: Vec<NodeOption>,
    pub finance_assets: Vec<FinanceCandidate>,
    pub can_link_finance: bool,
    pub can_create: bool,
    pub actor_id: String,
    pub asset: Asset,
    pub finance: Option<FinanceAsset>,
    pub history: Vec<AssetEvent>,
    pub maintenance: Vec<MaintenanceReference>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AssetChangeResult {
    pub id: String,
    pub version: i64,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}
impl AssetChangeResult {
    pub fn value(&self) -> Value {
        let mut value = serde_json::Map::new();
        value.insert("id".into(), Value::String(self.id.clone()));
        value.insert("version".into(), Value::Number(self.version.into()));
        value.insert("status".into(), Value::String(self.status.clone()));
        if let Some(cost) = &self.cost {
            value.insert("cost".into(), Value::String(cost.clone()));
        }
        if let Some(currency) = &self.currency {
            value.insert("currency".into(), Value::String(currency.clone()));
        }
        Value::Object(value)
    }
}

pub struct AssetChangeOutcome<Receipt> {
    pub result: AssetChangeResult,
    pub receipt: Option<Receipt>,
}

/// Exact prior receipt lookup. The composition binds this to the actual
/// Workflow ledger; the owner adapter does not mint receipts itself.
pub trait AssetCommandLedger: Send {
    type Error: From<BusinessError> + Send;
    fn replay<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> AssetFuture<'a, Option<Value>, Self::Error>;
}

/// Owner-effect tests and direct adapter composition only. This is not a
/// production replay ledger and must never replace Workflow in a mounted
/// command path.
pub struct NoCommandLedger<E> {
    marker: std::marker::PhantomData<E>,
}
impl<E> Default for NoCommandLedger<E> {
    fn default() -> Self {
        Self {
            marker: std::marker::PhantomData,
        }
    }
}
impl<E: From<BusinessError> + Send> AssetCommandLedger for NoCommandLedger<E> {
    type Error = E;
    fn replay<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a Value,
    ) -> AssetFuture<'a, Option<Value>, E> {
        Box::pin(async { Ok(None) })
    }
}

pub trait AssetRepository: Send {
    type Error: From<BusinessError> + Send;
    type Receipt: Send;

    fn workspace<'a>(
        &'a mut self,
        include_finance: bool,
    ) -> AssetFuture<'a, AssetWorkspaceData, Self::Error>;
    fn asset<'a>(&'a mut self, id: &'a str) -> AssetFuture<'a, Option<Asset>, Self::Error>;
    fn history<'a>(&'a mut self, id: &'a str) -> AssetFuture<'a, Vec<AssetEvent>, Self::Error>;
    fn maintenance<'a>(
        &'a mut self,
        id: &'a str,
    ) -> AssetFuture<'a, Vec<MaintenanceReference>, Self::Error>;
    fn finance<'a>(&'a mut self, id: &'a str)
    -> AssetFuture<'a, Option<FinanceAsset>, Self::Error>;
    fn retirement_requester<'a>(
        &'a mut self,
        id: &'a str,
    ) -> AssetFuture<'a, Option<UserId>, Self::Error>;
    fn has_posted_disposal<'a>(
        &'a mut self,
        finance_asset_id: Option<&'a str>,
    ) -> AssetFuture<'a, bool, Self::Error>;
    fn apply_change<'a>(
        &'a mut self,
        id: &'a str,
        change: &'a AssetChange,
        transition: &'a AssetTransition,
    ) -> AssetFuture<'a, (AssetChangeResult, Self::Receipt), Self::Error>;
    fn register<'a>(
        &'a mut self,
        id: &'a str,
        key: &'a str,
        asset: &'a NewAsset,
        at: i64,
    ) -> AssetFuture<'a, (AssetChangeResult, Self::Receipt), Self::Error>;
    fn currency_scale<'a>(
        &'a mut self,
        currency: &'a str,
    ) -> AssetFuture<'a, Option<u32>, Self::Error>;
}

/// Finance/Money handoff supplied by composition. It must create the
/// acquisition-cost snapshot in the same transaction before registration.
pub trait AcquisitionCostPort: Send {
    type Error: From<BusinessError> + Send;
    fn prepare<'a>(
        &'a mut self,
        id: &'a str,
        asset: &'a NewAsset,
    ) -> AssetFuture<'a, (), Self::Error>;
}

/// Current ISO catalogue supplied by the Finance owner at composition time.
/// Membership does not imply that a currency has a configured decimal scale.
pub trait AssetCurrencyCatalogue: Send + Sync {
    fn contains(&self, currency: &str) -> Result<bool, BusinessError>;
    /// Fixed ISO scale takes precedence; a nullable ISO scale uses the
    /// Company override. None means no usable scale is configured.
    fn scale(
        &self,
        currency: &str,
        company_scale: Option<u32>,
    ) -> Result<Option<u32>, BusinessError>;
}

fn require_catalogued_currency(
    catalogue: &dyn AssetCurrencyCatalogue,
    currency: &str,
) -> Result<(), BusinessError> {
    if !catalogue.contains(currency)? {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Use a current ISO currency.",
        ));
    }
    Ok(())
}

pub fn validate_registration_currency(
    catalogue: &dyn AssetCurrencyCatalogue,
    raw: &Value,
) -> Result<(), BusinessError> {
    let currency = raw.get("currency").and_then(Value::as_str).ok_or_else(|| {
        BusinessError::invalid("VALIDATION_FAILED", "Use a current ISO currency.")
    })?;
    require_catalogued_currency(catalogue, &validate_currency(currency)?)
}

/// Validate the parsed create schema and ISO membership before the purchase
/// gate, without consulting Company scale, converting cost or writing data.
/// Unknown properties (including route selector `id`) have no influence.
pub fn asset_create_purchase_requirements(
    raw: &Value,
    catalogue: &dyn AssetCurrencyCatalogue,
    disposition: AssetPurchaseDisposition,
) -> Result<AssetPurchaseRequirements, BusinessError> {
    let asset = NewAsset::parse(raw, 0)?;
    validate_registration_currency(catalogue, raw)?;
    parse_asset_cost(raw)?;
    Ok(asset_create_purchase_from_validated(&asset, disposition))
}

/// Validate the full lifecycle schema, including reason, before purchase
/// routing; unknown actions or malformed inputs cannot reach that gate.
pub fn asset_action_purchase_requirements(
    raw: &Value,
    disposition: AssetPurchaseDisposition,
) -> Result<AssetPurchaseRequirements, BusinessError> {
    let input = AssetChangeInput::parse(raw)?;
    let reason = raw.get("reason").and_then(Value::as_str).ok_or_else(|| {
        BusinessError::invalid(
            "VALIDATION_FAILED",
            "Enter a reason between 3 and 2000 characters.",
        )
    })?;
    validate_reason(reason)?;
    Ok(asset_action_purchase_from_validated(
        &input.action,
        disposition,
    ))
}

pub async fn asset_workspace<R: AssetRepository>(
    actor: &AssetActor,
    repository: &mut R,
) -> Result<AssetWorkspace, R::Error> {
    asset_workspace_filtered(actor, repository, &AssetRegisterFilter::default()).await
}

pub async fn asset_workspace_filtered<R: AssetRepository>(
    actor: &AssetActor,
    repository: &mut R,
    filter: &AssetRegisterFilter,
) -> Result<AssetWorkspace, R::Error> {
    actor.require("records.read")?;
    actor.require_module()?;
    let mut data = repository.workspace(actor.can_read_finance()).await?;
    let items = filter.apply_scoped(std::mem::take(&mut data.items), &data.nodes, actor);
    Ok(AssetWorkspace {
        items,
        people: data.people,
        nodes: data.nodes,
        finance_assets: data.finance_assets,
        can_link_finance: actor.has("records.write") && actor.has("finance.write"),
        can_create: actor.has("records.write"),
        actor_id: actor.user_id.as_str().to_owned(),
    })
}

pub async fn asset_detail<R: AssetRepository>(
    actor: &AssetActor,
    repository: &mut R,
    id: &str,
) -> Result<AssetDetail, R::Error> {
    actor.require("records.read")?;
    actor.require_module()?;
    let asset = repository.asset(id).await?.ok_or_else(not_found)?;
    let data = repository.workspace(actor.can_read_finance()).await?;
    let finance = match asset.finance_asset_id.as_deref() {
        Some(finance_id) if actor.can_read_finance() => repository.finance(finance_id).await?,
        _ => None,
    };
    let maintenance = if actor.can_read_maintenance() {
        repository.maintenance(id).await?
    } else {
        Vec::new()
    };
    Ok(AssetDetail {
        items: data.items,
        people: data.people,
        nodes: data.nodes,
        finance_assets: data.finance_assets,
        can_link_finance: actor.has("records.write") && actor.has("finance.write"),
        can_create: actor.has("records.write"),
        actor_id: actor.user_id.as_str().to_owned(),
        asset,
        finance,
        history: repository.history(id).await?,
        maintenance,
    })
}

/// Acquire the one cost value accepted by the retained create schema. The
/// decimal form needs the current Finance currency scale; the minor-unit form
/// is already exact.
async fn registration_cost<R: AssetRepository>(
    repository: &mut R,
    catalogue: &dyn AssetCurrencyCatalogue,
    currency: &str,
    cost: &AssetCostInput,
) -> Result<i64, R::Error> {
    let cost_minor = match cost {
        AssetCostInput::Minor(value) => *value,
        AssetCostInput::Decimal(cost) => {
            let configured = repository.currency_scale(currency).await?;
            let scale = catalogue.scale(currency, configured)?.ok_or_else(|| {
                BusinessError::new(
                    FailureKind::InvalidInput,
                    "ASSET_CURRENCY_SCALE_REQUIRED",
                    "Configure the Company currency scale before entering a decimal acquisition cost.",
                )
            })?;
            let amount = DecimalAmount::parse(
                cost,
                u8::try_from(scale).map_err(|_| {
                    BusinessError::invalid("VALIDATION_FAILED", "Use the current currency scale.")
                })?,
            )
            .map_err(|error| {
                if error.code == "MONEY_OUT_OF_RANGE" {
                    BusinessError::new(
                        FailureKind::InvalidInput,
                        "MONEY_OVERFLOW",
                        "Acquisition cost exceeds supported ledger precision.",
                    )
                } else {
                    error
                }
            })?;
            i64::try_from(amount.units())
                .ok()
                .filter(|value| *value <= crate::register::domain::MAX_SAFE_INTEGER)
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::InvalidInput,
                        "MONEY_OVERFLOW",
                        "Acquisition cost exceeds supported ledger precision.",
                    )
                })?
        }
    };
    Ok(cost_minor)
}

pub struct CreateAssetInput<'a> {
    pub raw: &'a Value,
    pub key: &'a str,
    pub at: i64,
}

pub async fn create_asset<
    R: AssetRepository,
    L: AssetCommandLedger<Error = R::Error>,
    M: AcquisitionCostPort<Error = R::Error>,
>(
    actor: &AssetActor,
    repository: &mut R,
    ledger: &mut L,
    cost: &mut M,
    catalogue: &dyn AssetCurrencyCatalogue,
    input: CreateAssetInput<'_>,
) -> Result<AssetChangeOutcome<R::Receipt>, R::Error> {
    let CreateAssetInput { raw, key, at } = input;
    actor.require("records.write")?;
    actor.require_module()?;
    validate_registration_currency(catalogue, raw)?;
    let cost_input = parse_asset_cost(raw)?;
    let mut asset = NewAsset::parse(raw, 0)?;
    let id = format!("asset-{key}");
    if let Some(prior) = ledger.replay(key, "asset.create", &id, raw).await? {
        return Ok(AssetChangeOutcome {
            result: AssetChangeResult {
                id,
                version: prior.get("version").and_then(Value::as_i64).unwrap_or(1),
                status: prior
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("registered")
                    .to_owned(),
                cost: prior
                    .get("cost")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                currency: prior
                    .get("currency")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            },
            receipt: None,
        });
    }
    asset.cost_minor =
        registration_cost(repository, catalogue, &asset.currency, &cost_input).await?;
    if asset.finance_asset_id.is_some() {
        actor.require("finance.write")?;
    }
    cost.prepare(&id, &asset).await?;
    let scoped = asset.scoped(actor.branch_id.as_ref(), actor.department_id.as_ref());
    let (result, receipt) = repository.register(&id, key, &scoped, at).await?;
    Ok(AssetChangeOutcome {
        result,
        receipt: Some(receipt),
    })
}

/// Registration for an owner unit that also carries the Finance acquisition
/// handoff. One mutable borrow keeps the cost snapshot and the register row in
/// the same serializable transaction. Replay is checked before any cost or
/// owner effect.
pub async fn create_asset_in_unit<R, L>(
    actor: &AssetActor,
    unit: &mut R,
    ledger: &mut L,
    catalogue: &dyn AssetCurrencyCatalogue,
    raw: &Value,
    key: &str,
    at: i64,
) -> Result<AssetChangeOutcome<<R as AssetRepository>::Receipt>, <R as AssetRepository>::Error>
where
    R: AssetRepository + AcquisitionCostPort<Error = <R as AssetRepository>::Error>,
    L: AssetCommandLedger<Error = <R as AssetRepository>::Error>,
{
    actor.require("records.write")?;
    actor.require_module()?;
    validate_registration_currency(catalogue, raw)?;
    let cost_input = parse_asset_cost(raw)?;
    let mut asset = NewAsset::parse(raw, 0)?;
    let id = format!("asset-{key}");
    if let Some(prior) = ledger.replay(key, "asset.create", &id, raw).await? {
        return Ok(AssetChangeOutcome {
            result: AssetChangeResult {
                id,
                version: prior.get("version").and_then(Value::as_i64).unwrap_or(1),
                status: prior
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("registered")
                    .to_owned(),
                cost: prior
                    .get("cost")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                currency: prior
                    .get("currency")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            },
            receipt: None,
        });
    }
    asset.cost_minor = registration_cost(unit, catalogue, &asset.currency, &cost_input).await?;
    if asset.finance_asset_id.is_some() {
        actor.require("finance.write")?;
    }
    AcquisitionCostPort::prepare(unit, &id, &asset).await?;
    let scoped = asset.scoped(actor.branch_id.as_ref(), actor.department_id.as_ref());
    let (result, receipt) = unit.register(&id, key, &scoped, at).await?;
    Ok(AssetChangeOutcome {
        result,
        receipt: Some(receipt),
    })
}

pub async fn change_asset<R: AssetRepository, L: AssetCommandLedger<Error = R::Error>>(
    actor: &AssetActor,
    repository: &mut R,
    ledger: &mut L,
    id: &str,
    raw: &Value,
    key: &str,
    at: i64,
) -> Result<AssetChangeOutcome<R::Receipt>, R::Error> {
    actor.require("records.write")?;
    actor.require_module()?;
    let input = AssetChangeInput::parse(raw)?;
    let operation = input.action.operation();
    if let Some(prior) = ledger.replay(key, operation, id, raw).await? {
        return Ok(AssetChangeOutcome {
            result: AssetChangeResult {
                id: id.to_owned(),
                version: prior.get("version").and_then(Value::as_i64).unwrap_or(0),
                status: prior
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("registered")
                    .to_owned(),
                cost: None,
                currency: None,
            },
            receipt: None,
        });
    }
    let asset = repository.asset(id).await?.ok_or_else(not_found)?;
    let state = asset.state()?;
    match &input.action {
        AssetAction::LinkFinance { .. } => actor.require("finance.write")?,
        AssetAction::RetireApprove => actor.require("records.review")?,
        _ => {}
    }
    let prior_request = match input.action {
        AssetAction::RetireRequest | AssetAction::RetireApprove => {
            repository.retirement_requester(id).await?
        }
        _ => None,
    };
    if matches!(input.action, AssetAction::RetireApprove) {
        let requester = prior_request.clone().ok_or_else(|| {
            BusinessError::new(
                FailureKind::Conflict,
                "ASSET_RETIREMENT_NOT_PENDING",
                "Retirement is not awaiting review.",
            )
        })?;
        require_independent_retirement_review(&requester, &actor.user_id)?;
    }
    let has_posted_disposal =
        if matches!(input.action, AssetAction::RetireApprove) && state.cost_minor > 0 {
            repository
                .has_posted_disposal(state.finance_asset_id.as_deref())
                .await?
        } else {
            true
        };
    let change = AssetChange {
        expected_version: input.expected_version,
        action: input.action,
        actor_id: actor.user_id.clone(),
        command_key: key.to_owned(),
        reason: validate_reason(raw.get("reason").and_then(Value::as_str).ok_or_else(|| {
            BusinessError::invalid(
                "VALIDATION_FAILED",
                "Enter a reason between 3 and 2000 characters.",
            )
        })?)?,
        at,
    };
    change.validate()?;
    let transition = asset_after(&state, &change, prior_request.as_ref(), has_posted_disposal)?;
    let (result, receipt) = repository.apply_change(id, &change, &transition).await?;
    Ok(AssetChangeOutcome {
        result,
        receipt: Some(receipt),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(id: &str) -> Asset {
        Asset {
            id: id.to_owned(),
            company_id: "company-1".into(),
            branch_id: "branch-1".into(),
            department_id: None,
            code: "A-1".into(),
            name: "Asset One".into(),
            category: "tool".into(),
            currency: "THB".into(),
            cost_minor: 100,
            acquired_date: None,
            warranty_end: None,
            finance_asset_id: None,
            finance_asset_version: None,
            condition: "good".into(),
            lifecycle_status: "in_service".into(),
            placement: Some("Shelf 1".into()),
            custodian_id: Some("user-9".into()),
            custodian_name: Some("Custodian Nine".into()),
            retirement_reason: None,
            version: 3,
            created_by: "user-1".into(),
            created_at: 1,
            updated_at: 2,
            can_review: false,
        }
    }

    fn actor(permissions: Vec<String>) -> AssetActor {
        AssetActor {
            user_id: UserId::new("user-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            permissions,
            modules: vec!["assets".into()],
        }
    }

    struct Repo {
        by_id: Option<Asset>,
        window: Vec<Asset>,
        nodes: Vec<NodeOption>,
        asset_calls: usize,
    }

    impl AssetRepository for Repo {
        type Error = BusinessError;
        type Receipt = ();

        fn workspace<'a>(
            &'a mut self,
            _include_finance: bool,
        ) -> AssetFuture<'a, AssetWorkspaceData, Self::Error> {
            Box::pin(async move {
                Ok(AssetWorkspaceData {
                    items: std::mem::take(&mut self.window),
                    people: Vec::new(),
                    nodes: std::mem::take(&mut self.nodes),
                    finance_assets: Vec::new(),
                })
            })
        }

        fn asset<'a>(&'a mut self, id: &'a str) -> AssetFuture<'a, Option<Asset>, Self::Error> {
            self.asset_calls += 1;
            let found = self.by_id.clone().filter(|item| item.id == id);
            Box::pin(async move { Ok(found) })
        }

        fn history<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> AssetFuture<'a, Vec<AssetEvent>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn maintenance<'a>(
            &'a mut self,
            id: &'a str,
        ) -> AssetFuture<'a, Vec<MaintenanceReference>, Self::Error> {
            let rows = if id == "asset-with-maintenance" {
                vec![MaintenanceReference {
                    id: "work-1".into(),
                    title: "Maintenance Title".into(),
                    status: "open".into(),
                    priority: "normal".into(),
                    owner_id: "user-1".into(),
                    scheduled_at: None,
                    version: 1,
                }]
            } else {
                Vec::new()
            };
            Box::pin(async move { Ok(rows) })
        }

        fn finance<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> AssetFuture<'a, Option<FinanceAsset>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }

        fn retirement_requester<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> AssetFuture<'a, Option<UserId>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }

        fn has_posted_disposal<'a>(
            &'a mut self,
            _finance_asset_id: Option<&'a str>,
        ) -> AssetFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(false) })
        }

        fn apply_change<'a>(
            &'a mut self,
            _id: &'a str,
            _change: &'a AssetChange,
            _transition: &'a AssetTransition,
        ) -> AssetFuture<'a, (AssetChangeResult, Self::Receipt), Self::Error> {
            Box::pin(async move { Err(BusinessError::invalid("STUB", "stub")) })
        }

        fn register<'a>(
            &'a mut self,
            _id: &'a str,
            _key: &'a str,
            _asset: &'a NewAsset,
            _at: i64,
        ) -> AssetFuture<'a, (AssetChangeResult, Self::Receipt), Self::Error> {
            Box::pin(async move { Err(BusinessError::invalid("STUB", "stub")) })
        }

        fn currency_scale<'a>(
            &'a mut self,
            _currency: &'a str,
        ) -> AssetFuture<'a, Option<u32>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[tokio::test]
    async fn detail_returns_full_record_outside_workspace_window() {
        let mut repo = Repo {
            by_id: Some(asset("asset-target")),
            window: vec![asset("asset-recent")],
            nodes: Vec::new(),
            asset_calls: 0,
        };
        let detail = asset_detail(
            &actor(vec!["records.read".into()]),
            &mut repo,
            "asset-target",
        )
        .await
        .unwrap();
        assert_eq!(detail.asset.id, "asset-target");
        assert_eq!(detail.asset.code, "A-1");
        assert_eq!(
            detail.asset.custodian_name.as_deref(),
            Some("Custodian Nine")
        );
        assert_eq!(detail.asset.version, 3);
        assert_eq!(repo.asset_calls, 1);
    }

    #[tokio::test]
    async fn detail_not_found_when_scoped_read_misses() {
        let mut repo = Repo {
            by_id: None,
            window: vec![asset("asset-target")],
            nodes: Vec::new(),
            asset_calls: 0,
        };
        let error = asset_detail(
            &actor(vec!["records.read".into()]),
            &mut repo,
            "asset-target",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSET_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[tokio::test]
    async fn detail_requires_read_permission_before_any_read() {
        let mut repo = Repo {
            by_id: Some(asset("asset-target")),
            window: Vec::new(),
            nodes: Vec::new(),
            asset_calls: 0,
        };
        let error = asset_detail(&actor(Vec::new()), &mut repo, "asset-target")
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_ACCESS_CHANGED");
        assert_eq!(repo.asset_calls, 0);
    }

    #[tokio::test]
    async fn detail_projects_maintenance_only_for_maintenance_module() {
        let mut allowed = actor(vec!["records.read".into()]);
        allowed.modules.push("maintenance".into());
        let mut repo = Repo {
            by_id: Some(asset("asset-with-maintenance")),
            window: Vec::new(),
            nodes: Vec::new(),
            asset_calls: 0,
        };
        let detail = asset_detail(&allowed, &mut repo, "asset-with-maintenance")
            .await
            .unwrap();
        assert_eq!(detail.asset.code, "A-1");
        assert_eq!(detail.maintenance.len(), 1);
        assert_eq!(detail.maintenance[0].title, "Maintenance Title");

        let mut denied_repo = Repo {
            by_id: Some(asset("asset-with-maintenance")),
            window: Vec::new(),
            nodes: Vec::new(),
            asset_calls: 0,
        };
        let denied = asset_detail(
            &actor(vec!["records.read".into()]),
            &mut denied_repo,
            "asset-with-maintenance",
        )
        .await
        .unwrap();
        assert_eq!(denied.asset.code, "A-1");
        assert!(denied.maintenance.is_empty());
    }

    fn variant(id: &str, category: &str, status: &str) -> Asset {
        let mut item = asset(id);
        item.category = category.to_owned();
        item.lifecycle_status = status.to_owned();
        item
    }

    #[test]
    fn register_filter_matches_search_category_status_and_unit() {
        let item = asset("asset-1");
        let by_name = AssetRegisterFilter::new("asset one", "", "", "").unwrap();
        assert!(by_name.matches(&item));
        let by_code = AssetRegisterFilter::new("a-1", "", "", "").unwrap();
        assert!(by_code.matches(&item));
        let by_lifecycle = AssetRegisterFilter::new("IN_SERVICE", "", "", "").unwrap();
        assert!(by_lifecycle.matches(&item));
        let by_custodian = AssetRegisterFilter::new("CUSTODIAN NINE", "", "", "").unwrap();
        assert!(!by_custodian.matches(&item));
        let by_placement = AssetRegisterFilter::new("shelf", "", "", "").unwrap();
        assert!(!by_placement.matches(&item));
        let by_category_term = AssetRegisterFilter::new("tool", "", "", "").unwrap();
        assert!(!by_category_term.matches(&item));
        let by_condition = AssetRegisterFilter::new("good", "", "", "").unwrap();
        assert!(!by_condition.matches(&item));
        let missed = AssetRegisterFilter::new("missing", "", "", "").unwrap();
        assert!(!missed.matches(&item));
        let exact_category = AssetRegisterFilter::new("", " tool ", "", "").unwrap();
        assert!(exact_category.matches(&item));
        let partial_category = AssetRegisterFilter::new("", "too", "", "").unwrap();
        assert!(!partial_category.matches(&item));
        let exact_status = AssetRegisterFilter::new("", "", "in_service", "").unwrap();
        assert!(exact_status.matches(&item));
        let wrong_status = AssetRegisterFilter::new("", "", "retired", "").unwrap();
        assert!(!wrong_status.matches(&item));
        let by_branch = AssetRegisterFilter::new("", "", "", "branch-1").unwrap();
        assert!(by_branch.matches(&item));
        let mut department_item = asset("asset-2");
        department_item.department_id = Some("dept-9".to_owned());
        let by_department = AssetRegisterFilter::new("", "", "", "dept-9").unwrap();
        assert!(by_department.matches(&department_item));
        let wrong_unit = AssetRegisterFilter::new("", "", "", "dept-9").unwrap();
        assert!(!wrong_unit.matches(&item));
        assert!(AssetRegisterFilter::default().matches(&item));
    }

    fn node(id: &str, branch_id: Option<&str>) -> NodeOption {
        NodeOption {
            id: id.to_owned(),
            kind: "department".into(),
            display_name: id.to_owned(),
            branch_id: branch_id.map(str::to_owned),
        }
    }

    #[test]
    fn register_filter_expands_unit_over_actor_scoped_descendants() {
        let nodes = vec![
            node("branch-1", None),
            node("dept-9", Some("branch-1")),
            node("dept-sub", Some("dept-9")),
            node("dept-other", Some("branch-2")),
        ];
        let mut descendant = asset("asset-desc");
        descendant.branch_id = "branch-2".into();
        descendant.department_id = Some("dept-9".into());
        let mut deep = asset("asset-deep");
        deep.branch_id = "branch-2".into();
        deep.department_id = Some("dept-sub".into());
        let mut foreign = asset("asset-foreign");
        foreign.branch_id = "branch-2".into();
        foreign.department_id = Some("dept-other".into());
        let filter = AssetRegisterFilter::new("", "", "", "branch-1").unwrap();
        let rows = || vec![descendant.clone(), deep.clone(), foreign.clone()];
        let ids = |items: Vec<Asset>| {
            items
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<_>>()
        };
        let unscoped = actor(vec!["records.read".into()]);
        assert_eq!(
            ids(filter.apply_scoped(rows(), &nodes, &unscoped)),
            vec!["asset-desc".to_owned(), "asset-deep".to_owned()]
        );
        let mut branch_scoped = actor(vec!["records.read".into()]);
        branch_scoped.branch_id = Some(RecordId::new("branch-1").unwrap());
        assert_eq!(
            ids(filter.apply_scoped(rows(), &nodes, &branch_scoped)),
            vec!["asset-desc".to_owned()]
        );
        let mut department_scoped = actor(vec!["records.read".into()]);
        department_scoped.department_id = Some(RecordId::new("dept-9").unwrap());
        assert_eq!(
            ids(filter.apply_scoped(rows(), &nodes, &department_scoped)),
            vec!["asset-desc".to_owned()]
        );
        let mut direct = asset("asset-direct");
        direct.department_id = Some("dept-9".into());
        let foreign_unit = AssetRegisterFilter::new("", "", "", "branch-2").unwrap();
        assert!(
            ids(foreign_unit.apply_scoped(vec![direct.clone()], &nodes, &department_scoped)).is_empty()
        );
        assert_eq!(
            ids(filter.apply_scoped(vec![direct], &nodes, &department_scoped)),
            vec!["asset-direct".to_owned()]
        );
        assert_eq!(
            ids(AssetRegisterFilter::default().apply_scoped(rows(), &nodes, &branch_scoped)),
            vec!["asset-desc".to_owned(), "asset-deep".to_owned(), "asset-foreign".to_owned()]
        );
    }

    #[test]
    fn register_filter_rejects_overlong_parts() {
        let long = "a".repeat(201);
        for filter in [
            AssetRegisterFilter::new(&long, "", "", ""),
            AssetRegisterFilter::new("", &long, "", ""),
            AssetRegisterFilter::new("", "", &long, ""),
            AssetRegisterFilter::new("", "", "", &long),
        ] {
            assert_eq!(
                filter.unwrap_err().code,
                "ASSET_REGISTER_FILTER_INVALID"
            );
        }
        assert!(AssetRegisterFilter::new(&"é".repeat(200), "", "", "").is_ok());
    }

    #[tokio::test]
    async fn workspace_filtered_applies_after_permission_checks() {
        let filter = AssetRegisterFilter::new("", "tool", "", "").unwrap();
        let mut repo = Repo {
            by_id: None,
            window: vec![
                variant("asset-1", "tool", "in_service"),
                variant("asset-2", "motor", "in_service"),
            ],
            nodes: Vec::new(),
            asset_calls: 0,
        };
        let workspace = asset_workspace_filtered(
            &actor(vec!["records.read".into()]),
            &mut repo,
            &filter,
        )
        .await
        .unwrap();
        assert_eq!(workspace.items.len(), 1);
        assert_eq!(workspace.items[0].id, "asset-1");

        let mut repo = Repo {
            by_id: None,
            window: vec![
                variant("asset-1", "tool", "in_service"),
                variant("asset-2", "motor", "in_service"),
            ],
            nodes: Vec::new(),
            asset_calls: 0,
        };
        let error = asset_workspace_filtered(&actor(Vec::new()), &mut repo, &filter)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_ACCESS_CHANGED");
        assert_eq!(repo.window.len(), 2);

        let mut limited = actor(vec!["records.read".into()]);
        limited.modules.clear();
        let mut repo = Repo {
            by_id: None,
            window: vec![variant("asset-1", "tool", "in_service")],
            nodes: Vec::new(),
            asset_calls: 0,
        };
        let error = asset_workspace_filtered(&limited, &mut repo, &filter)
            .await
            .unwrap_err();
        assert_eq!(error.code, "MODULE_FORBIDDEN");
        assert_eq!(repo.window.len(), 1);
    }

    #[tokio::test]
    async fn workspace_filtered_expands_unit_over_scoped_nodes() {
        let filter = AssetRegisterFilter::new("", "", "", "branch-1").unwrap();
        let mut descendant = asset("asset-desc");
        descendant.branch_id = "branch-2".into();
        descendant.department_id = Some("dept-9".into());
        let mut scoped_actor = actor(vec!["records.read".into()]);
        scoped_actor.branch_id = Some(RecordId::new("branch-1").unwrap());
        let mut repo = Repo {
            by_id: None,
            window: vec![descendant, asset("asset-direct")],
            nodes: vec![node("branch-1", None), node("dept-9", Some("branch-1"))],
            asset_calls: 0,
        };
        let workspace = asset_workspace_filtered(&scoped_actor, &mut repo, &filter)
            .await
            .unwrap();
        assert_eq!(
            workspace
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["asset-desc", "asset-direct"]
        );
        assert_eq!(workspace.nodes.len(), 2);
    }
}
