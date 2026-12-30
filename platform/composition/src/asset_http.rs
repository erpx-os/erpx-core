//! Reference composition backend for the native Assets HTTP router.
//!
//! This file is the exact adapter the shared composition must provide: normal
//! Account session proof, current Holding/Company scope, the serializable owner
//! unit, Workflow receipt/audit/outbox retention and the Finance cost handoff.
use erpx_assets_server::public::asset_http::{
    AssetCommandResponse, AssetDetailResponse, AssetHttpBackend, AssetHttpCommandRequest,
    AssetHttpFuture, AssetHttpReadReply, AssetHttpReadRequest, AssetRenderedContext,
    AssetWorkspaceResponse,
};
use erpx_assets_server::public::asset_http::{AssetHttpCommand, decode_asset_command};
use erpx_assets_server::public::asset_register::{
    AcquisitionCostProvider, AssetActor, AssetChangeResult, AssetCurrencyCatalogue,
    AssetRegisterFilter, AssetRepository, NoCommandLedger, PgAssetRegister, asset_detail,
    asset_workspace_filtered, change_asset, create_asset_in_unit,
    validate_registration_currency,
};
use erpx_assets_server::public::asset_register::{AssetFuture, NewAsset};
use erpx_assets_server::public::native_asset_read::{
    AssetReadActorFuture, AssetReadActorRequest, AssetReadActorSource,
};
#[cfg(feature = "existing-business")]
use erpx_assets_server::public::retirement_work::{
    AssetRetirementWorkEffect, AssetRetirementWorkSource,
};
use erpx_commercial_server::public::{
    asset_package_mode::{ResolvedPackageEnvironment, resolve_assets_package_mode},
    purchases::{
        CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
        PurchaseRequest, current_package_catalogue, lock_purchase_read_sources,
    },
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    command_metadata::project_command_iam,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
#[cfg(feature = "existing-business")]
use erpx_maintenance_server::public::asset_purchase_locks::{
    MaintenanceAssetPurchaseLocks, bind_maintenance_asset_purchase_sources,
    lock_maintenance_asset_purchase_sources,
};
#[cfg(feature = "existing-business")]
use erpx_maintenance_server::public::asset_purchase_record::observe_asset_retirement_work;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandEventScope, CommandField, CommandJson, WorkAuthority, command_fingerprint,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::sync::Arc;

pub type AssetError = PgTransactionError<BusinessError>;

fn asset_create_error(error: AssetError) -> AssetError {
    match error {
        PgTransactionError::Business(ref business)
            if matches!(
                business.code,
                "ASSET_CURRENCY_SCALE_REQUIRED" | "MONEY_PRECISION_EXCEEDED"
            ) =>
        {
            BusinessError::new(
                FailureKind::Unavailable,
                "ASSET_REGISTRATION_MONEY_INTERNAL",
                "The request could not be completed.",
            )
            .into()
        }
        other => other,
    }
}

struct FinanceCurrencyCatalogue;

impl AssetCurrencyCatalogue for FinanceCurrencyCatalogue {
    fn contains(&self, currency: &str) -> Result<bool, BusinessError> {
        erpx_finance_server::public::embedded_currency_rules()
            .map(|rules| rules.contains(currency))
            .map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "CURRENCY_CATALOGUE_UNAVAILABLE",
                    "The currency catalogue is unavailable.",
                )
            })
    }

    fn scale(
        &self,
        currency: &str,
        company_scale: Option<u32>,
    ) -> Result<Option<u32>, BusinessError> {
        let rules = erpx_finance_server::public::embedded_currency_rules().map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "CURRENCY_CATALOGUE_UNAVAILABLE",
                "The currency catalogue is unavailable.",
            )
        })?;
        Ok(rules
            .scale(currency, company_scale.map(i64::from))
            .ok()
            .map(u32::from))
    }
}

#[derive(Clone)]
pub struct AssetHttpConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl AssetHttpConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }
    pub fn company_id(&self) -> &CompanyId {
        &self.company
    }
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
struct AssetSources;

