//! Composition binds for the native Procurement RFQ HTTP router.
//!
//! The gateway resolves the Account session into the `x-erpx-context-*`
//! headers exactly as in the Marketing/CRM waves; [`rfq_actor_of`] turns
//! them into the proof-derived `RfqActor` synchronously (the owner
//! backend re-derives IAM inside its serializable unit). The notice
//! adapter wraps Collaboration `notify_rfq_staff` on the caller's own
//! unit connection, with facts re-read from the RFQ row and recipients
//! from active `commerce.purchase` IAM assignments in scope.
use erpx_collaboration_server::public::rfq_notifications::lock_rfq_notifications;
use erpx_commercial_server::public::asset_package_mode::{
    ResolvedPackageEnvironment, resolve_assets_package_mode,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_commerce_server::public::order_flow::CommerceEnforcementMode;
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
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use erpx_procurement_server::public::native_r3_rfq::{
    RfqActor, RfqFuture, RfqHttpRequest, RfqNoticePort,
};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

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

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "PROCUREMENT_RFQ_UNAUTHENTICATED",
        "Sign in with a current work context.",
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROCUREMENT_RFQ_REQUEST_INVALID",
        "Use one bounded Procurement quotation request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_RFQ_UNAVAILABLE",
        "The Procurement quotation service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error)
            if error.kind == FailureKind::Unauthenticated =>
        {
            unauthenticated()
        }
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
    header(headers, name)?
        .parse::<i64>()
        .map_err(|_| request_invalid())
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let value = header(headers, name)?;
    if value == "-" {
        return Ok(None);
    }
    Ok(Some(value.to_owned()))
}

/// Header-derived [`RfqActor`] for `pg_rfq_http_backend_with_staging`.
/// The backend unit re-derives IAM authority on its own connection; this
/// resolution only carries the gateway-verified session facts.
pub fn rfq_actor_of(request: &RfqHttpRequest<'_>) -> Result<RfqActor, BusinessError> {
    let headers = request.headers;
    let revision = number(headers, CONTEXT_REVISION)?;
    let assignment_version = number(headers, CONTEXT_ASSIGNMENT_VERSION)?;
    if revision < 0 || assignment_version < 1 {
        return Err(request_invalid());
    }
    let permissions = bounded_header(headers, CONTEXT_PERMISSIONS, 8192)?
        .split(',')
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect();
    Ok(RfqActor {
        user_id: header(headers, CONTEXT_USER)?.to_owned(),
        assignment_id: header(headers, CONTEXT_ASSIGNMENT)?.to_owned(),
        company_id: CompanyId::new(header(headers, CONTEXT_COMPANY)?.to_owned())?,
        branch_id: optional_id(headers, CONTEXT_BRANCH)?,
        department_id: optional_id(headers, CONTEXT_DEPARTMENT)?,
        revision,
        assignment_version,
        permissions,
        expires_at: number(headers, CONTEXT_EXPIRES_AT)?,
    })
}

fn stamped_actor(request: &RfqHttpRequest<'_>) -> Option<RfqActor> {
    rfq_actor_of(request).ok()
}

const STAMPS: [HeaderName; 9] = [
    CONTEXT_USER,
    CONTEXT_COMPANY,
    CONTEXT_ASSIGNMENT,
    CONTEXT_ASSIGNMENT_VERSION,
    CONTEXT_REVISION,
    CONTEXT_PERMISSIONS,
    CONTEXT_EXPIRES_AT,
    CONTEXT_BRANCH,
    CONTEXT_DEPARTMENT,
];

enum Stamp {
    Absent,
    LoneUser,
    Complete(RfqActor),
    Denied,
}

fn stamp_state(request: &RfqHttpRequest<'_>) -> Stamp {
    let headers = request.headers;
    let mut present = 0usize;
    for name in STAMPS {
        let count = headers.get_all(name).iter().count();
        if count > 1 {
            return Stamp::Denied;
        }
        present += count;
    }
    match present {
        0 => Stamp::Absent,
        1 if headers.get_all(CONTEXT_USER).iter().count() == 1 => Stamp::LoneUser,
        9 => match stamped_actor(request) {
            Some(actor) => Stamp::Complete(actor),
            None => Stamp::Denied,
        },
        _ => Stamp::Denied,
    }
}

