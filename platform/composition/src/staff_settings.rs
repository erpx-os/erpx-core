//! Composition authority for the native Operations staff-settings writes.
//!
//! The owner crate validates and stages; this module mints the actor from the
//! current Account/IAM unit. No body field can choose the company, assignment
//! or permission set.
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience, SystemAccountClock,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest},
};
use erpx_operations_server::public::native_staff_settings::{
    HeadAppointmentRequest, LeaveDefaultRequest, StaffOrganizationFuture, StaffOrganizationPort,
    StaffOrganizationRequest, StaffSettingsActor, StaffSettingsAuthority, StaffSettingsFuture,
    StaffSettingsRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_SETTINGS_AUTHORITY_UNAVAILABLE",
        "The staff-settings authority is unavailable.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Choose a current role again.",
    )
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "STAFF_SETTINGS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let name = erpx_platform_runtime_server::public::http_support::HeaderName::from_bytes(
        name.as_bytes(),
    )
    .map_err(|_| unavailable())?;
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(scope());
    }
    first
        .map(|value| value.to_str().map_err(|_| scope()))
        .transpose()
}

#[derive(Clone)]
struct Target {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
    company: CompanyId,
}

/// One registered Holding authority per exact `(Host, holding slug)`.
#[derive(Clone)]
pub struct StaffSettingsAuthorityImpl {
    targets: Arc<BTreeMap<(String, String), Target>>,
}

impl StaffSettingsAuthorityImpl {
    pub fn new(
        targets: impl IntoIterator<Item = ((String, String), Arc<HoldingWorkAuthorizer>, Arc<AccountPolicy>, HoldingId, CompanyId)>,
    ) -> Self {
        Self {
            targets: Arc::new(
                targets
                    .into_iter()
                    .map(|(key, authorizer, policy, holding, company)| {
                        (key, Target { authorizer, policy, holding, company })
                    })
                    .collect(),
            ),
        }
    }
}

#[derive(Clone)]
struct Sources;

impl HoldingWorkSourcePreparation for Sources {
    fn prepare<'c>(
        &'c self,
        _: &'c mut PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::Exact("organization.manage".into()),
        module: None,
        destination: "staff".into(),
        api: true,
    }
}

impl StaffSettingsAuthority for StaffSettingsAuthorityImpl {
    fn authorize<'a>(
        &'a self,
        request: StaffSettingsRequest<'a>,
    ) -> StaffSettingsFuture<'a, StaffSettingsActor> {
        let key = (
            request.host.to_owned(),
            request.holding_slug.to_owned(),
        );
        let Some(target) = self.targets.get(&key).cloned() else {
            return Box::pin(async { Err(scope()) });
        };
        let parsed = (|| -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
            let inbound = parse_inbound_account_request(&target.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(unavailable());
            }
            let company = header(request.headers, "x-erpx-context-company")?
                .ok_or_else(scope)?;
            if company != target.company.as_str() {
                return Err(scope());
            }
            let assignment = header(request.headers, "x-erpx-context-assignment")?
                .ok_or_else(scope)?;
            let revision: i64 = header(request.headers, "x-erpx-context-revision")?
                .ok_or_else(scope)?
                .parse()
                .map_err(|_| scope())?;
            let assignment_version: i64 =
                header(request.headers, "x-erpx-context-assignment-version")?
                    .ok_or_else(scope)?
                    .parse()
                    .map_err(|_| scope())?;
            if !(1..=9_007_199_254_740_991).contains(&revision)
                || !(1..=9_007_199_254_740_991).contains(&assignment_version)
            {
                return Err(scope());
            }
            Ok((
                inbound.into_proof(),
                HoldingWorkspaceRequest {
                    company_id: target.company.clone(),
                    branch_slug: header(request.headers, "x-erpx-workspace-branch")?
                        .map(str::to_owned),
                    department_slug: header(request.headers, "x-erpx-workspace-department")?
                        .map(str::to_owned),
                    expected: Some(ExpectedWorkSelection {
                        revision,
                        assignment_id: AssignmentId::new(assignment)?,
                        assignment_version,
                    }),
                    mutation: true,
                },
            ))
        })();
        let holding = target.holding.clone();
        let company = target.company.clone();
        let authorizer = target.authorizer.clone();
        Box::pin(async move {
            let (proof, selection) = parsed?;
            let actor = authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || Ok(selection),
                    access(),
                    Sources,
                    move |_: &mut PgConnection, current: &AuthorizedWorkContext| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            if current.expires_at() <= SystemAccountClock.now().get() {
                                return Err(changed().into());
                            }
                            current
                                .require_permission("organization.manage")
                                .map_err(PgTransactionError::Business)?;
                            let selected = current.selection();
                            let assignment = selected.assignment();
                            Ok(StaffSettingsActor {
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                company_id: company.as_str().to_owned(),
                                branch_id: assignment
                                    .scope_node_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: None,
                                permissions: vec!["organization.manage".to_owned()],
                                expires_at: current.expires_at(),
                            })
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?;
            Ok(actor)
        })
    }
}

/// Composition adapter for the Organization-owned staff facts. Stateless: the
/// caller's serializable Holding connection and transaction are lent to the
/// owner functions, so no second pool or ambient transaction can diverge.
#[derive(Clone, Copy, Default)]
pub struct OrganizationStaffSettingsPort;

impl StaffOrganizationPort for OrganizationStaffSettingsPort {
    fn validate_staff<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: StaffOrganizationRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()> {
        Box::pin(async move {
            erpx_organization_server::public::staff_settings_org::validate_staff_organization(
                connection,
                &erpx_organization_server::public::staff_settings_org::StaffOrganizationRequest {
                    company_id: request.company_id,
                    engagement_id: request.engagement_id,
                    level_id: request.level_id,
                    require_active: request.require_active,
                    now: request.now,
                },
            )
            .await
            .map_err(erpx_organization_server::public::staff_settings_org::into_business)
        })
    }

    fn stage_leave_default<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: LeaveDefaultRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()> {
        Box::pin(async move {
            erpx_organization_server::public::staff_settings_org::stage_leave_default(
                connection,
                &erpx_organization_server::public::staff_settings_org::LeaveDefaultRequest {
                    company_id: request.company_id,
                    engagement_id: request.engagement_id,
                    level_id: request.level_id,
                    prior_level_id: request.prior_level_id,
                    command_key: request.command_key,
                    actor_id: request.actor_id,
                    now: request.now,
                },
            )
            .await
            .map_err(erpx_organization_server::public::staff_settings_org::into_business)
        })
    }

    fn record_head_appointment<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: HeadAppointmentRequest<'a>,
    ) -> StaffOrganizationFuture<'a, ()> {
        Box::pin(async move {
            erpx_organization_server::public::staff_settings_org::record_head_appointment(
                connection,
                &erpx_organization_server::public::staff_settings_org::HeadAppointmentRequest {
                    company_id: request.company_id,
                    department_id: request.department_id,
                    person_id: request.person_id,
                    user_id: request.user_id,
                    assignment_id: request.assignment_id,
                    command_key: request.command_key,
                    reason: request.reason,
                    version: request.version,
                    now: request.now,
                },
            )
            .await
            .map_err(erpx_organization_server::public::staff_settings_org::into_business)
        })
    }
}