impl HoldingWorkSourcePreparation for AssetSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AssetReadSources(pub(crate) bool);

impl HoldingWorkSourcePreparation for AssetReadSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if self.0 {
                lock_purchase_read_sources(connection).await?;
            }
            Ok(())
        })
    }
}

/// Retire-request preparation. It takes the Maintenance-owned utility fences
/// before the first Holding snapshot and hands the bound witness to the owner
/// adapter, which rechecks it after deferred effects.
#[cfg(feature = "existing-business")]
#[derive(Clone, Default)]
struct AssetCommandSources {
    purchase: bool,
    retirement: bool,
    locks: Arc<std::sync::Mutex<Option<Arc<MaintenanceAssetPurchaseLocks>>>>,
}

#[cfg(feature = "existing-business")]
impl HoldingWorkSourcePreparation for AssetCommandSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if self.purchase {
                lock_purchase_read_sources(connection).await?;
            }
            if !self.retirement {
                return Ok(());
            }
            lock_maintenance_asset_purchase_sources(&mut *connection)
                .await
                .map_err(source_conflict)?;
            let locks = bind_maintenance_asset_purchase_sources(&mut *connection)
                .await
                .map_err(source_conflict)?;
            *self
                .locks
                .lock()
                .map_err(|_| source_conflict_unavailable())? = Some(Arc::new(locks));
            Ok(())
        })
    }
}

#[cfg(feature = "existing-business")]
fn source_conflict(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        _ => BusinessError::new(
            FailureKind::Conflict,
            "ASSETS_MAINTENANCE_SOURCE_CONFLICT",
            "The Maintenance source changed. Refresh and review again.",
        ),
    }
}

#[cfg(feature = "existing-business")]
fn source_conflict_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_MAINTENANCE_SOURCE_UNAVAILABLE",
        "The Maintenance source is unavailable.",
    )
}

#[cfg(feature = "existing-business")]
struct MaintenanceRetirementSource {
    locks: Arc<MaintenanceAssetPurchaseLocks>,
}

#[cfg(feature = "existing-business")]
struct MaintenanceRetirementEffect {
    locks: Arc<MaintenanceAssetPurchaseLocks>,
    asset_id: String,
    clear: bool,
}

#[cfg(feature = "existing-business")]
impl AssetRetirementWorkEffect for MaintenanceRetirementEffect {
    fn is_clear(&self) -> bool {
        self.clear
    }
    fn require_current<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> AssetFuture<'a, (), AssetError> {
        Box::pin(async move {
            let witness =
                observe_asset_retirement_work(connection, &self.locks, &self.asset_id).await?;
            witness.require_current(connection).await?;
            if witness.is_clear() != self.clear {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ASSET_RETIREMENT_WORK_CHANGED",
                    "The Maintenance work affecting the Asset changed.",
                )
                .into());
            }
            Ok(())
        })
    }
}

#[cfg(feature = "existing-business")]
impl AssetRetirementWorkSource for MaintenanceRetirementSource {
    type Effect = Box<dyn AssetRetirementWorkEffect + 'static>;
    fn observe<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        asset_id: &'a str,
    ) -> AssetFuture<'a, Self::Effect, AssetError> {
        Box::pin(async move {
            let witness = observe_asset_retirement_work(connection, &self.locks, asset_id).await?;
            witness.require_current(connection).await?;
            let effect = MaintenanceRetirementEffect {
                locks: self.locks.clone(),
                asset_id: asset_id.to_owned(),
                clear: witness.is_clear(),
            };
            Ok(Box::new(effect) as Box<dyn AssetRetirementWorkEffect + 'static>)
        })
    }
}

fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ASSETS_SCOPE_REQUIRED",
        "Choose the current authorized Assets workspace.",
    )
}

fn rendered_integer(value: i64) -> Result<i64, BusinessError> {
    if (0..=9_007_199_254_740_991).contains(&value) {
        Ok(value)
    } else {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "ASSETS_CONTEXT_UNAVAILABLE",
            "The current Assets work context is unavailable.",
        ))
    }
}