fn same_actor(left: &RfqActor, right: &RfqActor) -> bool {
    let mut left_permissions = left.permissions.clone();
    let mut right_permissions = right.permissions.clone();
    left_permissions.sort();
    right_permissions.sort();
    left.user_id == right.user_id
        && left.assignment_id == right.assignment_id
        && left.company_id == right.company_id
        && left.branch_id == right.branch_id
        && left.department_id == right.department_id
        && left.revision == right.revision
        && left.assignment_version == right.assignment_version
        && left_permissions == right_permissions
        && left.expires_at == right.expires_at
}

pub fn rfq_actor_from(current: &AuthorizedWorkContext) -> RfqActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    RfqActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        revision: selected.revision(),
        assignment_version: assignment.version,
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: current.expires_at(),
    }
}

#[derive(Clone, Copy)]
struct RfqSources;

impl HoldingWorkSourcePreparation for RfqSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

pub struct RfqSessionActorResolver {
    policy: Arc<AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    scopes: Arc<dyn BusinessScopeSlugs>,
}

impl RfqSessionActorResolver {
    pub fn new(
        policy: Arc<AccountPolicy>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding_id: HoldingId,
        scopes: Arc<dyn BusinessScopeSlugs>,
    ) -> Self {
        Self {
            policy,
            authorizer,
            holding_id,
            scopes,
        }
    }

    pub async fn resolve(&self, request: &RfqHttpRequest<'_>) -> Result<RfqActor, BusinessError> {
        let complete = match stamp_state(request) {
            Stamp::Denied => return Err(unauthenticated()),
            Stamp::Complete(actor) => Some(actor),
            Stamp::Absent | Stamp::LoneUser => None,
        };
        let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let (branch, department) = self.scopes.slugs(request.headers)?;
        let captured =
            CapturedHoldingMutation::capture(request.headers, branch, department);
        let holding_id = self.holding_id.clone();
        let derived = self
            .authorizer
            .execute_with_sources_deferred(
                request.host,
                inbound.into_proof(),
                move || captured.resolve_rendered_read(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("commerce.read".into()),
                    module: Some("procurement".into()),
                    destination: "procurement/rfq".into(),
                    api: true,
                },
                RfqSources,
                move |_connection, current| {
                    let holding_id = holding_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding_id {
                            return Err(unauthenticated().into());
                        }
                        Ok(rfq_actor_from(current))
                    })
                },
            )
            .await
            .map_err(business)?;
        match complete {
            Some(stamped) if !same_actor(&stamped, &derived) => Err(unauthenticated()),
            _ => Ok(derived),
        }
    }
}

/// `ERPX_COMMERCE_PACKAGE_ENFORCEMENT` resolution, mirroring the retained
/// TS `commercePackageEnforcementMode` (disabled unless explicitly set,
/// and only honored in the local environment).
pub fn rfq_enforcement_mode() -> Result<CommerceEnforcementMode, BusinessError> {
    let raw = std::env::var_os("ERPX_COMMERCE_PACKAGE_ENFORCEMENT");
    let mode = resolve_assets_package_mode(
        raw.as_deref().map(|value| value.to_str().unwrap_or("")),
        || {
            Ok(ResolvedPackageEnvironment::from_trusted_runtime(
                std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
            ))
        },
    )?;
    Ok(match mode {
        PackageEnforcementMode::Disabled => CommerceEnforcementMode::Disabled,
        PackageEnforcementMode::Shadow => CommerceEnforcementMode::Shadow,
        PackageEnforcementMode::Enforced => CommerceEnforcementMode::Enforced,
    })
}

fn rfq_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "PROCUREMENT_RFQ_NOT_FOUND",
        "The quotation was not found in this workspace.",
    )
    .into()
}

/// RFQ notice on the write unit's own connection: locks
/// `staff_notifications`, binds the Procurement notification source for
/// the post-write row version, then inserts through the existing
/// composition notice binding (Collaboration writer + Identity
/// recipients) — the same path the retained TS `nativeRfqNotification`
/// executes.
pub struct RfqNoticeAdapter;

