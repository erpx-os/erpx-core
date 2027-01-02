//! Self-contained L04 Files composition slice for the R3 sanitization attestation.
//!
//! The owner (`erpx_files_server::public::native_r3_attestation`) owns the
//! attestation write, the exact `{ data: AttachmentSetDto }` envelope and the
//! Host/origin allow-list. This module binds exact registered Holding targets,
//! one real Holding pool per Company, the gateway-verified work context
//! (company/user/assignment/branch/department injected by the dev gateway),
//! and the TS `authorizeTarget(..., "write")` authority hardening from
//! `attestation-w25.md` §6: policy-registry lookup, fresh-assignment re-read,
//! per-target permission + holding scope, and owning-row existence/scope.
//! No TypeScript fallback and no second session implementation are introduced
//! here; the TS handler stays until parity is proven (§9 of the design).
//!
//! Lead integration lines:
//! `lib.rs`: `#[cfg(feature = "private-field-api")] pub mod attestation_r3;`
//! `holding_route_mounts.rs`: `router = crate::files_sanitization_attestation::mount(router, config, pools)?;`

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_files_server::public::attachment_create_set::attachment_policy;
use erpx_files_server::public::native_r3_attestation::{
    AttestationAuthority, AttestationCommand, AttestationContext, AttestationExecutor,
    AttestationFuture, AttestationTarget, AttestationTargetConfig, PgAttestationExecutor, WorkActor,
    router as attestation_router, valid_slug,
};
use erpx_identity_access_server::public::{
    account_inbound_http::unique_request_header,
    account_profile_read::valid_user_id,
};
use erpx_platform_runtime_server::public::{
    http_support::HeaderMap,
    postgres::{DatabasePool, PgWorkFuture},
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use serde_json::Value;
use sqlx::PgConnection;
use std::{
    collections::BTreeMap, sync::Arc, time::{SystemTime, UNIX_EPOCH},
};

const CONTEXT_COMPANY: &str = "x-erpx-context-company";
const CONTEXT_USER: &str = "x-erpx-context-user";
const CONTEXT_ASSIGNMENT: &str = "x-erpx-context-assignment";
const WORKSPACE_BRANCH: &str = "x-erpx-workspace-branch";
const WORKSPACE_DEPARTMENT: &str = "x-erpx-workspace-department";
const TARGET_ERROR: &str = "PRIVATE_API_ATTESTATION_R3_TARGET_INVALID";
const POOL_ERROR: &str = "PRIVATE_API_ATTESTATION_R3_POOL_MISMATCH";
const ROUTER_ERROR: &str = "PRIVATE_API_ATTESTATION_R3_ROUTER_INVALID";

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FILES_ATTESTATION_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_ATTESTATION_BACKEND_UNAVAILABLE",
        "The sanitization attestation is unavailable.",
    )
}

/// Same bounded id shape as the sibling `leave_r3` gateway context headers.
fn valid_context_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn optional_context_id(
    headers: &HeaderMap,
    name: &'static str,
) -> Result<Option<String>, BusinessError> {
    match unique_request_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_context_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(scope()),
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AttestationSpec {
    index: usize,
    host: String,
    holding_slug: String,
    origin: String,
    company: String,
}

fn collect_specs(
    entries: &[(&str, &HoldingId, &str)],
    company_of: impl Fn(&HoldingId) -> Option<String>,
) -> Vec<AttestationSpec> {
    entries
        .iter()
        .enumerate()
        .filter_map(|(index, &(host, holding_id, slug))| {
            company_of(holding_id).map(|company| AttestationSpec {
                index,
                host: host.to_owned(),
                holding_slug: slug.to_owned(),
                origin: format!("https://{host}"),
                company,
            })
        })
        .collect()
}

fn specs(config: &DevelopmentApiConfiguration) -> Vec<AttestationSpec> {
    let entries: Vec<(&str, &HoldingId, &str)> = config
        .holdings
        .iter()
        .map(|holding| {
            (
                holding.host.as_str(),
                &holding.registration.holding_id,
                holding.registration.slug.as_str(),
            )
        })
        .collect();
    collect_specs(&entries, |holding_id| {
        config.holding_company(holding_id)
    })
}

fn pool_at<'a, T>(
    spec: &AttestationSpec,
    pools: &'a [T],
) -> Result<&'a T, &'static str> {
    spec.index
        .checked_add(1)
        .and_then(|index| pools.get(index))
        .ok_or(POOL_ERROR)
}

