//! Lead-owned composition bindings for the people explorer-detail aggregate (prep-r18 spec). One pool-holding delegating struct per PeopleExplorerBindings trait; no SQL of their own beyond tx plumbing around owner readers. Organization port serves the owner subset overview (waiver at family close).

use erpx_people_payroll_server::public::native_r3_people_explorer_detail::{
    AdministrationAccessPort, AppointmentOverviewPort, BrandProfilesPort, GpoRulesPort,
    OrganizationOverviewPort, PeopleExplorerActor, PeopleExplorerBindings, PeopleExplorerFuture,
    PeopleExplorerSearch, StaffSettingsPort, WorkforcePurchaseControlsPort,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::sync::Arc;

// ---------- helpers ----------
// NOTE: explorer domain::unavailable is pub(crate) (domain/mod.rs:25), not
// re-exported publicly — define the identical 503 locally (domain:201-207).
fn unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "PEOPLE_PAYROLL_EXPLORER_DETAIL_UNAVAILABLE",
        "The native People Payroll explorer service is unavailable.",
    )
}
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------- 1. organization (§1.1 PARTIAL: subset {templates,nodes,positions,levels}) ----------
pub struct ExplorerOrganization {
    pool: DatabasePool,
}
impl ExplorerOrganization {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
impl OrganizationOverviewPort for ExplorerOrganization {
    fn overview<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        _search: &'a PeopleExplorerSearch, // BLOCKER: subset read takes no search
    ) -> PeopleExplorerFuture<'a, Value> {
        let pool = self.pool.clone();
        let company = actor.company_id.clone();
        let user = actor.user_id.clone();
        Box::pin(async move {
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            erpx_organization_server::public::people_core_facts::organization_overview(
                &mut connection,
                &company,
                &user,
            )
            .await
            .map_err(|_| unavailable())
        })
    }
}

// ---------- 2. staff (§1.2 READY) ----------
pub struct ExplorerStaff {
    ports: erpx_operations_server::public::native_people_core_ports::PgPeopleCorePorts,
}
impl ExplorerStaff {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            ports: erpx_operations_server::public::native_people_core_ports::PgPeopleCorePorts::new(
                pool,
            ),
        }
    }
}
impl StaffSettingsPort for ExplorerStaff {
    fn staff_settings<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        let ports = &self.ports;
        let assignment = actor.assignment_id.clone();
        let company = actor.company_id.clone();
        Box::pin(async move {
            ports
                .staff_settings(&assignment, &company)
                .await
                .map_err(|_| unavailable())
        })
    }
}

// ---------- 3. branding (§1.3 decisions: holding_name + CommandActor nulls) ----------
#[cfg(feature = "existing-business")]
pub struct ExplorerBranding {
    pool: DatabasePool,
    holding_slug: String,
    holding_name: String, // DECISION §1.3.2: no PDA source; mount-time resolve or slug
}
#[cfg(feature = "existing-business")]
impl ExplorerBranding {
    pub fn new(pool: DatabasePool, holding_slug: String, holding_name: String) -> Self {
        Self {
            pool,
            holding_slug,
            holding_name,
        }
    }
}
#[cfg(feature = "existing-business")]
impl BrandProfilesPort for ExplorerBranding {
    fn brand_profiles<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        let pool = self.pool.clone();
        let slug = self.holding_slug.clone();
        let name = self.holding_name.clone();
        let actor = actor.clone();
        Box::pin(async move {
            // BrandActor from header actor (precedent brand_identity.rs:185,143-183):
            // authority/iam Null — DECISION §1.3.1 (verify read path ignores them).
            let brand_actor = erpx_brand_server::public::branding::BrandActor::new(
                actor.holding_id.clone(),
                erpx_workflow_server::public::commands::CommandActor {
                    user_id: erpx_platform_shared_server::public::UserId::new(
                        actor.user_id.clone(),
                    )
                    .map_err(|_| unavailable())?,
                    assignment_id: erpx_platform_shared_server::public::AssignmentId::new(
                        actor.assignment_id.clone(),
                    )
                    .map_err(|_| unavailable())?,
                    role: actor.role.clone().unwrap_or_default(),
                    company_id: erpx_platform_shared_server::public::CompanyId::new(
                        &actor.company_id,
                    )
                    .map_err(|_| unavailable())?,
                    branch_id: actor
                        .branch_id
                        .as_ref()
                        .map(|v| {
                            erpx_workflow_server::public::commands::CommandField::Value(
                                v.clone().into(),
                            )
                        })
                        .unwrap_or(erpx_workflow_server::public::commands::CommandField::Null),
                    department_id: actor
                        .department_id
                        .as_ref()
                        .map(|v| {
                            erpx_workflow_server::public::commands::CommandField::Value(
                                v.clone().into(),
                            )
                        })
                        .unwrap_or(erpx_workflow_server::public::commands::CommandField::Null),
                    authority: erpx_workflow_server::public::commands::CommandField::Null,
                    iam: erpx_workflow_server::public::commands::CommandField::Null,
                    assignment_scope_kind: actor.assignment_scope.clone().unwrap_or_default(),
                    assignment_scope_node_id: None,
                },
                Vec::new(),
                actor.permissions.clone(),
            );
            let context = erpx_brand_server::public::branding::BrandPresentationContext::new(
                &name,
                &slug,
                &format!("/api/v1/holdings/{slug}"),
                erpx_files_server::public::attachment_features::attachments_v2_readable(),
            )
            .map_err(|_| unavailable())?;
            let now = now_ms();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let brand_actor = brand_actor.clone();
                    let context = context.clone();
                    Box::pin(async move {
                        let mut ports =
                            erpx_brand_server::public::branding::PgBranding::new(connection, &brand_actor, now);
                        let profiles =
                            erpx_brand_server::public::branding::list_brand_profiles(&mut ports, &context)
                                .await
                                .map_err(|_| erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable()))?;
                        serde_json::to_value(profiles).map_err(|_| {
                            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable())
                        })
                    })
                })
                .await
                .map_err(|e| match e {
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(b) => b,
                    _ => unavailable(),
                })
        })
    }
}