impl RfqNoticePort for RfqNoticeAdapter {
    fn notify_rfq_on<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RfqActor,
        rfq_id: &'a str,
        key: &'a str,
    ) -> RfqFuture<'a, (), Error> {
        Box::pin(async move {
            erpx_procurement_server::public::rfq_notification_source::lock_rfq_notification_source(
                connection,
            )
            .await?;
            lock_rfq_notifications(connection).await?;
            let version: i64 = sqlx::query_scalar(
                "SELECT version FROM procurement_rfqs WHERE id=$1 AND company_id=$2",
            )
            .bind(rfq_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *connection)
            .await?
            .ok_or_else(rfq_not_found)?;
            let source = erpx_procurement_server::public::rfq_notification_source::bind_rfq_notification_source(
                connection,
                actor.company_id.as_str(),
                rfq_id,
                version,
            )
            .await?;
            crate::procurement_rfq_notice::notify_rfq(connection, key, &source).await
        })
    }
}

/// Files `supplier_quotation` binder adapter: converts the Procurement
/// binding fields 1:1 to the Files mirror type and delegates on the
/// caller's connection, converting the normalized binding back.
pub struct RfqEvidenceAdapter(
    erpx_files_server::public::generic_descriptor_policy::GenericDescriptorActor,
);

fn rfq_evidence_mirror(
    binding: &erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBinding,
) -> erpx_files_server::public::rfq_evidence_binding::RfqEvidenceBinding {
    erpx_files_server::public::rfq_evidence_binding::RfqEvidenceBinding {
        target_id: binding.target_id.clone(),
        offer_id: binding.offer_id.clone(),
        expected_version: binding.expected_version,
        command_id: binding.command_id.clone(),
        attachment_set_ids: binding.attachment_set_ids.clone(),
    }
}

fn rfq_evidence_unmirror(
    binding: erpx_files_server::public::rfq_evidence_binding::RfqEvidenceBinding,
) -> erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBinding {
    erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBinding {
        target_id: binding.target_id,
        offer_id: binding.offer_id,
        expected_version: binding.expected_version,
        command_id: binding.command_id,
        attachment_set_ids: binding.attachment_set_ids,
    }
}

async fn rfq_owner_facts(
    connection: &mut PgConnection,
    company_id: &str,
    target_id: &str,
) -> Result<
    Option<erpx_files_server::public::generic_descriptor_policy::GenericDescriptorFacts>,
    Error,
> {
    let row = sqlx::query(
        "SELECT company_id,branch_id,department_id,version FROM procurement_rfqs \
         WHERE id=$1 AND company_id=$2",
    )
    .bind(target_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?;
    row.map(|row| {
        Ok(erpx_files_server::public::generic_descriptor_policy::GenericDescriptorFacts {
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            version: row.try_get("version")?,
        })
    })
    .transpose()
}

async fn rfq_evidence_binder(
    actor: &erpx_files_server::public::generic_descriptor_policy::GenericDescriptorActor,
    connection: &mut PgConnection,
    target_id: &str,
) -> Result<erpx_files_server::public::rfq_evidence_binding::PgRfqEvidenceBinding, Error> {
    let facts = rfq_owner_facts(connection, &actor.company_id, target_id).await?;
    Ok(
        erpx_files_server::public::rfq_evidence_binding::PgRfqEvidenceBinding::new_independent(
            actor.clone(),
            target_id,
            facts,
        ),
    )
}

impl erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBindingPort
    for RfqEvidenceAdapter
{
    fn prepare_evidence_on<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        binding: &'a erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBinding,
    ) -> RfqFuture<
        'a,
        erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBinding,
        Error,
    > {
        Box::pin(async move {
            let binder = rfq_evidence_binder(&self.0, connection, &binding.target_id).await?;
            let prepared = binder
                .prepare_evidence_on(connection, &rfq_evidence_mirror(binding))
                .await?;
            Ok(rfq_evidence_unmirror(prepared))
        })
    }

    fn stage_evidence_guards_on<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        binding: &'a erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Error> {
        Box::pin(async move {
            let binder = rfq_evidence_binder(&self.0, connection, &binding.target_id).await?;
            binder
                .stage_evidence_guards_on(connection, &rfq_evidence_mirror(binding))
                .await
        })
    }

    fn stage_evidence_steps_on<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        binding: &'a erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Error> {
        Box::pin(async move {
            let binder =
                erpx_files_server::public::rfq_evidence_binding::PgRfqEvidenceBinding::new_independent(
                    self.0.clone(),
                    &binding.target_id,
                    None,
                );
            binder
                .stage_evidence_steps_on(connection, &rfq_evidence_mirror(binding))
                .await
        })
    }
}