/// Transport-only validation; the owner router repeats it on every request.
/// A Holding without an explicit Company or a repeated Company never reaches a
/// pool, so no cross-Holding write can be dispatched.
fn validate_specs(specs: &[AttestationSpec]) -> Result<(), &'static str> {
    let mut targets = BTreeMap::new();
    let mut companies = BTreeMap::new();
    let mut indexes = BTreeMap::new();
    for spec in specs {
        if spec.host.is_empty()
            || !valid_slug(&spec.holding_slug)
            || spec.origin != format!("https://{}", spec.host)
            || CompanyId::new(&spec.company).is_err()
            || targets
                .insert(
                    (spec.host.clone(), spec.holding_slug.clone()),
                    spec.company.as_str(),
                )
                .is_some()
            || companies.insert(spec.company.clone(), spec.host.as_str()).is_some()
            || indexes.insert(spec.index, spec.company.as_str()).is_some()
        {
            return Err(TARGET_ERROR);
        }
    }
    if specs.is_empty() {
        return Err(TARGET_ERROR);
    }
    Ok(())
}

/// The private gateway verifies the Account session once through
/// `/internal/session-context` and injects the bounded company/user/
/// assignment context headers plus the workspace branch/department headers
/// (dev gateway `native-api-proxy.ts` header injection; no proxy change is
/// needed for this slice). This resolves only those verified facts; it never
/// reads a cookie or mints an identity, exactly like the existing Files
/// wave-1b and Account R3 context ports. A missing assignment fails closed
/// with the scope error; branch/department stay optional like `leave_r3`.
struct GatewayAttestationContext {
    companies: BTreeMap<(String, String), String>,
}

impl GatewayAttestationContext {
    fn new(specs: &[AttestationSpec]) -> Self {
        Self {
            companies: specs
                .iter()
                .map(|spec| {
                    (
                        (spec.host.clone(), spec.holding_slug.clone()),
                        spec.company.clone(),
                    )
                })
                .collect(),
        }
    }
}

impl AttestationContext for GatewayAttestationContext {
    fn work_actor<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> AttestationFuture<'a, WorkActor> {
        Box::pin(async move {
            let company = unique_request_header(headers, CONTEXT_COMPANY)?
                .filter(|value| CompanyId::new(*value).is_ok())
                .ok_or_else(scope)?;
            let user = unique_request_header(headers, CONTEXT_USER)?
                .filter(|value| valid_user_id(value))
                .ok_or_else(scope)?;
            let assignment = unique_request_header(headers, CONTEXT_ASSIGNMENT)?
                .filter(|value| valid_context_id(value))
                .ok_or_else(scope)?;
            let branch_id = optional_context_id(headers, WORKSPACE_BRANCH)?;
            let department_id = optional_context_id(headers, WORKSPACE_DEPARTMENT)?;
            let expected = self
                .companies
                .get(&(host.to_owned(), holding_slug.to_owned()))
                .ok_or_else(not_found)?;
            if expected != company {
                return Err(scope());
            }
            Ok(WorkActor {
                company_id: company.to_owned(),
                user_id: user.to_owned(),
                assignment_id: assignment.to_owned(),
                branch_id,
                department_id,
            })
        })
    }
}

fn authorize_facts(
    company: &str,
    actor_id: &str,
    target: &AttestationTarget<'_>,
) -> Result<(), BusinessError> {
    if target.company_id != company
        || !valid_user_id(actor_id)
        || !valid_context_id(target.assignment_id)
        || target.set_id.is_empty()
        || target.target_type.is_empty()
        || target.target_id.is_empty()
        || target.purpose_key.is_empty()
    {
        return Err(scope());
    }
    Ok(())
}