// ---------- 4. administration (§1.4 caveat: sections without beta/modules) ----------
pub struct ExplorerAdministration {
    ports: erpx_operations_server::public::native_people_core_ports::PgPeopleCorePorts,
}
impl ExplorerAdministration {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            ports: erpx_operations_server::public::native_people_core_ports::PgPeopleCorePorts::new(
                pool,
            ),
        }
    }
}
impl AdministrationAccessPort for ExplorerAdministration {
    fn administration_access<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        let ports = &self.ports;
        let assignment = actor.assignment_id.clone();
        let company = actor.company_id.clone();
        let manage_people = actor.can_manage(); // TS canManagePeople = people.manage
        let holding_workspace = actor.assignment_scope.as_deref() == Some("holding");
        Box::pin(async move {
            use erpx_operations_server::public::native_people_core_ports::AuthorityRoles;
            let now = now_ms();
            let owner = ports
                .company_authority_at(
                    &assignment,
                    &company,
                    AuthorityRoles::Roles(&["holding_owner"]),
                    now,
                )
                .await
                .map_err(|_| unavailable())?;
            let manage_organization = ports
                .company_authority_at(&assignment, &company, AuthorityRoles::Roles(&[]), now)
                .await
                .map_err(|_| unavailable())?;
            let manage_ai_providers = ports
                .company_authority_at(
                    &assignment,
                    &company,
                    AuthorityRoles::Roles(&["holding_owner", "it_admin"]),
                    now,
                )
                .await
                .map_err(|_| unavailable())?;
            // TS sections (administration.ts:6) with beta=false, modules=[]:
            // 'brand' section unreachable here — DECISION §1.4.
            let mut sections: Vec<&str> = Vec::new();
            if manage_people {
                sections.push("people");
            }
            if manage_organization {
                sections.push("organization");
            }
            if holding_workspace {
                sections.push("approvals");
            }
            if holding_workspace && owner {
                sections.push("usage");
            }
            if holding_workspace && manage_ai_providers {
                if owner {
                    sections.push("ai");
                } else {
                    sections.insert(0, "ai");
                }
            }
            sections.push("feedback");
            Ok(json!({
                "sections": sections,
                "managePeople": manage_people,
                "manageOrganization": manage_organization,
                "owner": owner,
                "manageAiProviders": manage_ai_providers,
            }))
        })
    }
}

// ---------- 5. authority (§1.5 READY; unwrap envelope.data) ----------
pub struct ExplorerAuthority {
    pool: DatabasePool,
}
impl ExplorerAuthority {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
impl AppointmentOverviewPort for ExplorerAuthority {
    fn appointment_overview<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        let pool = self.pool.clone();
        let input =
            erpx_organization_server::public::native_r3_authority::AuthorityOverviewActorInput {
                company_id: actor.company_id.clone(),
                user_id: actor.user_id.clone(),
                is_owner: actor.role.as_deref() == Some("holding_owner")
                    && actor.assignment_scope.as_deref() == Some("holding"),
            };
        Box::pin(async move {
            let enveloped = erpx_organization_server::public::authority_overview::handle_authority_overview(
                &erpx_organization_server::public::native_r3_authority::PgAuthorityOverviewRead::new(pool.clone()),
                &erpx_organization_server::public::authority_overview::PgAuthorityOverviewActorRead::new(pool),
                &input,
                now_ms(),
            )
            .await
            .map_err(|_| unavailable())?;
            Ok(enveloped.get("data").cloned().unwrap_or(Value::Null))
        })
    }
}