fn rendered(current: &AuthorizedWorkContext) -> Result<AssetRenderedContext, BusinessError> {
    let selection = current.selection();
    let workspace = selection.workspace();
    let grant = selection.assignment();
    Ok(AssetRenderedContext {
        user_id: current.user_id().as_str().into(),
        holding_id: current.holding_id().as_str().into(),
        company_id: workspace.company_id.as_str().into(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().into()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().into()),
        branch_slug: workspace.branch_slug.clone(),
        department_slug: workspace.department_slug.clone(),
        assignment_id: grant.id.as_str().into(),
        assignment_version: rendered_integer(grant.version)?,
        revision: rendered_integer(selection.revision())?,
        role: grant.role.clone(),
        assignment_scope_kind: match grant.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        modules: current.modules().to_vec(),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: rendered_integer(current.expires_at())?,
    })
}

fn command_actor(current: &AuthorizedWorkContext) -> Result<CommandActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| CommandField::Value(id.as_str().into()))
            .unwrap_or(CommandField::Null),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| CommandField::Value(id.as_str().into()))
            .unwrap_or(CommandField::Null),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selected.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Value(CommandJson::from_serializable(&project_command_iam(
            current,
        )?)?),
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().into()),
    })
}

fn asset_actor(current: &AuthorizedWorkContext) -> Result<AssetActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(AssetActor {
        user_id: current.user_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
    })
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSET_COMMAND_RESULT_UNAVAILABLE",
        "The retained Asset command result is unavailable.",
    )
}

fn read_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_READ_UNAVAILABLE",
        "The Asset register read is unavailable.",
    )
}

fn asset_purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = std::env::var_os("ERPX_ASSETS_PACKAGE_ENFORCEMENT");
    resolve_assets_package_mode(
        mode.as_deref().map(|value| value.to_str().unwrap_or("")),
        || {
            Ok(ResolvedPackageEnvironment::from_trusted_runtime(
                std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
            ))
        },
    )
}

pub(crate) fn asset_purchase(
    read: bool,
) -> Result<(PackageEnforcementMode, Option<Arc<CommercialCatalogue>>), BusinessError> {
    let mode = asset_purchase_mode()?;
    let catalogue = (mode != PackageEnforcementMode::Disabled)
        .then(|| current_package_catalogue().map(Arc::new))
        .transpose()
        .map_err(|_| if read { read_unavailable() } else { unavailable() })?;
    Ok((mode, catalogue))
}

pub(crate) async fn require_register_history(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: Option<&CommercialCatalogue>,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<(), AssetError> {
    if let Some(catalogue) = catalogue {
        let mut reader =
            PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, catalogue);
        let inspection = reader
            .inspect(
                &PurchaseRequest {
                    capabilities: vec!["assets.register".to_owned()],
                    purpose: CapabilityPurpose::History,
                    mode,
                },
                now,
            )
            .await?;
        inspection.require_allowed()?;
    }
    Ok(())
}