/// Per-target write permission + forbidden message, TS
/// `authorizeFinanceOperationsAttachmentTarget` for operation `"write"` on
/// the five sanitization target types. Every branch also requires a fresh
/// holding-scope assignment (checked by the authority SQL below).
fn required_permission(target_type: &str) -> Option<(&'static str, &'static str)> {
    match target_type {
        "iam_review" | "iam_migration" => Some((
            "iam.manage",
            "Company IAM authority is required for sanitized access evidence.",
        )),
        "company_release_acceptance" => Some((
            "organization.manage",
            "Company release evidence requires Company authority.",
        )),
        "people_provision_operation" => Some((
            "iam.directory.apply",
            "Company IT provisioning authority is required.",
        )),
        "company_provisioning" => Some((
            "organization.manage",
            "Company provisioning evidence requires Company authority.",
        )),
        _ => None,
    }
}

fn forbidden(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "ATTACHMENT_FORBIDDEN", message)
}

fn assignment_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The file owner is unavailable in your current work role.",
    )
}

fn owner_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The file owner was not found in this Company.",
    )
}

// TS `currentAttachmentActor` fresh re-read, adapted per attestation-w25.md
// §6c.2 option 1: the gateway forwards no role, so the authority reads the
// assignment row by (id, company, user), applies the active/principal and
// scope-node predicates of `pc_current_assignment_policy` verbatim, and
// derives the permission with `iam_role_allows` exactly as that SQL does.
const FRESH_ASSIGNMENT_SQL: &str = "SELECT role,scope_kind,iam_role_allows(role,company_id,$4) allowed FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 AND iam_assignment_active(id,$5) AND iam_principal_active(user_id,company_id,$5) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=$6 OR scope_kind='department' AND scope_node_id=$7)";
// TS `readOwner9` runs these on the Control read-plan
// (`SQL_FINANCE_ATTACHMENT_{REVIEW,MIGRATION}_VERSION`); the authority holds
// the Control pool (`pools[0]`) and runs the same statements there for
// exactness, instead of trusting an unproven Holding-copy parity (§6c.4b).
const OWNER_REVIEW_SQL: &str =
    "SELECT company_id,NULL::text branch_id,NULL::text department_id FROM iam_reviews WHERE id=$1 AND company_id=$2";
const OWNER_MIGRATION_SQL: &str =
    "SELECT company_id,NULL::text branch_id,NULL::text department_id FROM iam_migrations WHERE id=$1 AND company_id=$2";
// Holding-pool owner rows, projections verbatim from the TS owner reads
// (`finance_sql` / `SQL_READ_ATTACHMENT_PROVISION` /
// `SQL_COMPANY_PROVISIONING_ATTACHMENT_OWNER`); the version column is not
// selected because the attestation service discards the returned scope.
const OWNER_RELEASE_SQL: &str =
    "SELECT company_id,NULL::text branch_id,NULL::text department_id FROM company_release_acceptances WHERE id=$1 AND company_id=$2";
const OWNER_PROVISION_OPERATION_SQL: &str =
    "SELECT company_id,NULL::text branch_id,NULL::text department_id FROM people_provision_operations WHERE id=$1 AND company_id=$2";
const OWNER_PROVISIONING_SQL: &str =
    "SELECT company_id,NULL::text branch_id,NULL::text department_id FROM company_provisioning WHERE company_id=$1 AND company_id=$2";

type OwnerRow = (String, Option<String>, Option<String>);

/// Files owning-record write authority, TS `authorizeTarget(..., "write")`
/// parity (attestation-w25.md §6c): cheap registered-company facts, then the
/// policy-registry lookup (the executor preflight already ran it before this
/// call, in TS order), the fresh-assignment re-read (missing/inactive ->
/// 404), the per-target permission + holding-scope check (403), and the
/// owning-row existence + branch/department scope check (404/403). The
/// executor calls this inside the Holding transaction before the set row
/// lock, after preflight and before the draft check — the same position as
/// TS `:505`. The iam owner rows read the Control pool; every other read
/// uses the Holding connection. Any SQL failure fails closed unavailable.
struct HoldingAttestationAuthority {
    company: String,
    control_pool: DatabasePool,
}

impl HoldingAttestationAuthority {
    async fn control_owner_row(
        &self,
        sql: &'static str,
        target: &AttestationTarget<'_>,
    ) -> Result<Option<OwnerRow>, BusinessError> {
        let pool = self.control_pool.raw();
        let mut control = pool.acquire().await.map_err(|_| unavailable())?;
        sqlx::query_as::<_, OwnerRow>(sql)
            .bind(target.target_id)
            .bind(target.company_id)
            .fetch_optional(&mut *control)
            .await
            .map_err(|_| unavailable())
    }
}