/// Per-actor evidence port factory for
/// `pg_rfq_http_backend_with_staging`: builds the Files independent
/// binder per binding call from the RFQ row re-read on the caller's
/// connection with the request actor's descriptor facts.
pub fn rfq_evidence_port(
    actor: &RfqActor,
) -> Arc<
    dyn erpx_procurement_server::public::native_r3_rfq::RfqEvidenceBindingPort,
> {
    Arc::new(RfqEvidenceAdapter(descriptor_actor(actor)))
}

fn descriptor_actor(
    actor: &RfqActor,
) -> erpx_files_server::public::generic_descriptor_policy::GenericDescriptorActor {
    erpx_files_server::public::generic_descriptor_policy::GenericDescriptorActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.as_str().to_owned(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        permissions: actor.permissions.clone(),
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

    fn request(headers: &HeaderMap) -> RfqHttpRequest<'_> {
        RfqHttpRequest {
            host: "acme.example.com",
            holding_slug: "acme",
            headers,
        }
    }

    fn stamped() -> HeaderMap {
        headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-permissions", "commerce.read,commerce.purchase"),
            ("x-erpx-context-expires-at", "9999999999999"),
            ("x-erpx-context-branch-id", "-"),
            ("x-erpx-context-department-id", "dept-1"),
        ])
    }

    #[test]
    fn rfq_actor_of_reads_full_owner_set() {
        let map = stamped();
        let actor = rfq_actor_of(&request(&map)).unwrap();
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.company_id.as_str(), "company-1");
        assert_eq!(actor.branch_id, None);
        assert_eq!(actor.department_id.as_deref(), Some("dept-1"));
        assert_eq!(actor.revision, 2);
        assert_eq!(actor.assignment_version, 3);
        assert_eq!(actor.permissions.len(), 2);
        assert_eq!(actor.expires_at, 9_999_999_999_999);
    }

    #[test]
    fn rfq_actor_of_reads_long_permissions() {
        let mut joined = String::from("commerce.read,commerce.purchase,commerce.approve");
        for i in 0..135 {
            joined.push_str(&format!(",perm{i:03}.read.write"));
        }
        assert!(joined.len() > 200);
        let mut map = stamped();
        map.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_str(&joined).unwrap(),
        );
        let actor = rfq_actor_of(&request(&map)).unwrap();
        assert_eq!(actor.permissions.len(), 138);
        assert!(actor.permissions.iter().any(|value| value == "commerce.read"));
    }

    #[test]
    fn rfq_actor_of_oversized_permissions_stays_unauthenticated() {
        let joined = "commerce.read,"
            .repeat(600)
            .trim_end_matches(',')
            .to_owned();
        assert!(joined.len() > 8192);
        let mut map = stamped();
        map.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_str(&joined).unwrap(),
        );
        let error = rfq_actor_of(&request(&map)).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "PROCUREMENT_RFQ_UNAUTHENTICATED");
    }

    #[test]
    fn rfq_actor_of_without_user_stays_unauthenticated() {
        let mut map = stamped();
        map.remove("x-erpx-context-user");
        let error = rfq_actor_of(&request(&map)).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "PROCUREMENT_RFQ_UNAUTHENTICATED");
        let mut duplicated = stamped();
        duplicated.append(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("user-2"),
        );
        let error = rfq_actor_of(&request(&duplicated)).unwrap_err();
        assert_eq!(error.code, "PROCUREMENT_RFQ_UNAUTHENTICATED");
    }

    #[test]
    fn stamped_actor_requires_complete_owner_set() {
        let full = stamped();
        match stamp_state(&request(&full)) {
            Stamp::Complete(actor) => assert_eq!(actor.user_id, "user-1"),
            _ => panic!("complete stamps must classify complete"),
        }
        let lone_user = headers(&[("x-erpx-context-user", "user-1")]);
        assert!(matches!(stamp_state(&request(&lone_user)), Stamp::LoneUser));
        assert!(matches!(
            stamp_state(&request(&HeaderMap::new())),
            Stamp::Absent
        ));
    }

    #[test]
    fn stamp_state_denies_partial_stamps() {
        let user_company = headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
        ]);
        assert!(matches!(
            stamp_state(&request(&user_company)),
            Stamp::Denied
        ));
        let mut missing_branch = stamped();
        missing_branch.remove("x-erpx-context-branch-id");
        assert!(matches!(
            stamp_state(&request(&missing_branch)),
            Stamp::Denied
        ));
        let lone_company = headers(&[("x-erpx-context-company", "company-1")]);
        assert!(matches!(
            stamp_state(&request(&lone_company)),
            Stamp::Denied
        ));
        let mut partial_user = stamped();
        partial_user.remove("x-erpx-context-permissions");
        partial_user.remove("x-erpx-context-expires-at");
        partial_user.remove("x-erpx-context-branch-id");
        partial_user.remove("x-erpx-context-department-id");
        assert!(matches!(
            stamp_state(&request(&partial_user)),
            Stamp::Denied
        ));
    }

    #[test]
    fn stamp_state_denies_duplicate_stamps() {
        let mut duplicated_user = stamped();
        duplicated_user.append(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("user-2"),
        );
        assert!(matches!(
            stamp_state(&request(&duplicated_user)),
            Stamp::Denied
        ));
        let mut duplicated_permissions = stamped();
        duplicated_permissions.append(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_static("commerce.approve"),
        );
        assert!(matches!(
            stamp_state(&request(&duplicated_permissions)),
            Stamp::Denied
        ));
        let mut duplicated_lone_user = headers(&[("x-erpx-context-user", "user-1")]);
        duplicated_lone_user.append(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("user-2"),
        );
        assert!(matches!(
            stamp_state(&request(&duplicated_lone_user)),
            Stamp::Denied
        ));
    }

    #[test]
    fn stamp_state_denies_invalid_complete_stamps() {
        let mut bad_revision = stamped();
        bad_revision.insert(
            HeaderName::from_static("x-erpx-context-revision"),
            HeaderValue::from_static("seven"),
        );
        assert!(matches!(
            stamp_state(&request(&bad_revision)),
            Stamp::Denied
        ));
        let joined = "commerce.read,"
            .repeat(600)
            .trim_end_matches(',')
            .to_owned();
        let mut oversized = stamped();
        oversized.insert(
            HeaderName::from_static("x-erpx-context-permissions"),
            HeaderValue::from_str(&joined).unwrap(),
        );
        assert!(matches!(stamp_state(&request(&oversized)), Stamp::Denied));
    }

    #[test]
    fn same_actor_matches_only_the_identical_actor() {
        let map = stamped();
        let actor = stamped_actor(&request(&map)).unwrap();
        let mut reordered = actor.clone();
        reordered.permissions.reverse();
        assert!(same_actor(&actor, &reordered));
        let mut spoofed_user = actor.clone();
        spoofed_user.user_id = "user-2".to_owned();
        assert!(!same_actor(&actor, &spoofed_user));
        let mut spoofed_permission = actor.clone();
        spoofed_permission.permissions.push("commerce.approve".to_owned());
        assert!(!same_actor(&actor, &spoofed_permission));
    }

    #[test]
    fn rfq_evidence_actor_carries_scope_and_permissions() {
        let actor = RfqActor {
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            revision: 2,
            assignment_version: 3,
            permissions: vec!["commerce.purchase".into()],
            expires_at: 9_999_999_999_999,
        };
        let descriptor = descriptor_actor(&actor);
        assert_eq!(descriptor.user_id, "user-1");
        assert_eq!(descriptor.company_id, "company-1");
        assert_eq!(descriptor.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(descriptor.department_id.as_deref(), Some("dept-1"));
        assert_eq!(descriptor.permissions.len(), 1);
        assert_eq!(descriptor.permissions[0], "commerce.purchase");
        let mut unscoped = actor;
        unscoped.branch_id = None;
        unscoped.department_id = None;
        let descriptor = descriptor_actor(&unscoped);
        assert_eq!(descriptor.branch_id, None);
        assert_eq!(descriptor.department_id, None);
    }
}