fn digest(
    actor: &CommandActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> Result<String, BusinessError> {
    command_fingerprint(
        actor,
        operation,
        record_id,
        &CommandJson::from_serializable(input)?,
    )
}

async fn replay_asset_receipt(
    connection: &mut PgConnection,
    actor: &CommandActor,
    key: &str,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> Result<Option<Value>, AssetError> {
    let row = sqlx::query(
        "SELECT operation,request_hash,result_json FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let saved_operation: String = row.try_get("operation")?;
    let saved_hash: String = row.try_get("request_hash")?;
    if saved_operation != operation || saved_hash != digest(actor, operation, record_id, input)? {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    let result: Option<String> = row.try_get("result_json")?;
    let Some(result) = result else {
        return Err(unavailable().into());
    };
    Ok(Some(
        serde_json::from_str::<Value>(&result).map_err(|_| unavailable())?,
    ))
}

struct Receipt<'a> {
    actor: &'a CommandActor,
    key: &'a str,
    operation: &'a str,
    record_id: &'a str,
    input: &'a Value,
    result: &'a AssetChangeResult,
    at: i64,
}

async fn retain_asset_receipt(
    connection: &mut PgConnection,
    receipt: Receipt<'_>,
) -> Result<(), AssetError> {
    let Receipt {
        actor,
        key,
        operation,
        record_id,
        input,
        result,
        at,
    } = receipt;
    if !(0..=9_007_199_254_740_991).contains(&result.version) {
        return Err(BusinessError::invalid(
            "COMMAND_OUTPUT_INVALID",
            "Provide a valid owner result version.",
        )
        .into());
    }
    let request_hash = digest(actor, operation, record_id, input)?;
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(operation)
    .bind(actor.user_id.as_str())
    .bind(&request_hash)
    .bind(record_id)
    .bind(asset_result_value(operation, result).to_string())
    .bind(at)
    .bind(actor.receipt_authority()?.as_str())
    .fetch_one(&mut *connection)
    .await?;
    if stored != request_hash {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$9,$5,$6,$7,$9,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$2))",
    )
    .bind(format!("asset-audit-{key}"))
    .bind(key)
    .bind(actor.user_id.as_str())
    .bind(actor.assignment_id.as_str())
    .bind(&record_type)
    .bind(record_id)
    .bind(result.version)
    .bind(at)
    .bind(operation)
    .execute(&mut *connection)
    .await?;
    let scope = CommandEventScope::from(actor);
    let payload = actor.outbox_payload(
        record_id,
        result.version,
        if operation == "asset.create" {
            None
        } else {
            Some(result.status.as_str())
        },
        &scope,
    )?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("asset-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(&record_type)
    .bind(record_id)
    .bind(result.version)
    .bind(payload.as_str())
    .bind(at)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

// The retained create command stores only id and version; lifecycle commands
// additionally expose status. Keep that shape in receipts and response data.
fn asset_result_value(operation: &str, result: &AssetChangeResult) -> Value {
    if operation == "asset.create" {
        serde_json::json!({"id": result.id, "version": result.version})
    } else {
        result.value()
    }
}

/// Reference backend. Composition supplies the current Account policy, the
/// Holding authorizer, one exact Company target and the Finance cost port.
pub struct AssetHttpService<C> {
    policy: Arc<AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: AssetHttpConfiguration,
    clock: Arc<C>,
    cost: Arc<dyn AcquisitionCostProvider>,
}

impl<C: Clock + Send + Sync + 'static> AssetHttpService<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: AssetHttpConfiguration,
        clock: Arc<C>,
        cost: Arc<dyn AcquisitionCostProvider>,
    ) -> Self {
        Self {
            policy,
            authorizer,
            configuration,
            clock,
            cost,
        }
    }

    fn access(write: bool) -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: if write {
                "records.write".into()
            } else {
                "records.read".into()
            },
            module: Some("assets".into()),
            destination: "services/assets".into(),
            api: true,
        }
    }

    fn scoped_input<Input>(
        &self,
        input: Input,
        mutation: bool,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company_id().clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope_required());
            }
            request.mutation = mutation;
            Ok(request)
        }
    }

    async fn workspace(
        &self,
        host: &str,
        proof: erpx_identity_access_server::public::DeviceProof,
        input: impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        filter: AssetRegisterFilter,
    ) -> Result<AssetWorkspaceResponse, AssetError> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company_id().clone();
        let clock = self.clock.clone();
        let (mode, catalogue) = asset_purchase(true)?;
        let enforce_purchase = catalogue.is_some();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.scoped_input(input, false),
                Self::access(false),
                AssetReadSources(enforce_purchase),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    let filter = filter.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let actor = asset_actor(current)?;
                        require_register_history(
                            connection,
                            &holding,
                            &company,
                            catalogue.as_deref(),
                            mode,
                            clock.now(),
                        )
                        .await?;
                        let mut repository = PgAssetRegister::new(connection, actor.clone())
                            .with_filter(filter.clone());
                        let data =
                            asset_workspace_filtered(&actor, &mut repository, &filter).await?;
                        Ok(AssetWorkspaceResponse {
                            data,
                            context: rendered(current)?,
                        })
                    })
                },
            )
            .await
    }

    async fn detail(
        &self,
        host: &str,
        proof: erpx_identity_access_server::public::DeviceProof,
        input: impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        id: &str,
    ) -> Result<AssetDetailResponse, AssetError> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company_id().clone();
        let clock = self.clock.clone();
        let (mode, catalogue) = asset_purchase(true)?;
        let enforce_purchase = catalogue.is_some();
        let id = id.to_owned();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.scoped_input(input, false),
                Self::access(false),
                AssetReadSources(enforce_purchase),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let actor = asset_actor(current)?;
                        require_register_history(
                            connection,
                            &holding,
                            &company,
                            catalogue.as_deref(),
                            mode,
                            clock.now(),
                        )
                        .await?;
                        let data = asset_detail(
                            &actor,
                            &mut PgAssetRegister::new(connection, actor.clone()),
                            &id,
                        )
                        .await?;
                        Ok(AssetDetailResponse {
                            data,
                            context: rendered(current)?,
                        })
                    })
                },
            )
            .await
    }

    async fn command_inner(
        &self,
        host: &str,
        proof: erpx_identity_access_server::public::DeviceProof,
        input: impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        raw: Value,
        key: CommandKey,
    ) -> Result<AssetCommandResponse, AssetError> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company_id().clone();
        let clock = self.clock.clone();
        let cost = self.cost.clone();
        let parsed = decode_asset_command(&raw)?;
        let (mode, catalogue) = asset_purchase(false)?;
        #[cfg(feature = "existing-business")]
        let sources = AssetCommandSources {
            purchase: catalogue.is_some(),
            retirement: matches!(
                &parsed,
                AssetHttpCommand::Change { operation, .. }
                    if operation == "asset.retire-request" || operation == "asset.retire-approve"
            ),
            locks: Default::default(),
        };
        #[cfg(feature = "existing-business")]
        let sources_action = sources.clone();
        #[cfg(not(feature = "existing-business"))]
        let sources = AssetSources;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.scoped_input(input, true),
                Self::access(true),
                sources,
                move |connection, current| {
                    #[cfg(feature = "existing-business")]
                    let sources_action = sources_action.clone();
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let cost = cost.clone();
                    let catalogue = catalogue.clone();
                    let raw = raw.clone();
                    let key = key.clone();
                    #[cfg(feature = "existing-business")]
                    let locks = Arc::clone(&sources_action.locks);
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_required().into());
                        }
                        let actor = asset_actor(current)?;
                        let command = command_actor(current)?;
                        let at = clock.now().get();
                        let parsed = decode_asset_command(&raw)?;
                        if matches!(parsed, AssetHttpCommand::Create) {
                            validate_registration_currency(&FinanceCurrencyCatalogue, &raw)?;
                        }
                        let (record_id, operation) = match &parsed {
                            AssetHttpCommand::Create => {
                                (format!("asset-{}", key.as_str()), "asset.create".to_owned())
                            }
                            AssetHttpCommand::Change { id, operation } => {
                                (id.clone(), operation.clone())
                            }
                        };
                        let purchase = if let Some(catalogue) = &catalogue {
                            let replay: bool = sqlx::query_scalar(
                                "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 \
                                 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4)",
                            )
                            .bind(key.as_str())
                            .bind(&operation)
                            .bind(current.user_id().as_str())
                            .bind(company.as_str())
                            .fetch_one(&mut *connection)
                            .await?;
                            let (capability, purpose) = match operation.as_str() {
                                "asset.create" => ("assets.register", CapabilityPurpose::NewWork),
                                "asset.place" => ("assets.custody", CapabilityPurpose::NewWork),
                                _ => ("assets.register", CapabilityPurpose::SettleExisting),
                            };
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding.clone(), company.clone(), connection, catalogue,
                            );
                            let inspection = reader.inspect(&PurchaseRequest {
                                capabilities: vec![capability.to_owned()],
                                purpose: if replay { CapabilityPurpose::History } else { purpose },
                                mode,
                            }, clock.now()).await?;
                            let witness = inspection.require_allowed()?.clone();
                            match operation.as_str() {
                                "asset.link-finance" => current.require_permission("finance.write")?,
                                "asset.retire-approve" => current.require_permission("records.review")?,
                                _ => {}
                            }
                            if matches!(parsed, AssetHttpCommand::Change { .. })
                                && PgAssetRegister::new(connection, actor.clone())
                                    .asset(&record_id)
                                    .await?
                                    .is_none()
                            {
                                return Err(BusinessError::new(
                                    FailureKind::NotFound,
                                    "ASSETS_SOURCE_NOT_FOUND",
                                    "The actual Assets or Maintenance source was not found in this workspace.",
                                ).into());
                            }
                            Some((catalogue, witness))
                        } else {
                            None
                        };
                        if let Some(prior) = replay_asset_receipt(
                            &mut *connection,
                            &command,
                            key.as_str(),
                            &operation,
                            &record_id,
                            &raw,
                        )
                        .await?
                        {
                            return Ok(AssetCommandResponse {
                                data: prior,
                                context: rendered(current)?,
                            });
                        }
                        #[cfg(feature = "existing-business")]
                        let source_locks = Arc::clone(&locks);
                        #[cfg(feature = "existing-business")]
                        let retirement_source = if sources_action.retirement {
                            source_locks
                                .lock()
                                .map_err(|_| source_conflict_unavailable())?
                                .clone()
                                .map(|locks| MaintenanceRetirementSource { locks })
                        } else {
                            None
                        };
                        #[cfg(feature = "existing-business")]
                        let retirement_effect;
                        let mut ledger = NoCommandLedger::<AssetError>::default();
                        let outcome = {
                            let mut register = PgAssetRegister::new(connection, actor.clone())
                                .with_cost_provider(cost);
                            #[cfg(feature = "existing-business")]
                            if let Some(source) = retirement_source {
                                register = register.with_retirement_work_source(source);
                            }
                            let outcome = match parsed {
                                AssetHttpCommand::Create => create_asset_in_unit(
                                    &actor,
                                    &mut register,
                                    &mut ledger,
                                    &FinanceCurrencyCatalogue,
                                    &raw,
                                    key.as_str(),
                                    at,
                                )
                                .await
                                .map_err(asset_create_error)?,
                                AssetHttpCommand::Change { .. } => {
                                    change_asset(
                                        &actor,
                                        &mut register,
                                        &mut ledger,
                                        &record_id,
                                        &raw,
                                        key.as_str(),
                                        at,
                                    )
                                    .await?
                                }
                            };
                            #[cfg(feature = "existing-business")]
                            {
                                retirement_effect = register.take_retirement_work_effect();
                            }
                            outcome
                        };
                        let receipt = outcome.receipt;
                        retain_asset_receipt(
                            connection,
                            Receipt {
                                actor: &command,
                                key: key.as_str(),
                                operation: &operation,
                                record_id: &record_id,
                                input: &raw,
                                result: &outcome.result,
                                at,
                            },
                        )
                        .await?;
                        if let Some(receipt) = receipt {
                            receipt.require_current(connection).await?;
                        }
                        #[cfg(feature = "existing-business")]
                        if let Some(effect) = retirement_effect {
                            effect.require_current(connection).await?;
                        }
                        if let Some((catalogue, witness)) = purchase {
                            PgCompanyPurchaseReader::new(holding, company, connection, catalogue)
                                .revalidate(&witness, clock.now())
                                .await?
                                .require_allowed()?;
                        }
                        Ok(AssetCommandResponse {
                            data: asset_result_value(&operation, &outcome.result),
                            context: rendered(current)?,
                        })
                    })
                },
            )
            .await
    }
}