// ---------- 6. workforce purchases (§1.6; capability people.workforce) ----------
pub struct ExplorerWorkforce {
    pool: DatabasePool,
    catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
}
impl ExplorerWorkforce {
    pub fn new(
        pool: DatabasePool,
        catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
    ) -> Self {
        Self { pool, catalogue }
    }
}
impl WorkforcePurchaseControlsPort for ExplorerWorkforce {
    fn workforce_purchase_controls<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let catalogue = self.catalogue.clone();
        let actor = actor.clone();
        Box::pin(async move {
            use erpx_commercial_server::public::purchases::PackageEnforcementMode;
            let mode =
                erpx_commercial_server::public::people_purchase_controls::people_enforcement_mode()
                    .map_err(|_| unavailable())?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok(None); // TS: key omitted
            }
            let now = now_ms();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let catalogue = catalogue.clone();
                    let actor = actor.clone();
                    Box::pin(async move {
                        // Current-authority witness (TS requirePeopleCurrentAuthority):
                        let _allowed = sqlx::query_scalar::<_, bool>(
                            erpx_commercial_server::public::people_purchase_controls::SQL_PEOPLE_CURRENT_ALLOWED_PG,
                        )
                        .bind(&actor.assignment_id)
                        .bind(&actor.user_id)
                        .bind(actor.role.as_deref())
                        .bind(&actor.company_id)
                        .bind(actor.branch_id.as_deref())
                        .bind(actor.department_id.as_deref())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| {
                            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable())
                        })?
                        .unwrap_or(false);
                        if !_allowed {
                            return Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                                BusinessError::new(
                                    erpx_platform_shared_server::public::FailureKind::Forbidden,
                                    "PEOPLE_ACCESS_CHANGED",
                                    "Choose a current authorized People work role.",
                                ),
                            ));
                        }
                        let company = erpx_platform_shared_server::public::CompanyId::new(actor.company_id.clone())
                            .map_err(|_| erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable()))?;
                        let mut reader = erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader::new(
                            company,
                            connection,
                            &catalogue,
                        );
                        let facts = reader.facts().await.map_err(|_| {
                            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable())
                        })?;
                        let accesses = erpx_commercial_server::public::capability_decision::purchased_accesses(
                            &catalogue,
                            &facts,
                            &actor.company_id,
                            &["people.workforce".to_owned()],
                            mode,
                            erpx_platform_shared_server::public::TimestampMillis::new(now),
                        )
                        .map_err(|_| erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable()))?;
                        let access = accesses
                            .get("people.workforce")
                            .ok_or_else(|| erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable()))?;
                        let value = serde_json::to_value(access).map_err(|_| {
                            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable())
                        })?;
                        Ok(Some(value))
                    })
                })
                .await
                .map_err(|e| match e {
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(b) => b,
                    _ => unavailable(),
                })
        })
    }
}

// ---------- 7. gpo rules (§1.7 repository-direct; consumed keys only) ----------
pub struct ExplorerGpoRules {
    pool: DatabasePool,
}
impl ExplorerGpoRules {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
impl GpoRulesPort for ExplorerGpoRules {
    fn effective_gpo_rules<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = actor.company_id.clone();
        let branch = actor.branch_id.clone();
        let department = actor.department_id.clone();
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let branch = branch.clone();
                    let department = department.clone();
                    Box::pin(async move {
                        use erpx_identity_access_server::public::position_gpo::PositionGpoRepository;
                        let mut repository =
                            erpx_identity_access_server::public::position_gpo::PgPositionGpo::new(connection);
                        let overview = repository
                            .overview(&company, branch.as_deref(), department.as_deref())
                            .await
                            .map_err(|_| {
                                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(unavailable())
                            })?;
                        let mut rows: Vec<Value> = Vec::new();
                        if let Some(by_position) = overview.get("effectiveByPosition").and_then(Value::as_object) {
                            for (position_id, rules) in by_position {
                                for rule in rules.as_array().into_iter().flatten() {
                                    let mut row = rule.clone();
                                    if let Some(object) = row.as_object_mut() {
                                        object.insert("position_id".into(), Value::String(position_id.clone()));
                                        if let Some(status) = rule.get("directoryStatus").cloned() {
                                            object.insert("directory_config_status".into(), status);
                                        }
                                    }
                                    rows.push(row);
                                }
                            }
                        }
                        Ok(rows)
                    })
                })
                .await
                .map_err(|e| match e {
                    erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(b) => b,
                    _ => unavailable(),
                })
        })
    }
}

// ---------- assembly ----------
pub fn explorer_bindings(
    pool: DatabasePool,
    holding_slug: String,
    holding_name: String,
    catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
) -> PeopleExplorerBindings {
    PeopleExplorerBindings {
        organization: Some(Arc::new(ExplorerOrganization::new(pool.clone()))),
        staff: Some(Arc::new(ExplorerStaff::new(pool.clone()))),
        #[cfg(feature = "existing-business")]
        branding: Some(Arc::new(ExplorerBranding::new(
            pool.clone(),
            holding_slug,
            holding_name,
        ))),
        #[cfg(not(feature = "existing-business"))]
        branding: None,
        administration: Some(Arc::new(ExplorerAdministration::new(pool.clone()))),
        authority: Some(Arc::new(ExplorerAuthority::new(pool.clone()))),
        workforce_purchase_controls: Some(Arc::new(ExplorerWorkforce::new(
            pool.clone(),
            catalogue,
        ))),
        gpo_rules: Some(Arc::new(ExplorerGpoRules::new(pool))),
    }
}
