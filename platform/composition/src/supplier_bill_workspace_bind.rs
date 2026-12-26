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
use crate::http_scope::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis};
use erpx_procurement_server::public::native_r3_supplier_bill_workspace::{
    SupplierBillWorkspaceActorPort, SupplierBillWorkspaceHttpFuture, SupplierBillWorkspaceHttpRequest,
    WorkspaceActor,
};
use sqlx::PgConnection;
use std::sync::Arc;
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

const READ_PERMISSION: &str = "finance.read";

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

fn header(headers: &HeaderMap, name: HeaderName) -> Result<&str, BusinessError> {
    bounded_header(headers, name, 200)
}

fn bounded_header(
    headers: &HeaderMap,
    name: HeaderName,
    max: usize,
) -> Result<&str, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unauthenticated());
    }
    first
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= max)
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

fn header_actor(headers: &HeaderMap) -> Result<Option<WorkspaceActor>, BusinessError> {
    if headers.get_all(CONTEXT_USER).iter().count() == 0 {
        return Ok(None);
    }
    let revision = number(headers, CONTEXT_REVISION)?;
    let assignment_version = number(headers, CONTEXT_ASSIGNMENT_VERSION)?;
    if revision < 0 || assignment_version < 1 {
        return Err(request_invalid());
    }
    let _assignment = header(headers, CONTEXT_ASSIGNMENT)?;
    let permissions = bounded_header(headers, CONTEXT_PERMISSIONS, 8192)?
        .split(',')
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect();
    Ok(Some(WorkspaceActor {
        user_id: header(headers, CONTEXT_USER)?.to_owned(),
        company_id: CompanyId::new(header(headers, CONTEXT_COMPANY)?.to_owned())?,
        branch_id: optional_id(headers, CONTEXT_BRANCH)?,
        department_id: optional_id(headers, CONTEXT_DEPARTMENT)?,
        permissions,
        expires_at: number(headers, CONTEXT_EXPIRES_AT)?,
    }))
}

fn workspace_actor_from(current: &AuthorizedWorkContext) -> WorkspaceActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    WorkspaceActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: current.expires_at(),
    }
}

#[derive(Clone, Copy)]
struct BillWorkspaceSources;

impl HoldingWorkSourcePreparation for BillWorkspaceSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// Actor port: header-derived actor plus purchased history admission in a
/// serializable unit on the holding pool (never a default actor).
pub struct SupplierBillWorkspaceActorPortImpl {
    unit: PgUnitOfWork,
    holding_id: HoldingId,
    policy: Option<Arc<AccountPolicy>>,
    authorizer: Option<Arc<HoldingWorkAuthorizer>>,
    scopes: Option<Arc<dyn BusinessScopeSlugs>>,
}

impl SupplierBillWorkspaceActorPortImpl {
    pub fn new(pool: DatabasePool, holding_id: HoldingId) -> Self {
        Self {
            unit: PgUnitOfWork::new(pool),
            holding_id,
            policy: None,
            authorizer: None,
            scopes: None,
        }
    }

    pub fn new_with_session(
        pool: DatabasePool,
        holding_id: HoldingId,
        policy: Arc<AccountPolicy>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        scopes: Arc<dyn BusinessScopeSlugs>,
    ) -> Self {
        Self {
            unit: PgUnitOfWork::new(pool),
            holding_id,
            policy: Some(policy),
            authorizer: Some(authorizer),
            scopes: Some(scopes),
        }
    }

    async fn session_actor(
        &self,
        host: &str,
        headers: &HeaderMap,
    ) -> Result<WorkspaceActor, BusinessError> {
        let (policy, authorizer, scopes) = match (&self.policy, &self.authorizer, &self.scopes) {
            (Some(policy), Some(authorizer), Some(scopes)) => (policy, authorizer, scopes),
            _ => return Err(unauthenticated()),
        };
        let inbound = parse_inbound_account_request(policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let (branch, department) = scopes.slugs(headers)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        let holding_id = self.holding_id.clone();
        authorizer
            .execute_with_sources_deferred(
                host,
                inbound.into_proof(),
                move || captured.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact(READ_PERMISSION.into()),
                    module: Some("procurement".into()),
                    destination: "procurement/supplier-bill-workspace".into(),
                    api: true,
                },
                BillWorkspaceSources,
                move |_connection, current| {
                    let holding_id = holding_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding_id {
                            return Err(unauthenticated().into());
                        }
                        Ok(workspace_actor_from(current))
                    })
                },
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error)
                    if error.kind == FailureKind::Unauthenticated =>
                {
                    unauthenticated()
                }
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
    }
}

impl SupplierBillWorkspaceActorPort for SupplierBillWorkspaceActorPortImpl {
    fn resolve<'a>(
        &'a self,
        request: SupplierBillWorkspaceHttpRequest<'a>,
    ) -> SupplierBillWorkspaceHttpFuture<'a, WorkspaceActor> {
        Box::pin(async move {
            let actor = match header_actor(request.headers)? {
                Some(actor) => actor,
                None => {
                    self.session_actor(request.host, request.headers)
                        .await?
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn stamped() -> HeaderMap {
        headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-permissions", "finance.read,commerce.read"),
            ("x-erpx-context-expires-at", "9999999999999"),
            ("x-erpx-context-branch-id", "-"),
            ("x-erpx-context-department-id", "dept-1"),
        ])
    }

    #[test]
    fn session_read_permission_matches_owner_gate() {
        assert_eq!(READ_PERMISSION, "finance.read");
    }

    #[test]
    fn header_actor_absent_without_user_header() {
        let mut map = stamped();
        map.remove("x-erpx-context-user");
        assert!(header_actor(&map).unwrap().is_none());
    }

    #[test]
    fn header_actor_reads_full_owner_set() {
        let actor = header_actor(&stamped()).unwrap().unwrap();
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.company_id.as_str(), "company-1");
        assert_eq!(actor.branch_id, None);
        assert_eq!(actor.department_id.as_deref(), Some("dept-1"));
        assert_eq!(actor.permissions.len(), 2);
        assert_eq!(actor.expires_at, 9_999_999_999_999);
    }

    #[test]
    fn header_actor_reads_long_permissions() {
        let mut joined = String::from("finance.read,commerce.read,commerce.purchase");
        for i in 0..135 {
            joined.push_str(&format!(",perm{i:03}.read.write"));
        }
        assert!(joined.len() > 200);
        let mut map = stamped();
        map.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_str(&joined).unwrap(),
        );
        let actor = header_actor(&map).unwrap().unwrap();
        assert_eq!(actor.permissions.len(), 138);
        assert!(actor.permissions.iter().any(|value| value == "commerce.read"));
    }

    #[test]
    fn header_actor_oversized_permissions_stays_unauthenticated() {
        let joined = "commerce.read,".repeat(600).trim_end_matches(',').to_owned();
        assert!(joined.len() > 8192);
        let mut map = stamped();
        map.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_str(&joined).unwrap(),
        );
        let error = header_actor(&map).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "SUPPLIER_BILL_WORKSPACE_UNAUTHENTICATED");
    }

    #[test]
    fn header_actor_incomplete_owner_set_stays_unauthenticated() {
        let mut map = stamped();
        map.remove("x-erpx-context-permissions");
        let error = header_actor(&map).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "SUPPLIER_BILL_WORKSPACE_UNAUTHENTICATED");
        let mut duplicated = stamped();
        duplicated.append(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("user-2"),
        );
        let error = header_actor(&duplicated).unwrap_err();
        assert_eq!(error.code, "SUPPLIER_BILL_WORKSPACE_UNAUTHENTICATED");
    }
}