#[derive(Clone, Copy, Default)]
pub struct AssetScopeHeaders;

impl AssetScopeHeaders {
    fn slugs(
        &self,
        headers: &axum::http::HeaderMap,
    ) -> Result<(Option<String>, Option<String>), BusinessError> {
        let slug = |key: &'static str| -> Result<Option<String>, BusinessError> {
            let mut values = headers.get_all(key).iter();
            let first = values.next();
            if values.next().is_some() {
                return Err(BusinessError::invalid(
                    "INVALID_WORKSPACE_SELECTOR",
                    "Use one exact workspace selector.",
                ));
            }
            first
                .map(|value| {
                    value
                        .to_str()
                        .ok()
                        .filter(|value| {
                            !value.is_empty()
                                && value.len() <= 128
                                && value.bytes().all(|byte| {
                                    byte.is_ascii_lowercase()
                                        || byte.is_ascii_digit()
                                        || byte == b'-'
                                        || byte == b'_'
                                })
                        })
                        .map(str::to_owned)
                        .ok_or_else(|| {
                            BusinessError::invalid(
                                "INVALID_WORKSPACE_SELECTOR",
                                "Use an exact workspace slug.",
                            )
                        })
                })
                .transpose()
        };
        Ok((
            slug("x-erpx-workspace-branch")?,
            slug("x-erpx-workspace-department")?,
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> AssetHttpBackend for AssetHttpService<C> {
    fn read<'a>(
        &'a self,
        request: AssetHttpReadRequest<'a>,
    ) -> AssetHttpFuture<'a, AssetHttpReadReply> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) = AssetScopeHeaders.slugs(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let proof = inbound.into_proof();
            let company = self.configuration.company_id().clone();
            match request.id {
                Some(id) => self
                    .detail(
                        request.host,
                        proof,
                        move || captured.resolve_read(company),
                        id,
                    )
                    .await
                    .map(|reply| AssetHttpReadReply::Detail(Box::new(reply)))
                    .map_err(unit_error),
                None => self
                    .workspace(
                        request.host,
                        proof,
                        move || captured.resolve_read(company),
                        request.filter,
                    )
                    .await
                    .map(|reply| AssetHttpReadReply::Workspace(Box::new(reply)))
                    .map_err(unit_error),
            }
        })
    }

    fn command<'a>(
        &'a self,
        request: AssetHttpCommandRequest<'a>,
    ) -> AssetHttpFuture<'a, AssetCommandResponse> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) = AssetScopeHeaders.slugs(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            self.command_inner(
                request.host,
                inbound.into_proof(),
                move || captured.resolve(),
                serde_json::from_slice(request.body).map_err(|_| {
                    BusinessError::invalid(
                        "ASSET_COMMAND_REQUIRED",
                        "Choose a current Asset registration or lifecycle action.",
                    )
                })?,
                request.key.clone(),
            )
            .await
            .map_err(unit_error)
        })
    }
}

