//! HR-settings B bind: gated leave administration (purchase + company
//! authority legs over the owner leave gate) plus the cross-owner
//! `PeopleCorePorts` completion (company authority, leave defaults,
//! organization overview, staff settings, purchase controls, IAM).
//! Cross-owner adapters live in composition because people-payroll has
//! no operations/organization/identity-access deps. Missing ports stay
//! `None` (templates) and fail closed 503 in B; directory_options and
//! lifecycle bind their Pg ports below (editor branch).

use erpx_commercial_server::public::people_purchase_controls::people_enforcement_mode;
use erpx_commercial_server::public::people_purchase_controls::PgPeoplePurchaseControls;
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_operations_server::public::native_people_core_ports::{
    AuthorityRoles, DEFAULT_AUTHORITY_PERMISSION, PgPeopleCorePorts,
    now_ms as operations_now_ms,
};
use erpx_people_payroll_server::public::leave_gate::{
    AuthorityPort, GateActor, GateFuture, InnerPort, PgPurchase, gated_administration,
};
use erpx_people_payroll_server::public::native_r3_people_core::{
    CompanyAuthorityPort, CoreFuture, IamOverviewPort, LeaveAdministrationPort,
    OrganizationOverviewPort, PeopleCoreActor, PeopleCorePorts, PgDirectoryOptions,
    PurchaseControlsPort, StaffSettingsPort, pg_ports, unavailable,
};
use erpx_people_payroll_server::public::people_lifecycle_data::PgPeopleLifecycleData;
use erpx_people_payroll_server::public::native_r3_staff::StaffDefaultsPort;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::Value;
use std::sync::Arc;

/// Leg 3 adapter: operations company authority at `leave.policy.manage`.
/// Errors (`COMPANY_AUTHORITY_REQUIRED`) pass through unchanged.
pub struct PgLeaveAuthority {
    ports: PgPeopleCorePorts,
}

impl PgLeaveAuthority {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            ports: PgPeopleCorePorts::new(pool),
        }
    }
}

impl AuthorityPort for PgLeaveAuthority {
    fn require_leave_policy(&self, assignment_id: &str, company_id: &str) -> GateFuture<'_, ()> {
        let ports = &self.ports;
        let assignment_id = assignment_id.to_owned();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            ports
                .require_company_authority_at(
                    &assignment_id,
                    &company_id,
                    AuthorityRoles::Permission(
                        erpx_people_payroll_server::public::leave_gate::LEAVE_POLICY_PERMISSION,
                    ),
                    operations_now_ms(),
                )
                .await
        })
    }
}

/// Inner read adapter: the ungated company-keyed owner read, reached only
/// after the purchase and authority legs pass inside `gated_administration`.
pub struct PgLeaveInner {
    inner: erpx_people_payroll_server::public::native_r3_people_core::PgLeaveAdministration,
}

impl PgLeaveInner {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            inner: erpx_people_payroll_server::public::native_r3_people_core::PgLeaveAdministration::new(
                pool,
            ),
        }
    }
}

impl InnerPort for PgLeaveInner {
    fn administration(&self, actor: &GateActor) -> GateFuture<'_, Value> {
        let core_actor = PeopleCoreActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            ..Default::default()
        };
        self.inner.administration(&core_actor)
    }
}

/// B `LeaveAdministrationPort` backed by the landed `gated_administration`.
pub struct GatedLeaveAdministration {
    purchase: Arc<PgPurchase>,
    authority: Arc<PgLeaveAuthority>,
    inner: Arc<PgLeaveInner>,
}

impl GatedLeaveAdministration {
    pub fn new(pool: DatabasePool, catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>) -> Self {
        Self {
            purchase: Arc::new(PgPurchase::new(pool.clone(), catalogue)),
            authority: Arc::new(PgLeaveAuthority::new(pool.clone())),
            inner: Arc::new(PgLeaveInner::new(pool)),
        }
    }
}

impl LeaveAdministrationPort for GatedLeaveAdministration {
    fn administration(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value> {
        let gate_actor = GateActor {
            assignment_id: actor.assignment_id.clone(),
            user_id: actor.user_id.clone(),
            role: actor.role.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
        };
        let purchase = self.purchase.clone();
        let authority = self.authority.clone();
        let inner = self.inner.clone();
        Box::pin(async move {
            let mode: PackageEnforcementMode = people_enforcement_mode()?;
            gated_administration(
                mode,
                &gate_actor,
                purchase.as_ref(),
                authority.as_ref(),
                inner.as_ref(),
            )
            .await
        })
    }
}

/// Levels-topic gate: operations default company authority.
pub struct PgCompanyAuthority {
    ports: PgPeopleCorePorts,
}

impl CompanyAuthorityPort for PgCompanyAuthority {
    fn require_company_authority(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, ()> {
        let (assignment, company) = (actor.assignment_id.clone(), actor.company_id.clone());
        let ports = &self.ports;
        Box::pin(async move {
            let assignment = assignment.ok_or_else(unavailable)?;
            ports
                .require_company_authority(
                    &assignment,
                    &company,
                    AuthorityRoles::Permission(DEFAULT_AUTHORITY_PERMISSION),
                )
                .await
        })
    }
}

/// Levels-topic defaults from organization owner facts.
pub struct PgLeaveDefaults {
    pool: DatabasePool,
}

impl StaffDefaultsPort for PgLeaveDefaults {
    fn leave_defaults<'a>(
        &'a self,
        company_id: &'a str,
    ) -> erpx_people_payroll_server::public::native_r3_staff::StaffFuture<'a, Value> {
        let pool = self.pool.clone();
        let company_id = company_id.to_owned();
        Box::pin(async move {
            let mut conn = pool.raw().acquire().await.map_err(|_| unavailable())?;
            erpx_organization_server::public::people_core_facts::leave_defaults(
                &mut *conn, &company_id,
            )
            .await
        })
    }
}