impl HoldingAttestationAuthority {
    async fn authorize_inner(
        &self,
        connection: &mut PgConnection,
        actor_id: &str,
        target: &AttestationTarget<'_>,
    ) -> Result<(), BusinessError> {
        authorize_facts(self.company.as_str(), actor_id, target)?;
        attachment_policy(target.target_type, target.purpose_key, target.component_kind)?;
        let (permission, message) = required_permission(target.target_type)
            .ok_or_else(|| forbidden("Your current assignment cannot access files for this record."))?;
        let fresh: Option<(String, String, bool)> = sqlx::query_as(FRESH_ASSIGNMENT_SQL)
            .bind(target.assignment_id)
            .bind(target.company_id)
            .bind(actor_id)
            .bind(permission)
            .bind(now_millis())
            .bind(target.actor_branch_id)
            .bind(target.actor_department_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let Some((_, scope_kind, allowed)) = fresh else {
            return Err(assignment_not_found());
        };
        if !allowed || scope_kind != "holding" {
            return Err(forbidden(message));
        }
        let owner: Option<OwnerRow> = match target.target_type {
            "iam_review" => self.control_owner_row(OWNER_REVIEW_SQL, target).await?,
            "iam_migration" => self.control_owner_row(OWNER_MIGRATION_SQL, target).await?,
            "company_release_acceptance" => sqlx::query_as::<_, OwnerRow>(OWNER_RELEASE_SQL)
                .bind(target.target_id)
                .bind(target.company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?,
            "people_provision_operation" => {
                sqlx::query_as::<_, OwnerRow>(OWNER_PROVISION_OPERATION_SQL)
                    .bind(target.target_id)
                    .bind(target.company_id)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?
            }
            "company_provisioning" => sqlx::query_as::<_, OwnerRow>(OWNER_PROVISIONING_SQL)
                .bind(target.target_id)
                .bind(target.company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?,
            _ => return Err(forbidden(message)),
        };
        let Some((_, row_branch, row_department)) = owner else {
            return Err(owner_not_found());
        };
        if let (Some(actor_branch), Some(row_branch)) =
            (target.actor_branch_id, row_branch.as_deref())
        {
            if actor_branch != row_branch {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ATTACHMENT_SCOPE_FORBIDDEN",
                    "The file owner is outside your Branch scope.",
                ));
            }
        }
        if let (Some(actor_department), Some(row_department)) =
            (target.actor_department_id, row_department.as_deref())
        {
            if actor_department != row_department {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ATTACHMENT_SCOPE_FORBIDDEN",
                    "The file owner is outside your Department scope.",
                ));
            }
        }
        Ok(())
    }
}

impl AttestationAuthority for HoldingAttestationAuthority {
    fn authorize_attestation<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor_id: &'a str,
        target: &'a AttestationTarget<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            self.authorize_inner(connection, actor_id, target)
                .await
                .map_err(Into::into)
        })
    }
}

/// The owner router has one executor for all exact targets. Dispatch by the
/// validated Company id from the resolved context; an unregistered Company
/// fails closed rather than borrowing another Holding's pool.
struct HoldingPoolExecutor {
    executors: BTreeMap<String, Arc<dyn AttestationExecutor>>,
}

impl AttestationExecutor for HoldingPoolExecutor {
    fn attest<'a>(&'a self, command: AttestationCommand<'a>) -> AttestationFuture<'a, Value> {
        let executor = self.executors.get(command.company_id).cloned();
        Box::pin(async move {
            let executor = executor.ok_or_else(unavailable)?;
            executor.attest(command).await
        })
    }
}

fn owner_router(
    context: Arc<dyn AttestationContext>,
    executor: Arc<dyn AttestationExecutor>,
    specs: &[AttestationSpec],
) -> Result<Router, &'static str> {
    attestation_router(
        executor,
        context,
        specs
            .iter()
            .map(|spec| AttestationTargetConfig {
                host: spec.host.clone(),
                holding_slug: spec.holding_slug.clone(),
                public_origin: spec.origin.clone(),
            })
            .collect(),
    )
    .map_err(|_| ROUTER_ERROR)
}