/// The composition backend can pass through the owner's typed business failure;
/// persistence failures become one bounded unavailable outcome.
#[derive(Clone, Copy, Default)]
pub(crate) struct AssetReadClock;

impl Clock for AssetReadClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .try_into()
                .unwrap_or(i64::MAX),
        )
    }
}

/// Composition-owned actor authority for the native Asset register read. It
/// re-resolves the exact Account/Holding session and current IAM authority; the
/// owner router never accepts an actor from the wire.
pub struct NativeAssetReadActorSource {
    policy: Arc<AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: erpx_platform_shared_server::public::HoldingId,
    company: erpx_platform_shared_server::public::CompanyId,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl NativeAssetReadActorSource {
    pub fn new(
        policy: Arc<AccountPolicy>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: erpx_platform_shared_server::public::HoldingId,
        company: erpx_platform_shared_server::public::CompanyId,
    ) -> Self {
        Self {
            policy,
            authorizer,
            holding,
            company,
            clock: Arc::new(AssetReadClock),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: Some("assets".into()),
            destination: "services/assets".into(),
            api: true,
        }
    }
}

impl AssetReadActorSource for NativeAssetReadActorSource {
    fn actor<'a>(&'a self, request: AssetReadActorRequest<'a>) -> AssetReadActorFuture<'a> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) = AssetScopeHeaders.slugs(request.headers)?;
            let captured = CapturedHoldingMutation::capture(request.headers, branch, department);
            let holding = self.holding.clone();
            let company = self.company.clone();
            let scope_company = company.clone();
            let clock = self.clock.clone();
            let (mode, catalogue) = asset_purchase(true)?;
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || captured.resolve_read(scope_company),
                    Self::access(),
                    AssetReadSources(catalogue.is_some()),
                    move |connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let clock = clock.clone();
                        let catalogue = catalogue.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope_required().into());
                            }
                            require_register_history(
                                connection,
                                &holding,
                                &company,
                                catalogue.as_deref(),
                                mode,
                                clock.now(),
                            )
                            .await
                            .map_err(unit_error)?;
                            Ok(asset_actor(current)?)
                        })
                    },
                )
                .await
                .map_err(unit_error)
        })
    }
}

