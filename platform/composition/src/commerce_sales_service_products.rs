//! Composition binds for the native Commerce sales-service-products
//! router: session (Holding work authorizer), purchase, and finance
//! source adapters behind the owner ports.
//!
//! D1: `refresh` receives no headers, so `resolve` caches the device
//! proof, host, and workspace request keyed by
//! `(user_id, company_id, assignment_id)`; `refresh` re-runs the
//! authorizer with the cached proof for a fresh authority read.
//! D2: the finance adapter replicates the TS
//! `salesServiceProductFinanceSource` reads in SQL on one unit
//! (effective joined sales-posting facts, then the reference image).
use erpx_commerce_server::public::sales_service_products_backend::{
    CAPABILITIES, PurchasedAccess, SalesServiceProductFinance, SalesServiceProductsActor,
    SalesServiceProductsBackend, SalesServiceProductsBackendFuture,
    SalesServiceProductsFinancePort, SalesServiceProductsPurchasePort,
    SalesServiceProductsSessionPort, session_required,
};
use erpx_commerce_server::public::sales_service_products_http::{
    SalesServiceProductsHttpRequest, SalesServiceProductsHttpTarget,
    commerce_sales_service_products_http_router,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    current_package_catalogue,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    command_metadata::project_command_iam,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg;
use serde_json::Value;
use sqlx::{Column, PgConnection, Row};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_SALES_SERVICE_PRODUCTS_UNAVAILABLE",
        "The Sales service product catalogue is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn session_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => session_required(),
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn optional_slug(headers: &HeaderMap, name: &str) -> Result<Option<String>, BusinessError> {
    match header_str(headers, name) {
        None => Ok(None),
        Some(value)
            if !value.is_empty()
                && value.len() <= 128
                && value.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_')
                }) =>
        {
            Ok(Some(value.to_owned()))
        }
        Some(_) => Err(session_required()),
    }
}

async fn assert_modules(
    connection: &mut PgConnection,
    company_id: &str,
    write: bool,
) -> Result<(), BusinessError> {
    for module in ["sales", "finance"] {
        assert_production_module_enabled_pg(connection, company_id, module)
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => session_required(),
            })?;
    }
    if write {
        assert_production_module_enabled_pg(connection, company_id, "inventory")
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => session_required(),
            })?;
    }
    Ok(())
}

async fn project_actor(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    write: bool,
    enforce: bool,
) -> Result<SalesServiceProductsActor, BusinessError> {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    let iam =
        serde_json::to_value(project_command_iam(current)?).map_err(|_| session_required())?;
    let object = iam.as_object().ok_or_else(session_required)?;
    let permissions: Vec<String> = object
        .get("permissions")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    if enforce {
        current.require_permission("commerce.read")?;
        current.require_permission("commerce.sales")?;
        if write {
            current.require_permission("inventory.prepare")?;
        }
    }
    assert_modules(connection, workspace.company_id.as_str(), write).await?;
    let has = |permission: &str| permissions.iter().any(|value| value == permission);
    Ok(SalesServiceProductsActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: object.get("authority").cloned().unwrap_or(Value::Null),
        iam,
        commerce_read: has("commerce.read"),
        commerce_sales: has("commerce.sales"),
        inventory_prepare: has("inventory.prepare"),
    })
}

fn authorization_request() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::SelectedAssignment,
        module: Some("sales".to_owned()),
        destination: "commerce/sales-service-products".to_owned(),
        api: true,
    }
}

type CacheKey = (String, String, String);
type CachedProof = (String, DeviceProof, HoldingWorkspaceRequest);

/// Session proof for one Holding: inbound Account proof -> selected-work
/// authorization -> sales-service-products actor projection. Resolve
/// caches the proof for the backend's `refresh` re-resolution (D1).
pub(crate) struct SalesServiceProductsSessionAdapter {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    cache: Mutex<HashMap<CacheKey, CachedProof>>,
}

impl SalesServiceProductsSessionAdapter {
    pub(crate) fn new(authorizer: Arc<HoldingWorkAuthorizer>, policy: Arc<AccountPolicy>) -> Self {
        Self {
            authorizer,
            policy,
            cache: Mutex::new(HashMap::new()),
        }
    }
}