/// Merge the native Files L04 command into the private API router. `pools[0]`
/// is the Control pool; `pools[i + 1]` owns `config.holdings[i]`. Both the
/// authority and the context are built here from exact registered facts; no
/// part of this slice falls back to the retired TypeScript handler.
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err(POOL_ERROR);
    }
    let specs = specs(config);
    validate_specs(&specs)?;
    let control_pool = pools.first().ok_or(POOL_ERROR)?.clone();
    let context: Arc<dyn AttestationContext> = Arc::new(GatewayAttestationContext::new(&specs));
    let mut executors = BTreeMap::new();
    for spec in &specs {
        let pool = pool_at(spec, pools)?;
        let authority: Arc<dyn AttestationAuthority> = Arc::new(HoldingAttestationAuthority {
            company: spec.company.clone(),
            control_pool: control_pool.clone(),
        });
        executors.insert(
            spec.company.clone(),
            Arc::new(PgAttestationExecutor::new(pool.clone(), authority))
                as Arc<dyn AttestationExecutor>,
        );
    }
    let executor: Arc<dyn AttestationExecutor> = Arc::new(HoldingPoolExecutor { executors });
    Ok(router.merge(owner_router(context, executor, &specs)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_files_server::public::native_r3_attestation::AttestationFuture;
    use erpx_platform_runtime_server::public::http_support::{
        Body, Request, StatusCode, body::to_bytes,
    };
    use std::sync::Mutex;
    use tower::ServiceExt;

    fn spec(index: usize, host: &str, slug: &str, company: &str) -> AttestationSpec {
        AttestationSpec {
            index,
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: format!("https://{host}"),
            company: company.to_owned(),
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new()
            .expect("runtime")
            .block_on(future)
    }

    #[test]
    fn targets_are_exact_distinct_and_company_bound() {
        let specs = [
            spec(0, "acme.jesadakorn.com", "acme", "acme-co"),
            spec(1, "northstar.jesadakorn.com", "northstar", "northstar-co"),
        ];
        assert_eq!(validate_specs(&specs), Ok(()));
        let invalid = [
            vec![],
            vec![
                spec(0, "acme.jesadakorn.com", "acme", "acme-co"),
                spec(1, "acme.jesadakorn.com", "acme", "acme-co"),
            ],
            vec![spec(0, "", "acme", "acme-co")],
            vec![spec(0, "acme.jesadakorn.com", "ACME", "acme-co")],
            vec![spec(0, "acme.jesadakorn.com", "acme", "")],
            vec![spec(0, "acme.jesadakorn.com", "acme", "bad\nco")],
            vec![AttestationSpec {
                origin: "https://evil.test".to_owned(),
                ..spec(0, "acme.jesadakorn.com", "acme", "acme-co")
            }],
            vec![
                spec(0, "acme.jesadakorn.com", "acme", "shared-co"),
                spec(1, "northstar.jesadakorn.com", "northstar", "shared-co"),
            ],
        ];
        for case in invalid {
            assert_eq!(validate_specs(&case), Err(TARGET_ERROR));
        }
    }

    #[test]
    fn gateway_context_accepts_only_the_registered_company_and_user() {
        let context = GatewayAttestationContext::new(&[spec(
            0,
            "acme.jesadakorn.com",
            "acme",
            "acme-co",
        )]);
        let mut headers = HeaderMap::new();
        assert_eq!(
            block_on(context.work_actor("acme.jesadakorn.com", "acme", &headers))
                .unwrap_err()
                .code,
            "FILES_ATTESTATION_SCOPE_REQUIRED"
        );
        headers.insert("x-erpx-context-company", "acme-co".parse().unwrap());
        headers.insert("x-erpx-context-user", "user-1".parse().unwrap());
        // Assignment is required for the fresh-assignment authority re-read.
        assert_eq!(
            block_on(context.work_actor("acme.jesadakorn.com", "acme", &headers))
                .unwrap_err()
                .code,
            "FILES_ATTESTATION_SCOPE_REQUIRED"
        );
        headers.insert("x-erpx-context-assignment", "assignment-1".parse().unwrap());
        let actor = block_on(context.work_actor("acme.jesadakorn.com", "acme", &headers)).unwrap();
        assert_eq!(actor.company_id, "acme-co");
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.branch_id, None);
        assert_eq!(actor.department_id, None);
        headers.insert("x-erpx-workspace-branch", "branch-1".parse().unwrap());
        headers.insert("x-erpx-workspace-department", "department-1".parse().unwrap());
        let scoped = block_on(context.work_actor("acme.jesadakorn.com", "acme", &headers)).unwrap();
        assert_eq!(scoped.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scoped.department_id.as_deref(), Some("department-1"));
        headers.insert("x-erpx-workspace-branch", "bad branch!".parse().unwrap());
        assert_eq!(
            block_on(context.work_actor("acme.jesadakorn.com", "acme", &headers))
                .unwrap_err()
                .code,
            "FILES_ATTESTATION_SCOPE_REQUIRED"
        );
        headers.insert("x-erpx-workspace-branch", "branch-1".parse().unwrap());
        headers.append("x-erpx-context-user", "user-2".parse().unwrap());
        assert_eq!(
            block_on(context.work_actor("acme.jesadakorn.com", "acme", &headers))
                .unwrap_err()
                .code,
            "AMBIGUOUS_REQUEST_AUTHORITY"
        );
        headers.insert("x-erpx-context-user", "user-1".parse().unwrap());
        assert_eq!(
            block_on(context.work_actor("other.jesadakorn.com", "acme", &headers))
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
    }

    #[test]
    fn authority_rejects_foreign_company_and_empty_actor() {
        let target = AttestationTarget {
            company_id: "acme-co",
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-1",
            actor_branch_id: None,
            actor_department_id: None,
            set_id: "set-1",
            target_type: "iam_review",
            target_id: "record-1",
            purpose_key: "sanitized_review_evidence",
            component_kind: "record",
            expected_target_version: 1,
            created_by: "user-1",
        };
        assert!(authorize_facts("acme-co", "user-1", &target).is_ok());
        let foreign = AttestationTarget {
            company_id: "other-co",
            ..target.clone()
        };
        assert_eq!(
            authorize_facts("acme-co", "user-1", &foreign)
                .unwrap_err()
                .code,
            "FILES_ATTESTATION_SCOPE_REQUIRED"
        );
        assert!(authorize_facts("acme-co", "", &target).is_err());
        let unassigned = AttestationTarget {
            assignment_id: "",
            ..target.clone()
        };
        assert_eq!(
            authorize_facts("acme-co", "user-1", &unassigned)
                .unwrap_err()
                .code,
            "FILES_ATTESTATION_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn write_permissions_match_ts_finance_operations_branches() {
        for (target_type, permission) in [
            ("iam_review", "iam.manage"),
            ("iam_migration", "iam.manage"),
            ("company_release_acceptance", "organization.manage"),
            ("people_provision_operation", "iam.directory.apply"),
            ("company_provisioning", "organization.manage"),
        ] {
            assert_eq!(required_permission(target_type).map(|(perm, _)| perm), Some(permission));
        }
        assert_eq!(required_permission("project"), None);
        assert_eq!(required_permission(""), None);
    }

    #[derive(Default)]
    struct Probe {
        companies: Mutex<Vec<String>>,
    }

    impl AttestationContext for Probe {
        fn work_actor<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
        ) -> AttestationFuture<'a, WorkActor> {
            Box::pin(async {
                Ok(WorkActor {
                    company_id: "acme-co".to_owned(),
                    user_id: "user-1".to_owned(),
                    assignment_id: "assignment-1".to_owned(),
                    branch_id: None,
                    department_id: None,
                })
            })
        }
    }

    impl AttestationExecutor for Probe {
        fn attest<'a>(
            &'a self,
            command: AttestationCommand<'a>,
        ) -> AttestationFuture<'a, Value> {
            let company = command.company_id.to_owned();
            Box::pin(async move {
                self.companies.lock().unwrap().push(company.clone());
                Ok(serde_json::json!({"id": command.set_id, "state": "draft"}))
            })
        }
    }

    #[tokio::test]
    async fn composed_router_serves_only_the_registered_holding_path() {
        let specs = [spec(0, "acme.jesadakorn.com", "acme", "acme-co")];
        let probe = Arc::new(Probe::default());
        let context: Arc<dyn AttestationContext> = probe.clone();
        let executor: Arc<dyn AttestationExecutor> = probe.clone();
        let router = owner_router(context, executor, &specs).expect("router");
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/holdings/acme/attachment-sets/set-1/sanitization-attestation")
                    .header("host", "acme.jesadakorn.com")
                    .header("origin", "https://acme.jesadakorn.com")
                    .header("idempotency-key", "key_2026-11-28:01")
                    .header("x-erpx-context-company", "acme-co")
                    .header("x-erpx-context-user", "user-1")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"confirmed":true,"note":"reviewed all artifacts"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        assert_eq!(
            &body[..],
            br#"{"data":{"id":"set-1","state":"draft"}}"#
        );
        assert_eq!(*probe.companies.lock().unwrap(), vec!["acme-co".to_owned()]);

        let unregistered = router
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/holdings/acme/attachment-sets/set-1/sanitization-attestation")
                    .header("host", "other.jesadakorn.com")
                    .header("idempotency-key", "key_2026-11-28:01")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unregistered.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn unmapped_holdings_do_not_shift_pool_selection() {
        let h0 = HoldingId::new("h000").unwrap();
        let h1 = HoldingId::new("h001").unwrap();
        let h2 = HoldingId::new("h002").unwrap();
        let h3 = HoldingId::new("h003").unwrap();
        let entries: [(&str, &HoldingId, &str); 4] = [
            ("unset.jesadakorn.com", &h0, "unset"),
            ("acme.jesadakorn.com", &h1, "acme"),
            ("other.jesadakorn.com", &h2, "other"),
            ("northstar.jesadakorn.com", &h3, "northstar"),
        ];
        let specs = collect_specs(&entries, |holding_id| {
            match holding_id.as_str() {
                "h001" => Some("acme-co".to_owned()),
                "h003" => Some("northstar-co".to_owned()),
                _ => None,
            }
        });
        assert_eq!(
            specs
                .iter()
                .map(|spec| (spec.index, spec.company.as_str()))
                .collect::<Vec<_>>(),
            vec![(1, "acme-co"), (3, "northstar-co")]
        );
        assert_eq!(validate_specs(&specs), Ok(()));
        let pools = ["control", "h000", "acme", "h002", "northstar"];
        assert_eq!(pool_at(&specs[0], &pools), Ok(&"acme"));
        assert_eq!(pool_at(&specs[1], &pools), Ok(&"northstar"));
        let out_of_range = spec(4, "other.jesadakorn.com", "other", "other-co");
        assert_eq!(pool_at(&out_of_range, &pools), Err(POOL_ERROR));
        let duplicate_index = [
            spec(1, "acme.jesadakorn.com", "acme", "acme-co"),
            spec(1, "northstar.jesadakorn.com", "northstar", "northstar-co"),
        ];
        assert_eq!(validate_specs(&duplicate_index), Err(TARGET_ERROR));
    }

    #[tokio::test]
    async fn executor_dispatch_never_falls_back_across_companies() {
        let acme = Arc::new(Probe::default());
        let northstar = Arc::new(Probe::default());
        let mut executors: BTreeMap<String, Arc<dyn AttestationExecutor>> = BTreeMap::new();
        executors.insert("acme-co".to_owned(), acme.clone());
        executors.insert("northstar-co".to_owned(), northstar.clone());
        let dispatch = HoldingPoolExecutor { executors };
        let command = |company_id: &'static str| AttestationCommand {
            company_id,
            user_id: "user-1",
            assignment_id: "assignment-1",
            branch_id: None,
            department_id: None,
            set_id: "set-1",
            note: "reviewed all artifacts",
            command_key: "key_2026-11-28:01",
            now: 0,
        };
        assert!(dispatch.attest(command("acme-co")).await.is_ok());
        assert_eq!(*acme.companies.lock().unwrap(), vec!["acme-co".to_owned()]);
        assert!(northstar.companies.lock().unwrap().is_empty());
        assert_eq!(
            dispatch
                .attest(command("unmapped-co"))
                .await
                .unwrap_err()
                .code,
            "FILES_ATTESTATION_BACKEND_UNAVAILABLE"
        );
        assert_eq!(*acme.companies.lock().unwrap(), vec!["acme-co".to_owned()]);
        assert!(northstar.companies.lock().unwrap().is_empty());
    }
}