fn unit_error(error: AssetError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ASSETS_UNAVAILABLE",
            "The physical Asset could not be read or changed.",
        ),
    }
}

#[allow(dead_code)]
fn _assert_backend_send_sync<C: Clock + Send + Sync + 'static>(value: Arc<AssetHttpService<C>>) {
    fn assert_send_sync<T: Send + Sync>(_: &T) {}
    assert_send_sync(&value);
}

#[allow(dead_code)]
fn _assert_serializable<T: Serialize>(_: &T) {}

/// Composition-level Finance acquisition-cost handoff. The snapshot is
/// prepared and persisted by the Finance-owned public port on the same
/// serializable Holding transaction before the Asset register row is written.
pub struct FinanceAssetCost {
    company: CompanyId,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl FinanceAssetCost {
    pub fn new(company: CompanyId, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self { company, clock }
    }
}

fn asset_cost_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ASSET_ACQUISITION_COST_UNAVAILABLE",
            "The Finance acquisition-cost handoff is unavailable.",
        ),
    }
}

struct AssetCostClock<'a>(&'a (dyn Clock + Send + Sync));

impl Clock for AssetCostClock<'_> {
    fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
        self.0.now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_assets_server::public::asset_register::require_independent_retirement_review;
    use erpx_platform_shared_server::public::UserId;

    fn actor(user: &str, permissions: &[&str]) -> AssetActor {
        AssetActor {
            user_id: UserId::new(user).unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            modules: vec!["assets".into()],
        }
    }

    #[test]
    fn retire_approve_requires_current_independent_review_permission() {
        let command = decode_asset_command(&serde_json::json!({
            "id": "asset-1",
            "action": "retire-approve",
            "expectedVersion": 4,
            "reason": "Reviewed and approved"
        }))
        .unwrap();
        assert_eq!(
            command,
            AssetHttpCommand::Change {
                id: "asset-1".into(),
                operation: "asset.retire-approve".into()
            }
        );
        let requester = UserId::new("requester-1").unwrap();
        let reviewer = actor("reviewer-1", &["records.write", "records.review"]);
        reviewer.require("records.review").unwrap();
        require_independent_retirement_review(&requester, &reviewer.user_id).unwrap();
        let revoked = actor("reviewer-1", &["records.write"]);
        let error = revoked.require("records.review").unwrap_err();
        assert_eq!(error.code, "ASSETS_ACCESS_CHANGED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let self_review = actor("requester-1", &["records.write", "records.review"]);
        assert_eq!(
            require_independent_retirement_review(&requester, &self_review.user_id)
                .unwrap_err()
                .code,
            "ASSET_RETIREMENT_REVIEW_INDEPENDENT"
        );
    }
}

impl AcquisitionCostProvider for FinanceAssetCost {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        asset: &'a NewAsset,
    ) -> AssetFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::asset_acquisition_money::lock_asset_acquisition_money_sources(
                connection,
            )
            .await
            .map_err(asset_cost_error)?;
            let prepared =
                erpx_finance_server::public::asset_acquisition_money::prepare_asset_acquisition_money(
                    connection,
                    &self.company,
                    id,
                    &asset.acquired_date,
                    &asset.currency,
                    asset.cost_minor,
                    &AssetCostClock(self.clock.as_ref()),
                )
                .await
                .map_err(asset_cost_error)?;
            prepared
                .persist(connection)
                .await
                .map_err(asset_cost_error)?;
            Ok(())
        })
    }
}