impl SalesServiceProductsSessionPort for SalesServiceProductsSessionAdapter {
    fn resolve<'a>(
        &'a self,
        request: SalesServiceProductsHttpRequest<'a>,
    ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductsActor> {
        Box::pin(async move {
            let headers = request.headers;
            let inbound = parse_inbound_account_request(&self.policy, headers)
                .map_err(|_| session_required())?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(session_required());
            }
            let company_id = CompanyId::new(
                header_str(headers, "x-erpx-context-company")
                    .ok_or_else(session_required)?
                    .to_owned(),
            )
            .map_err(|_| session_required())?;
            let workspace = HoldingWorkspaceRequest {
                company_id,
                branch_slug: optional_slug(headers, "x-erpx-workspace-branch")?,
                department_slug: optional_slug(headers, "x-erpx-workspace-department")?,
                expected: None,
                mutation: false,
            };
            let proof = inbound.into_proof();
            let cached = (request.host.to_owned(), proof.clone(), workspace.clone());
            let actor = self
                .authorizer
                .execute(
                    request.host,
                    proof,
                    workspace,
                    authorization_request(),
                    move |connection, current| {
                        Box::pin(async move {
                            project_actor(connection, current, false, false)
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map_err(session_error)?;
            let key = (
                actor.user_id.clone(),
                actor.company_id.clone(),
                actor.assignment_id.clone(),
            );
            self.cache
                .lock()
                .map_err(|_| session_required())?
                .insert(key, cached);
            Ok(actor)
        })
    }

    fn refresh<'a>(
        &'a self,
        actor: &'a SalesServiceProductsActor,
        write: bool,
    ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductsActor> {
        Box::pin(async move {
            let key = (
                actor.user_id.clone(),
                actor.company_id.clone(),
                actor.assignment_id.clone(),
            );
            let cached = self
                .cache
                .lock()
                .map_err(|_| session_required())?
                .get(&key)
                .cloned();
            let Some((host, proof, workspace)) = cached else {
                return Err(session_required());
            };
            self.authorizer
                .execute(
                    &host,
                    proof,
                    workspace,
                    authorization_request(),
                    move |connection, current| {
                        Box::pin(async move {
                            project_actor(connection, current, write, true)
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map_err(session_error)
        })
    }
}

fn now() -> TimestampMillis {
    TimestampMillis::new(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
            .unwrap_or(0),
    )
}

/// Commercial purchased-access reads for one Holding on its own pool,
/// for every requested capability and purpose, in enforced mode.
pub(crate) struct SalesServiceProductsPurchaseAdapter {
    holding: HoldingId,
    pool: DatabasePool,
}

impl SalesServiceProductsPurchaseAdapter {
    pub(crate) fn new(holding: HoldingId, pool: DatabasePool) -> Self {
        Self { holding, pool }
    }
}

impl SalesServiceProductsPurchasePort for SalesServiceProductsPurchaseAdapter {
    fn access<'a>(
        &'a self,
        company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, Vec<PurchasedAccess>> {
        let company_id = company_id.to_owned();
        let holding = self.holding.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let holding = holding.clone();
                Box::pin(async move {
                    let catalogue = current_package_catalogue()?;
                    let company = CompanyId::new(company_id)?;
                    let capabilities: Vec<String> =
                        CAPABILITIES.iter().map(|c| (*c).to_owned()).collect();
                    let mut reader = PgCompanyPurchaseReader::new(
                        holding,
                        company,
                        connection,
                        &catalogue,
                    );
                    let history = reader
                        .inspect(
                            &PurchaseRequest {
                                capabilities: capabilities.clone(),
                                purpose: CapabilityPurpose::History,
                                mode: PackageEnforcementMode::Enforced,
                            },
                            now(),
                        )
                        .await?;
                    let new_work = reader
                        .inspect(
                            &PurchaseRequest {
                                capabilities,
                                purpose: CapabilityPurpose::NewWork,
                                mode: PackageEnforcementMode::Enforced,
                            },
                            now(),
                        )
                        .await?;
                    Ok(CAPABILITIES
                        .iter()
                        .map(|capability| {
                            let allowed = |inspection: &erpx_commercial_server::public::purchases::PurchaseInspection| {
                                inspection
                                    .access
                                    .iter()
                                    .find(|access| access.capability == *capability)
                                    .map(|access| access.allowed_by_mode)
                                    .unwrap_or(false)
                            };
                            PurchasedAccess {
                                history: allowed(&history),
                                new_work: allowed(&new_work),
                            }
                        })
                        .collect())
                })
            })
            .await
            .map_err(business)
        })
    }

    fn confirm_history<'a>(
        &'a self,
        company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, ()> {
        let company_id = company_id.to_owned();
        let holding = self.holding.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let holding = holding.clone();
                Box::pin(async move {
                    let catalogue = current_package_catalogue()?;
                    let company = CompanyId::new(company_id)?;
                    let mut reader =
                        PgCompanyPurchaseReader::new(holding, company, connection, &catalogue);
                    let inspection = reader
                        .inspect(
                            &PurchaseRequest {
                                capabilities: CAPABILITIES
                                    .iter()
                                    .map(|c| (*c).to_owned())
                                    .collect(),
                                purpose: CapabilityPurpose::History,
                                mode: PackageEnforcementMode::Enforced,
                            },
                            now(),
                        )
                        .await?;
                    if inspection
                        .access
                        .iter()
                        .any(|access| !access.allowed_by_mode)
                    {
                        return Err(PgTransactionError::Business(unavailable()));
                    }
                    Ok(())
                })
            })
            .await
            .map_err(business)
        })
    }
}

