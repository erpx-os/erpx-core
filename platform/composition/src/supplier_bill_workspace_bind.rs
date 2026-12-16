//! Composition bind for the native Procurement supplier-bill workspace read.
//!
//! The gateway resolves the Account session into the `x-erpx-context-*`
//! headers; [`SupplierBillWorkspaceActorPortImpl`] turns them into the
//! proof-derived [`WorkspaceActor`] and enforces purchased history
//! admission (`supply.purchasing`, history purpose) before the owner read
//! runs. Admission executes inside a serializable [`PgUnitOfWork`] unit on
//! the holding pool because the Commercial reader requires a serializable
//! transaction; the owner read then runs in its own unit in the Pg backend.
//! Resolution failures are errors, never a default actor.
use erpx_commercial_server::public::asset_package_mode::{
    ResolvedPackageEnvironment, resolve_assets_package_mode,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    current_package_catalogue,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis};
use erpx_procurement_server::public::native_r3_supplier_bill_workspace::{
    SupplierBillWorkspaceActorPort, SupplierBillWorkspaceHttpFuture, SupplierBillWorkspaceHttpRequest,
    WorkspaceActor,
};
use std::time::{SystemTime, UNIX_EPOCH};

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_EXPIRES_AT: HeaderName = HeaderName::from_static("x-erpx-context-expires-at");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch-id");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department-id");

/// Retained bill foundations, mirroring `procurement.rs` capture admission.
const BILL_FOUNDATIONS: [&str; 3] = [
    "supply.purchasing",
    "supply.receiving",
    "finance.inventory-valuation",
];

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SUPPLIER_BILL_WORKSPACE_UNAUTHENTICATED",
        "Sign in with a current work context.",
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "SUPPLIER_BILL_WORKSPACE_REQUEST_INVALID",
        "Use one bounded supplier-bill workspace read.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLIER_BILL_WORKSPACE_UNAVAILABLE",
        "The Procurement supplier-bill workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn header<'a>(headers: &'a HeaderMap, name: HeaderName) -> Result<&'a str, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unauthenticated());
    }
    first
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(unauthenticated)
}

fn number(headers: &HeaderMap, name: HeaderName) -> Result<i64, BusinessError> {
    header(headers, name)?.parse::<i64>().map_err(|_| request_invalid())
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let value = header(headers, name)?;
    if value == "-" {
        return Ok(None);
    }
    Ok(Some(value.to_owned()))
}

fn now_millis() -> TimestampMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    TimestampMillis::new(millis)
}

/// `ERPX_COMMERCE_PACKAGE_ENFORCEMENT` resolution, mirroring the retained
/// TS `commercePackageEnforcementMode` (disabled unless explicitly set,
/// and only honored in the local environment).
fn purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw = std::env::var_os("ERPX_COMMERCE_PACKAGE_ENFORCEMENT");
    resolve_assets_package_mode(
        raw.as_deref().map(|value| value.to_str().unwrap_or("")),
        || {
            Ok(ResolvedPackageEnvironment::from_trusted_runtime(
                std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
            ))
        },
    )
}

/// Actor port: header-derived actor plus purchased history admission in a
/// serializable unit on the holding pool (never a default actor).
pub struct SupplierBillWorkspaceActorPortImpl {
    unit: PgUnitOfWork,
    holding_id: HoldingId,
}

impl SupplierBillWorkspaceActorPortImpl {
    pub fn new(pool: DatabasePool, holding_id: HoldingId) -> Self {
        Self {
            unit: PgUnitOfWork::new(pool),
            holding_id,
        }
    }
}

impl SupplierBillWorkspaceActorPort for SupplierBillWorkspaceActorPortImpl {
    fn resolve<'a>(
        &'a self,
        request: SupplierBillWorkspaceHttpRequest<'a>,
    ) -> SupplierBillWorkspaceHttpFuture<'a, WorkspaceActor> {
        Box::pin(async move {
            let headers = request.headers;
            let revision = number(headers, CONTEXT_REVISION)?;
            let assignment_version = number(headers, CONTEXT_ASSIGNMENT_VERSION)?;
            if revision < 0 || assignment_version < 1 {
                return Err(request_invalid());
            }
            // Assignment identity is required context even though the
            // workspace actor does not carry it (parity with rfq_bind).
            let _assignment = header(headers, CONTEXT_ASSIGNMENT)?;
            let permissions = header(headers, CONTEXT_PERMISSIONS)?
                .split(',')
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect();
            let actor = WorkspaceActor {
                user_id: header(headers, CONTEXT_USER)?.to_owned(),
                company_id: CompanyId::new(header(headers, CONTEXT_COMPANY)?.to_owned())?,
                branch_id: optional_id(headers, CONTEXT_BRANCH)?,
                department_id: optional_id(headers, CONTEXT_DEPARTMENT)?,
                permissions,
                expires_at: number(headers, CONTEXT_EXPIRES_AT)?,
            };
            let mode = purchase_mode()?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok(actor);
            }
            let company_id = actor.company_id.clone();
            let holding_id = self.holding_id.clone();
            self.unit
                .run(TransactionOptions::default(), move |connection| {
                    let holding_id = holding_id.clone();
                    let company_id = company_id.clone();
                    Box::pin(async move {
                        let catalogue = current_package_catalogue()?;
                        let mut reader = PgCompanyPurchaseReader::new(
                            holding_id.clone(),
                            company_id.clone(),
                            connection,
                            &catalogue,
                        );
                        reader
                            .inspect(
                                &PurchaseRequest {
                                    capabilities: BILL_FOUNDATIONS
                                        .iter()
                                        .map(|value| (*value).to_owned())
                                        .collect(),
                                    purpose: CapabilityPurpose::History,
                                    mode,
                                },
                                now_millis(),
                            )
                            .await?
                            .require_allowed()?;
                        Ok(())
                    })
                })
                .await
                .map_err(business)?;
            Ok(actor)
        })
    }
}