/// Organization overview subset for HR topics (company-wide binds; HR
/// gates enforce scope before this port runs).
pub struct PgOrgOverview {
    pool: DatabasePool,
}

impl OrganizationOverviewPort for PgOrgOverview {
    fn overview(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value> {
        let pool = self.pool.clone();
        let (company, user) = (actor.company_id.clone(), actor.user_id.clone());
        Box::pin(async move {
            let mut conn = pool.raw().acquire().await.map_err(|_| unavailable())?;
            erpx_organization_server::public::people_core_facts::organization_overview(
                &mut *conn, &company, &user,
            )
            .await
        })
    }
}

/// Editor-branch staff settings object from operations ports.
pub struct PgStaffSettings {
    ports: PgPeopleCorePorts,
}

impl StaffSettingsPort for PgStaffSettings {
    fn staff_settings(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value> {
        let (assignment, company) = (actor.assignment_id.clone(), actor.company_id.clone());
        let ports = &self.ports;
        Box::pin(async move {
            let assignment = assignment.ok_or_else(unavailable)?;
            ports.staff_settings(&assignment, &company).await
        })
    }
}

/// Editor purchases merge via the commercial actor entry (never the
/// fail-closed `(company, user)` entry).
pub struct PgPurchases {
    controls: PgPeoplePurchaseControls,
}

impl PurchaseControlsPort for PgPurchases {
    fn purchase_controls(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value> {
        let controls_actor =
            erpx_commercial_server::public::people_purchase_controls::PeopleControlsActor {
                assignment_id: actor.assignment_id.clone(),
                user_id: actor.user_id.clone(),
                role: actor.role.clone(),
                company_id: actor.company_id.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
            };
        let controls = &self.controls;
        Box::pin(async move {
            controls
                .people_purchase_controls(
                    &controls_actor,
                    TimestampMillis::new(operations_now_ms()),
                )
                .await
        })
    }
}

/// Populate every draftable `PeopleCorePorts` field. `pool` is the holding
/// pool (`pools[i + 1]`), `control_pool` the identity control pool
/// (`pools[0]`), `catalogue` the hoisted shared catalogue for the gated
/// purchase leg. Templates stays `None` (fail closed). One hoisted
/// PgPurchases Arc is shared by purchase_controls and the lifecycle port.
pub fn bind_people_core_ports(
    pool: DatabasePool,
    control_pool: DatabasePool,
    catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
) -> Result<PeopleCorePorts, BusinessError> {
    let purchases: Arc<dyn PurchaseControlsPort> = Arc::new(PgPurchases {
        controls: PgPeoplePurchaseControls::with_current_catalogue(pool.clone())?,
    });
    Ok(PeopleCorePorts {
        company_authority: Some(Arc::new(PgCompanyAuthority {
            ports: PgPeopleCorePorts::new(pool.clone()),
        })),
        levels: pg_ports(pool.clone()).levels,
        leave_defaults: Some(Arc::new(PgLeaveDefaults { pool: pool.clone() })),
        leave_administration: Some(Arc::new(GatedLeaveAdministration::new(
            pool.clone(),
            catalogue,
        ))),
        organization: Some(Arc::new(PgOrgOverview { pool: pool.clone() })),
        templates: None,
        lifecycle: Some(Arc::new(
            crate::people_explorer_detail::LifecycleCoreAdapter(Arc::new(
                PgPeopleLifecycleData::bind(pool.clone(), Some(purchases.clone())),
            )),
        )),
        iam: Some(Arc::new(
            erpx_identity_access_server::public::iam_overview_pg::PgIamOverview::new(
                pool.clone(),
                control_pool,
            ),
        )),
        directory_options: Some(Arc::new(PgDirectoryOptions::new(pool.clone()))),
        staff_settings: Some(Arc::new(PgStaffSettings {
            ports: PgPeopleCorePorts::new(pool.clone()),
        })),
        purchase_controls: Some(purchases),
    })
}