// TS `finance_rd_commerce_settings_image` (single company bind).
const SETTINGS_SQL: &str = "SELECT s.*,c.base_currency,d.id approved_sales_defaults_id,COALESCE(d.receivable_account_id,s.receivable_account_id) receivable_account_id,COALESCE(d.revenue_account_id,s.revenue_account_id) revenue_account_id,CASE WHEN d.id IS NOT NULL THEN d.tax_account_id ELSE s.output_tax_account_id END output_tax_account_id FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id AND c.status='active' LEFT JOIN finance_sales_defaults d ON d.company_id=s.company_id AND d.chart_id=s.chart_id AND d.currency=s.currency AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) WHERE s.company_id=$1";
// TS `finance_rd_commerce_sales_defaults` fallback (single company bind).
const SALES_DEFAULTS_SQL: &str = "SELECT d.company_id,d.chart_id,d.currency,c.base_currency,d.id approved_sales_defaults_id,d.receivable_account_id,d.revenue_account_id,d.tax_account_id output_tax_account_id,NULL::text inventory_account_id,NULL::text cogs_account_id,NULL::text clearing_account_id,NULL::text payable_account_id,NULL::text input_tax_account_id,NULL::text cash_account_id FROM finance_sales_defaults d JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=d.company_id AND c.status='active' WHERE d.company_id=$1 AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) ORDER BY d.created_at DESC,d.id LIMIT 1";
// TS `finance_rd_sales_service_reference_image` (all binds are the company).
const REFERENCE_SQL: &str = "SELECT jsonb_build_object('charts',COALESCE((SELECT jsonb_agg(to_jsonb(c) ORDER BY c.id) FROM finance_charts c WHERE c.company_id=$1),'[]'::jsonb),'accounts',COALESCE((SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM finance_accounts a WHERE a.company_id=$1),'[]'::jsonb),'defaults',COALESCE((SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM finance_sales_defaults d WHERE d.company_id=$1),'[]'::jsonb),'settings',(SELECT to_jsonb(s) FROM company_money_settings s WHERE s.company_id=$1),'scales',COALESCE((SELECT jsonb_agg(to_jsonb(s) ORDER BY s.currency) FROM company_currency_scales s WHERE s.company_id=$1),'[]'::jsonb),'rates',COALESCE((SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM company_fx_rates r WHERE r.company_id=$1),'[]'::jsonb))::text image";

fn row_json(row: &sqlx::postgres::PgRow) -> Result<Value, sqlx::Error> {
    let mut map = serde_json::Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = match row.try_get::<Option<String>, _>(index) {
            Ok(Some(text)) => Value::String(text),
            Ok(None) => Value::Null,
            Err(_) => match row.try_get::<Option<i64>, _>(index) {
                Ok(Some(number)) => Value::from(number),
                _ => Value::Null,
            },
        };
        map.insert(column.name().to_owned(), value);
    }
    Ok(Value::Object(map))
}

/// Finance source for one Holding pool: effective joined sales-posting
/// facts plus the reference image, read on one unit (D2).
pub(crate) struct SalesServiceProductsFinanceAdapter {
    pool: DatabasePool,
}

impl SalesServiceProductsFinanceAdapter {
    pub(crate) fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SalesServiceProductsFinancePort for SalesServiceProductsFinanceAdapter {
    fn source<'a>(
        &'a self,
        company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductFinance> {
        let company_id = company_id.to_owned();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                Box::pin(async move {
                    let effective = match sqlx::query(SETTINGS_SQL)
                        .bind(&company_id)
                        .fetch_optional(&mut *connection)
                        .await?
                    {
                        Some(row) => Some(row_json(&row)?),
                        None => match sqlx::query(SALES_DEFAULTS_SQL)
                            .bind(&company_id)
                            .fetch_optional(&mut *connection)
                            .await?
                        {
                            Some(row) => Some(row_json(&row)?),
                            None => None,
                        },
                    };
                    let reference: String = sqlx::query_scalar(REFERENCE_SQL)
                        .bind(&company_id)
                        .fetch_one(&mut *connection)
                        .await?;
                    let effective_currency = effective
                        .as_ref()
                        .and_then(|value| value.get("currency"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let image =
                        serde_json::to_string(&(effective.unwrap_or(Value::Null), reference))
                            .map_err(|_| unavailable())?;
                    Ok(SalesServiceProductFinance {
                        effective_currency,
                        image,
                    })
                })
            })
            .await
            .map_err(business)
        })
    }
}

pub(crate) fn commerce_sales_service_products_backend(
    pool: DatabasePool,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
) -> Arc<SalesServiceProductsBackend> {
    Arc::new(SalesServiceProductsBackend::new(
        pool.clone(),
        Arc::new(SalesServiceProductsSessionAdapter::new(authorizer, policy)),
        Arc::new(SalesServiceProductsPurchaseAdapter::new(
            holding,
            pool.clone(),
        )),
        Arc::new(SalesServiceProductsFinanceAdapter::new(pool)),
    ))
}

pub fn commerce_sales_service_products_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    pool: DatabasePool,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
) -> Result<Router, BusinessError> {
    commerce_sales_service_products_http_router(vec![SalesServiceProductsHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: commerce_sales_service_products_backend(pool, authorizer, policy, holding),
    }])
}
