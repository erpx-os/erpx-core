//! Composition impls for the native bare uploads ports.
//! Draft of `platform/composition/src/uploads_impls.rs` per r16w112
//! REPORT §§2–5, re-verified r17w19 (see lane REPORT for drift fixes).

#[cfg(feature = "private-field-api")]
use erpx_files_server::public::attachment_dispatcher::AttachmentDispatchActor;
#[cfg(feature = "private-field-api")]
use erpx_files_server::public::field_visit_intake::{FieldIntakeAuthority, IntakeOwner};
#[cfg(feature = "private-field-api")]
use erpx_files_server::public::field_visit_upload::{
    FieldPublicationPin, FieldQuarantineReceipt, FieldUploadCompletion, FieldUploadPreparation,
    LocalFieldQuarantineWriter, complete_field_upload, prepare_field_upload,
    publish_pinned_field_upload, verify_field_completion_pin,
};
#[cfg(feature = "private-field-api")]
use erpx_files_server::public::attachment_read::AttachmentTargetScope;
#[cfg(feature = "private-field-api")]
use erpx_files_server::public::generic_attachment_bind::AuthorizeGenericBindVersions;
#[cfg(feature = "private-field-api")]
use erpx_files_server::public::native_r3_uploads::{
    CompatBindFactory, CompatReceiptScope, PeelLeg, PeelLegService, UnboundPeelDispatch,
    UploadsActorResolver, UploadsContext, UploadsDispatchActor, UploadsFuture, UploadsPeelDispatch,
    UploadsSessionResolver, UploadsTaskAuthorization,
};
#[cfg(feature = "private-field-api")]
use erpx_files_server::public::quality_hold_policy::QualityHoldOperation;
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::DeviceProof;
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
    WorkAuthorizationRequest, effective_authority_permissions,
};
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::selected_command_authority::require_selected_actor_current;
#[cfg(feature = "private-field-api")]
use erpx_identity_access_server::public::work_context::{
    HoldingWorkspaceRequest, WorkAssignmentFact, WorkspaceLineageFact, assignment_applies,
};
#[cfg(feature = "private-field-api")]
use erpx_operations_server::public::staff_tasks::{
    StaffTaskActor as OpsStaffTaskActor, lock_staff_task_sources, read_staff_task, require_scope,
};
#[cfg(feature = "private-field-api")]
use erpx_organization_server::public::lock_hierarchy_sources;
#[cfg(feature = "private-field-api")]
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
#[cfg(feature = "private-field-api")]
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
#[cfg(feature = "private-field-api")]
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, PgCommandAuthority, WorkflowRequest,
    command_fingerprint,
};
#[cfg(feature = "private-field-api")]
use sqlx::{PgConnection, PgPool, Row};
#[cfg(feature = "private-field-api")]
use std::collections::BTreeMap;
#[cfg(feature = "private-field-api")]
use std::sync::Arc;

// ---------------------------------------------------------------------------
// §2 UploadsSessionResolverImpl
// ---------------------------------------------------------------------------

#[cfg(feature = "private-field-api")]
fn uploads_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_UNAVAILABLE",
        "The Files workspace is unavailable.",
    )
}

#[cfg(feature = "private-field-api")]
fn uploads_scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FILES_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

#[cfg(feature = "private-field-api")]
#[derive(Clone, Copy)]
struct UploadsSources;

#[cfg(feature = "private-field-api")]
impl HoldingWorkSourcePreparation for UploadsSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[cfg(feature = "private-field-api")]
pub struct UploadsSessionResolverImpl {
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
}

#[cfg(feature = "private-field-api")]
impl UploadsSessionResolverImpl {
    pub fn new(authorizer: Arc<HoldingWorkAuthorizer>, holding: HoldingId) -> Self {
        Self {
            authorizer,
            holding,
        }
    }

    fn write_access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.write".into(),
            module: None,
            destination: "files".into(),
            api: true,
        }
    }
}

#[cfg(feature = "private-field-api")]
impl UploadsSessionResolver for UploadsSessionResolverImpl {
    fn resolve<'a>(
        &'a self,
        proof: DeviceProof,
        selection: &'a HoldingWorkspaceRequest,
        host: &'a str,
        _holding_slug: &'a str,
        _now: i64,
    ) -> UploadsFuture<'a, UploadsContext> {
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let company = selection.company_id.clone();
        let selection = selection.clone();
        Box::pin(async move {
            authorizer
                .execute_with_sources(
                    host,
                    proof,
                    selection,
                    Self::write_access(),
                    UploadsSources,
                    move |_connection, current: &AuthorizedWorkContext| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding {
                                return Err(uploads_scope().into());
                            }
                            let workspace = current.selection().workspace();
                            if workspace.company_id != company {
                                return Err(uploads_scope().into());
                            }
                            Ok(UploadsContext {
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
                                holding_id: current.holding_id().as_str().to_owned(),
                                expires_at: current.expires_at(),
                                sealed: None,
                            })
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => uploads_unavailable(),
                })
        })
    }
}

// ---------------------------------------------------------------------------
// §3 UploadsActorResolverImpl
// ---------------------------------------------------------------------------

#[cfg(feature = "private-field-api")]
fn actor_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MEDIA_PUBLICATION_ACTOR_ENRICHMENT_UNAVAILABLE",
        "The publication dispatch actor source is not bound.",
    )
}

#[cfg(feature = "private-field-api")]
fn gated_assignment(permissions: &[Vec<String>]) -> Option<usize> {
    let mut picked: Option<usize> = None;
    for (index, granted) in permissions.iter().enumerate() {
        if granted.iter().any(|permission| permission == "records.write") {
            if picked.is_some() {
                return None;
            }
            picked = Some(index);
        }
    }
    picked
}

#[cfg(feature = "private-field-api")]
#[derive(Clone, Copy, PartialEq, Eq)]
enum AssignmentGate {
    Any,
    Write,
    TaskState,
}

#[cfg(feature = "private-field-api")]
fn read_assignment(permissions: &[Vec<String>], modules: &[Vec<String>]) -> Option<usize> {
    let mut picked: Option<usize> = None;
    for (index, (granted, granted_modules)) in permissions.iter().zip(modules).enumerate() {
        if granted.iter().any(|permission| permission == "records.read")
            && granted_modules.iter().any(|module| module == "operations")
        {
            if picked.is_some() {
                return None;
            }
            picked = Some(index);
        }
    }
    picked
}

#[cfg(feature = "private-field-api")]
fn task_assignment(permissions: &[Vec<String>], modules: &[Vec<String>]) -> Option<usize> {
    read_assignment(permissions, modules).or_else(|| gated_assignment(permissions))
}

#[cfg(feature = "private-field-api")]
fn actor_assignment_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The file owner is unavailable in your current work role.",
    )
}

// New lead-owned query (no landed precedent binds assignment by
// user+company): `SQL_ENRICH_ASSIGNMENT` minus the id bind.
#[cfg(feature = "private-field-api")]
const SQL_UPLOAD_ACTOR_ASSIGNMENTS: &str = "SELECT a.id::text AS id,a.role,a.scope_kind,a.scope_node_id::text AS scope_node_id,a.modules_json::text AS modules_json,a.version::bigint version,a.valid_from,a.valid_until,a.revoked_at, COALESCE((SELECT v.permissions_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' ORDER BY (r.company_id=a.company_id) DESC LIMIT 1),'[]'::jsonb)::text role_permissions FROM assignments a WHERE a.user_id=$1 AND a.company_id=$2 AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3) FOR SHARE OF a";

#[cfg(feature = "private-field-api")]
pub struct UploadsActorResolverImpl {
    pool: PgPool,
    holding: HoldingId,
}

#[cfg(feature = "private-field-api")]
impl UploadsActorResolverImpl {
    pub fn new(pool: PgPool, holding: HoldingId) -> Self {
        Self { pool, holding }
    }

    async fn resolve_flat(
        &self,
        c: &mut PgConnection,
        user_id: &str,
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        now: i64,
        gate: AssignmentGate,
    ) -> Result<UploadsDispatchActor, BusinessError> {
        let company = CompanyId::new(company_id.to_owned()).map_err(|_| actor_unavailable())?;
        let user = UserId::new(user_id.to_owned()).map_err(|_| actor_unavailable())?;
        let workspace = WorkspaceLineageFact {
            company_id: company.clone(),
            branch_id: branch_id
                .map(RecordId::new)
                .transpose()
                .map_err(|_| actor_unavailable())?,
            department_id: department_id
                .map(RecordId::new)
                .transpose()
                .map_err(|_| actor_unavailable())?,
            branch_slug: None,
            department_slug: None,
        };
        sqlx::query(
            "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members IN SHARE MODE",
        )
        .execute(&mut *c)
        .await
        .map_err(|_| actor_unavailable())?;
        lock_hierarchy_sources(&mut *c)
            .await
            .map_err(|_| actor_unavailable())?;
        let rows = sqlx::query(SQL_UPLOAD_ACTOR_ASSIGNMENTS)
            .bind(user_id)
            .bind(company_id)
            .bind(now)
            .fetch_all(&mut *c)
            .await
            .map_err(|_| actor_unavailable())?;
        let mut applicable: Vec<(WorkAssignmentFact, String, String)> = Vec::new();
        for row in &rows {
            let role: String = row.try_get("role").map_err(|_| actor_unavailable())?;
            let scope_kind_text: String =
                row.try_get("scope_kind").map_err(|_| actor_unavailable())?;
            let fact = WorkAssignmentFact {
                id: AssignmentId::new(
                    row.try_get::<String, _>("id")
                        .map_err(|_| actor_unavailable())?,
                )
                .map_err(|_| actor_unavailable())?,
                user_id: user.clone(),
                company_id: company.clone(),
                role: role.clone(),
                modules: crate::attachment_dispatcher_ports::string_list(
                    &row.try_get::<String, _>("modules_json")
                        .map_err(|_| actor_unavailable())?,
                )?,
                scope_kind: crate::attachment_dispatcher_ports::work_scope(&scope_kind_text)?,
                scope_node_id: row
                    .try_get::<Option<String>, _>("scope_node_id")
                    .map_err(|_| actor_unavailable())?
                    .map(RecordId::new)
                    .transpose()
                    .map_err(|_| actor_unavailable())?,
                version: row.try_get("version").map_err(|_| actor_unavailable())?,
                valid_from: row.try_get("valid_from").map_err(|_| actor_unavailable())?,
                valid_until: row
                    .try_get("valid_until")
                    .map_err(|_| actor_unavailable())?,
                revoked: row
                    .try_get::<Option<i64>, _>("revoked_at")
                    .map_err(|_| actor_unavailable())?
                    .is_some(),
            };
            if assignment_applies(&fact, &workspace) {
                let role_permissions: String = row
                    .try_get("role_permissions")
                    .map_err(|_| actor_unavailable())?;
                applicable.push((fact, scope_kind_text, role_permissions));
            }
        }
        let (fact, scope_kind, role_permissions) = if applicable.len() == 1 {
            applicable.pop().expect("len checked")
        } else if applicable.is_empty() {
            return Err(actor_assignment_not_found());
        } else if gate != AssignmentGate::Any {
            let appointment =
                crate::attachment_dispatcher_ports::hr_appointment(c, company_id, user_id, now)
                    .await?;
            let mut permissions = Vec::with_capacity(applicable.len());
            for (candidate, _, candidate_permissions) in &applicable {
                permissions.push(effective_authority_permissions(
                    &candidate.role,
                    &crate::attachment_dispatcher_ports::string_list(candidate_permissions)?,
                    appointment,
                ));
            }
            let index = match gate {
                AssignmentGate::Any => None,
                AssignmentGate::Write => gated_assignment(&permissions),
                AssignmentGate::TaskState => {
                    let modules: Vec<Vec<String>> = applicable
                        .iter()
                        .map(|(candidate, _, _)| candidate.modules.clone())
                        .collect();
                    task_assignment(&permissions, &modules)
                }
            };
            let Some(index) = index else {
                return Err(actor_unavailable());
            };
            applicable.remove(index)
        } else {
            return Err(actor_unavailable());
        };
        let permissions = effective_authority_permissions(
            &fact.role,
            &crate::attachment_dispatcher_ports::string_list(&role_permissions)?,
            crate::attachment_dispatcher_ports::hr_appointment(c, company_id, user_id, now)
                .await?,
        );
        let person_user_ids =
            crate::attachment_dispatcher_ports::person_user_ids(c, company_id, user_id).await?;
        Ok(UploadsDispatchActor {
            actor: AttachmentDispatchActor {
                user_id: user_id.to_owned(),
                company_id: company_id.to_owned(),
                assignment_id: fact.id.as_str().to_owned(),
                role: fact.role.clone(),
                email: String::new(),
                branch_id: workspace.branch_id.map(|id| id.as_str().to_owned()),
                department_id: workspace.department_id.map(|id| id.as_str().to_owned()),
                permissions,
                modules: fact.modules.clone(),
                holding_id: self.holding.as_str().to_owned(),
                assignment_scope: scope_kind.clone(),
                scope_kind,
                person_user_ids,
                session_id: String::new(),
                branch_slug: workspace.branch_slug.clone(),
                department_slug: workspace.department_slug.clone(),
                expires_at: 0,
            },
            catalogue: crate::generic_attachment_bind::permission_ids().clone(),
            role_modules: fact.modules.clone(),
        })
    }

    async fn resolve_flat_owned(
        &self,
        user_id: &str,
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        now: i64,
        gate: AssignmentGate,
    ) -> Result<UploadsDispatchActor, BusinessError> {
        let mut tx = self.pool.begin().await.map_err(|_| actor_unavailable())?;
        self.resolve_flat(&mut tx, user_id, company_id, branch_id, department_id, now, gate)
            .await
    }
}

#[cfg(feature = "private-field-api")]
impl UploadsActorResolver for UploadsActorResolverImpl {
    #[allow(clippy::too_many_arguments)]
    fn dispatch_actor<'a>(
        &'a self,
        user_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        _target_type: &'a str,
        _purpose_key: &'a str,
        _target_id: &'a str,
        operation: QualityHoldOperation,
        now: i64,
    ) -> UploadsFuture<'a, UploadsDispatchActor> {
        Box::pin(async move {
            self.resolve_flat_owned(
                user_id,
                company_id,
                branch_id,
                department_id,
                now,
                if operation.is_read() {
                    AssignmentGate::Any
                } else {
                    AssignmentGate::Write
                },
            )
            .await
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn context_actor<'a>(
        &'a self,
        context: &'a UploadsContext,
        _target_type: &'a str,
        _purpose_key: &'a str,
        _target_id: &'a str,
        _operation: QualityHoldOperation,
        now: i64,
    ) -> UploadsFuture<'a, UploadsDispatchActor> {
        Box::pin(async move {
            if let Some(current) = context.sealed() {
                let actor = crate::generic_attachment_bind::dispatch_actor(current);
                return Ok(UploadsDispatchActor {
                    role_modules: actor.modules.clone(),
                    catalogue: crate::generic_attachment_bind::permission_ids().clone(),
                    actor,
                });
            }
            self.resolve_flat_owned(
                &context.user_id,
                &context.company_id,
                context.branch_id.as_deref(),
                context.department_id.as_deref(),
                now,
                AssignmentGate::Write,
            )
            .await
        })
    }
}

#[cfg(feature = "private-field-api")]
fn task_state_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_TASK_STATE_UNAVAILABLE",
        "The staff task context is temporarily unavailable.",
    )
}

#[cfg(feature = "private-field-api")]
fn task_tenant_scope(
    holding: &HoldingId,
    context: &UploadsContext,
    scope: &AttachmentTargetScope,
) -> Result<(), BusinessError> {
    if context.holding_id != holding.as_str() || context.company_id != scope.company_id.as_str() {
        return Err(uploads_scope());
    }
    Ok(())
}

#[cfg(feature = "private-field-api")]
fn task_pin_matches(
    scope: &AttachmentTargetScope,
    company_id: &str,
    branch_id: &Option<String>,
    department_id: &Option<String>,
    version: i64,
) -> bool {
    fn norm(value: &Option<String>) -> Option<&str> {
        value.as_deref().filter(|value| !value.is_empty())
    }
    scope.company_id.as_str() == company_id
        && scope.version == version
        && norm(&scope.branch_id) == norm(branch_id)
        && norm(&scope.department_id) == norm(department_id)
}

#[cfg(feature = "private-field-api")]
fn ops_task_actor(
    dispatched: AttachmentDispatchActor,
    context: &UploadsContext,
    now: i64,
) -> Result<OpsStaffTaskActor, BusinessError> {
    if dispatched.user_id != context.user_id
        || dispatched.company_id != context.company_id
        || dispatched.holding_id != context.holding_id
        || dispatched.branch_id != context.branch_id
        || dispatched.department_id != context.department_id
    {
        return Err(uploads_scope());
    }
    let actor = OpsStaffTaskActor {
        user_id: dispatched.user_id,
        assignment_id: dispatched.assignment_id,
        company_id: dispatched.company_id,
        branch_id: dispatched.branch_id,
        department_id: dispatched.department_id,
        permissions: dispatched.permissions,
        modules: dispatched.modules,
        expires_at: context.expires_at,
    };
    if now >= actor.expires_at {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your selected work context changed. Review the current workspace and role.",
        ));
    }
    Ok(actor)
}

#[cfg(feature = "private-field-api")]
pub struct UploadsTaskAuthorizationImpl {
    holding: HoldingId,
    actors: Arc<UploadsActorResolverImpl>,
    clock: Arc<dyn Clock + Send + Sync>,
}

#[cfg(feature = "private-field-api")]
impl UploadsTaskAuthorizationImpl {
    pub fn new(
        holding: HoldingId,
        actors: Arc<UploadsActorResolverImpl>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            holding,
            actors,
            clock,
        }
    }

    async fn resolve_actor(
        &self,
        c: &mut PgConnection,
        context: &UploadsContext,
        now: i64,
    ) -> Result<OpsStaffTaskActor, BusinessError> {
        let dispatched = match context.sealed() {
            Some(current) => crate::generic_attachment_bind::dispatch_actor(current),
            None => {
                self.actors
                    .resolve_flat(
                        c,
                        &context.user_id,
                        &context.company_id,
                        context.branch_id.as_deref(),
                        context.department_id.as_deref(),
                        now,
                        AssignmentGate::TaskState,
                    )
                    .await?
                    .actor
            }
        };
        ops_task_actor(dispatched, context, now)
    }
}

#[cfg(feature = "private-field-api")]
impl UploadsTaskAuthorization for UploadsTaskAuthorizationImpl {
    fn authorized_task_state<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a UploadsContext,
        scope: &'a AttachmentTargetScope,
        owner_id: &'a str,
    ) -> UploadsFuture<'a, Option<String>> {
        Box::pin(async move {
            task_tenant_scope(&self.holding, context, scope)?;
            let now = self.clock.now().get();
            lock_staff_task_sources(connection)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => task_state_unavailable(),
                })?;
            let read_actor = self.resolve_actor(connection, context, now).await?;
            if read_actor.has("records.read")
                && read_actor.modules.iter().any(|module| module == "operations")
            {
                read_actor.require_read(now)?;
            }
            let row = read_staff_task(connection, &read_actor, owner_id, now)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => task_state_unavailable(),
                })?;
            let Some(row) = row else {
                return Ok(None);
            };
            if !task_pin_matches(
                scope,
                &row.company_id,
                &row.branch_id,
                &row.department_id,
                row.version,
            ) {
                return Err(task_state_unavailable());
            }
            require_scope(&read_actor, &row)?;
            Ok(Some(row.state))
        })
    }
}

// ---------------------------------------------------------------------------
// §4 Peel legs
// ---------------------------------------------------------------------------

#[cfg(feature = "private-field-api")]
fn peel_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "FIELD_UPLOAD_RUNTIME_UNAVAILABLE",
        "The Field file runtime is unavailable.",
    )
}

#[cfg(feature = "private-field-api")]
fn peel_invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid file request.")
}

#[cfg(feature = "private-field-api")]
fn peel_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => peel_unavailable(),
    }
}

#[cfg(feature = "private-field-api")]
struct PeelPrepare<'a> {
    upload_id: &'a str,
    media: &'a str,
    bytes: &'a [u8],
    now: i64,
}

#[cfg(feature = "private-field-api")]
pub struct PeelTarget {
    holding: HoldingId,
    pool: PgPool,
    writer: LocalFieldQuarantineWriter,
    catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
}

#[cfg(feature = "private-field-api")]
impl PeelTarget {
    pub fn new(
        holding: HoldingId,
        pool: PgPool,
        writer: LocalFieldQuarantineWriter,
        catalogue: Arc<erpx_commercial_server::public::purchases::CommercialCatalogue>,
    ) -> Self {
        Self {
            holding,
            pool,
            writer,
            catalogue,
        }
    }
}

#[cfg(feature = "private-field-api")]
pub struct NativePeelLeg<C: Clock + Send + Sync + 'static> {
    owner: IntakeOwner,
    targets: Arc<BTreeMap<String, PeelTarget>>,
    configs: Arc<
        BTreeMap<
            (String, String),
            crate::finance_journal_create::FinanceJournalCreateConfiguration,
        >,
    >,
    clock: Arc<C>,
}

#[cfg(feature = "private-field-api")]
impl<C: Clock + Send + Sync + 'static> NativePeelLeg<C> {
    pub fn new(
        owner: IntakeOwner,
        targets: Arc<BTreeMap<String, PeelTarget>>,
        configs: Arc<
            BTreeMap<
                (String, String),
                crate::finance_journal_create::FinanceJournalCreateConfiguration,
            >,
        >,
        clock: Arc<C>,
    ) -> Self {
        Self {
            owner,
            targets,
            configs,
            clock,
        }
    }

    fn leg(&self) -> PeelLeg {
        match self.owner {
            IntakeOwner::FieldVisit => PeelLeg::FieldWriter,
            IntakeOwner::FinancePayment => PeelLeg::FinancePayment,
            IntakeOwner::FieldJournal => PeelLeg::FinanceJournal,
        }
    }

    async fn prepare_sources(&self, c: &mut PgConnection) -> Result<(), BusinessError> {
        match self.owner {
            IntakeOwner::FieldVisit => {
                crate::field_attachment::lock_attachment_sources(c, false)
                    .await
                    .map_err(peel_business)?;
                erpx_manage_erpx_server::public::lock_beta_policy_sources(c)
                    .await
                    .map_err(peel_business)?;
                Ok(())
            }
            IntakeOwner::FinancePayment => {
                crate::finance_service_receipt_files::FinancePaymentIntakeSources
                    .prepare(c)
                    .await
                    .map_err(peel_business)
            }
            IntakeOwner::FieldJournal => {
                crate::finance_field_journal_files::FinanceFieldJournalIntakeSources
                    .prepare(c)
                    .await
                    .map_err(peel_business)
            }
        }
    }

    async fn prepare_unit<A: FieldIntakeAuthority>(
        &self,
        target: &PeelTarget,
        authority: &A,
        actor: &AuthorizedWorkContext,
        input: PeelPrepare<'_>,
    ) -> Result<FieldUploadPreparation, BusinessError> {
        let mut tx = target.pool.begin().await.map_err(|_| peel_unavailable())?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .map_err(|_| peel_unavailable())?;
        self.prepare_sources(&mut tx).await?;
        let prepared = prepare_field_upload(
            &mut tx,
            authority,
            actor,
            input.upload_id,
            input.media,
            input.bytes.to_vec(),
            input.now,
        )
        .await
        .map_err(peel_business)?;
        tx.commit().await.map_err(|_| peel_unavailable())?;
        Ok(prepared)
    }

    async fn complete_unit<A: FieldIntakeAuthority>(
        &self,
        target: &PeelTarget,
        authority: &A,
        actor: &AuthorizedWorkContext,
        upload_id: &str,
        receipt: &FieldQuarantineReceipt,
        pin: &FieldPublicationPin,
    ) -> Result<FieldUploadCompletion, BusinessError> {
        let mut tx = target.pool.begin().await.map_err(|_| peel_unavailable())?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .map_err(|_| peel_unavailable())?;
        self.prepare_sources(&mut tx).await?;
        let result = complete_field_upload(
            &mut tx,
            authority,
            actor,
            upload_id,
            receipt,
            pin,
            self.clock.as_ref(),
        )
        .await
        .map_err(peel_business)?;
        verify_field_completion_pin(&mut tx, pin, self.clock.as_ref())
            .await
            .map_err(peel_business)?;
        tx.commit().await.map_err(|_| peel_unavailable())?;
        Ok(result)
    }

    fn authority<'a>(
        &'a self,
        target: &'a PeelTarget,
        actor: &'a AuthorizedWorkContext,
        company: &'a CompanyId,
    ) -> Result<PeelAuthority<'a, C>, BusinessError> {
        match self.owner {
            IntakeOwner::FieldVisit => Ok(PeelAuthority::Visit(
                crate::field_attachment_intake::FieldAttachmentIntakeAuthority::new(
                    actor,
                    &target.holding,
                    company,
                    &target.catalogue,
                    self.clock.as_ref(),
                ),
            )),
            IntakeOwner::FinancePayment => {
                let config = self
                    .configs
                    .get(&(
                        target.holding.as_str().to_owned(),
                        company.as_str().to_owned(),
                    ))
                    .ok_or_else(peel_unavailable)?;
                Ok(PeelAuthority::Payment(
                    crate::finance_service_receipt_files::FinancePaymentIntakeAuthority::for_read(
                        actor,
                        config,
                        self.clock.as_ref(),
                    ),
                ))
            }
            IntakeOwner::FieldJournal => {
                let config = self
                    .configs
                    .get(&(
                        target.holding.as_str().to_owned(),
                        company.as_str().to_owned(),
                    ))
                    .ok_or_else(peel_unavailable)?;
                Ok(PeelAuthority::Journal(
                    crate::finance_field_journal_files::FinanceFieldJournalIntakeAuthority::for_read(
                        actor,
                        config,
                        self.clock.as_ref(),
                    ),
                ))
            }
        }
    }
}

#[cfg(feature = "private-field-api")]
enum PeelAuthority<'a, C> {
    Visit(crate::field_attachment_intake::FieldAttachmentIntakeAuthority<'a, C>),
    Payment(crate::finance_service_receipt_files::FinancePaymentIntakeAuthority<'a, C>),
    Journal(crate::finance_field_journal_files::FinanceFieldJournalIntakeAuthority<'a, C>),
}

#[cfg(feature = "private-field-api")]
fn peel_completion(value: FieldUploadCompletion) -> serde_json::Value {
    serde_json::json!({"uploadIntentId":value.upload_intent_id,"attachmentLinkId":value.attachment_link_id,"sourceId":value.source_id,"state":value.source_state,"status":"scan_pending"})
}

#[cfg(feature = "private-field-api")]
impl<C: Clock + Send + Sync + 'static> PeelLegService for NativePeelLeg<C> {
    fn upload<'a>(
        &'a self,
        context: &'a UploadsContext,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> UploadsFuture<'a, (u16, serde_json::Value)> {
        Box::pin(async move {
            let actor = match context.sealed() {
                Some(actor) => actor,
                None => {
                    return UnboundPeelDispatch
                        .peeled(context, self.leg(), upload_id, content_type, bytes)
                        .await;
                }
            };
            let target = self
                .targets
                .get(&context.holding_id)
                .ok_or_else(peel_unavailable)?;
            if target.holding.as_str() != context.holding_id
                || actor.holding_id().as_str() != context.holding_id
                || actor.selection().workspace().company_id.as_str() != context.company_id
            {
                return Err(peel_unavailable());
            }
            let company =
                CompanyId::new(context.company_id.clone()).map_err(|_| peel_unavailable())?;
            let media = content_type.ok_or_else(peel_invalid)?.to_owned();
            let now = self.clock.now().get();
            // Unit 1: prepare (mirror Action::Prepare).
            let prepared = match self.authority(target, actor, &company)? {
                PeelAuthority::Visit(authority) => {
                    self.prepare_unit(
                        target,
                        &authority,
                        actor,
                        PeelPrepare {
                            upload_id,
                            media: &media,
                            bytes,
                            now,
                        },
                    )
                    .await?
                }
                PeelAuthority::Payment(authority) => {
                    self.prepare_unit(
                        target,
                        &authority,
                        actor,
                        PeelPrepare {
                            upload_id,
                            media: &media,
                            bytes,
                            now,
                        },
                    )
                    .await?
                }
                PeelAuthority::Journal(authority) => {
                    self.prepare_unit(
                        target,
                        &authority,
                        actor,
                        PeelPrepare {
                            upload_id,
                            media: &media,
                            bytes,
                            now,
                        },
                    )
                    .await?
                }
            };
            let (publication, pin) = match prepared {
                FieldUploadPreparation::Replay(value) => {
                    let data = crate::field_attachment_intake_contracts::checked_field_file_upload(
                        peel_completion(value),
                    )
                    .map_err(|_| peel_unavailable())?;
                    return Ok((202, serde_json::json!({"data": data})));
                }
                FieldUploadPreparation::Pending { publication, pin } => (publication, pin),
            };
            // Publish outside any unit (mirror upload handler).
            let receipt = publish_pinned_field_upload(
                &target.writer,
                &target.pool,
                &pin,
                publication,
                self.clock.as_ref(),
            )
            .await
            .map_err(peel_business)?;
            // Unit 2: complete + verify pin (mirror Action::Complete).
            let result = match self.authority(target, actor, &company)? {
                PeelAuthority::Visit(authority) => {
                    self.complete_unit(target, &authority, actor, upload_id, &receipt, &pin)
                        .await?
                }
                PeelAuthority::Payment(authority) => {
                    self.complete_unit(target, &authority, actor, upload_id, &receipt, &pin)
                        .await?
                }
                PeelAuthority::Journal(authority) => {
                    self.complete_unit(target, &authority, actor, upload_id, &receipt, &pin)
                        .await?
                }
            };
            let data = crate::field_attachment_intake_contracts::checked_field_file_upload(
                peel_completion(result),
            )
            .map_err(|_| peel_unavailable())?;
            Ok((202, serde_json::json!({"data": data})))
        })
    }
}

// ---------------------------------------------------------------------------
// §5 Compat factory + identifiers
// ---------------------------------------------------------------------------

#[cfg(feature = "private-field-api")]
fn catalogue_refs() -> &'static Vec<&'static str> {
    static REFS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    REFS.get_or_init(|| {
        crate::generic_attachment_bind::permission_ids()
            .iter()
            .map(String::as_str)
            .collect()
    })
}

#[cfg(feature = "private-field-api")]
pub struct UploadsSelected<'a> {
    context: Option<&'a AuthorizedWorkContext>,
    clock: &'a (dyn Clock + Sync),
    receipt_scope: Option<CompatReceiptScope>,
}

#[cfg(feature = "private-field-api")]
impl UploadsSelected<'_> {
    async fn require_current(
        &self,
        c: &mut PgConnection,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        match self.context {
            Some(context) => {
                require_selected_actor_current(c, context, self.clock.now().get()).await
            }
            None => Err(BusinessError::new(
                FailureKind::Unavailable,
                "COMPAT_BIND_ADAPTER_UNAVAILABLE",
                "Compatibility binding is not ready.",
            )
            .into()),
        }
    }
}

#[cfg(feature = "private-field-api")]
impl PgCommandAuthority for UploadsSelected<'_> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.require_current(c).await
    }

    async fn authorize(
        &mut self,
        c: &mut PgConnection,
        command: &WorkflowRequest,
    ) -> Result<CommandActor, PgTransactionError<BusinessError>> {
        self.require_current(c).await?;
        let context = self.context.expect("require_current proved Some");
        let mut actor = crate::brand_identity::command_actor(context)?;
        if let Some((branch, department)) = &self.receipt_scope {
            let branch = branch
                .clone()
                .map_or(CommandField::Null, CommandField::Value);
            let department = department
                .clone()
                .map_or(CommandField::Null, CommandField::Value);
            if actor.branch_id != branch || actor.department_id != department {
                let selected_hash = command_fingerprint(
                    &actor,
                    &command.operation,
                    &command.record_id,
                    &command.input,
                )?;
                let retained_selected_receipt: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND request_hash=$2 AND actor_id=$3 AND operation=$4 AND record_id=$5)",
                )
                .bind(&command.key)
                .bind(selected_hash)
                .bind(actor.user_id.as_str())
                .bind(&command.operation)
                .bind(&command.record_id)
                .fetch_one(c)
                .await?;
                if !retained_selected_receipt {
                    actor.branch_id = branch;
                    actor.department_id = department;
                }
            }
        }
        Ok(actor)
    }

    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.require_current(c).await
    }
}

#[cfg(feature = "private-field-api")]
pub struct UploadsCompatFactory {
    ports: crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts,
    portal: crate::generic_bind_family_versions::StaffPortalCollaborationVersions,
    sensitive: crate::generic_bind_family_versions::StaffSensitiveVersions,
    remaining: crate::generic_bind_family_versions::StaffRemainingVersions,
    clock: Arc<dyn Clock + Send + Sync>,
}

#[cfg(feature = "private-field-api")]
impl UploadsCompatFactory {
    pub fn new(clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            ports: crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts::new(),
            portal: crate::generic_bind_family_versions::StaffPortalCollaborationVersions,
            sensitive: crate::generic_bind_family_versions::StaffSensitiveVersions,
            remaining: crate::generic_bind_family_versions::StaffRemainingVersions,
            clock,
        }
    }
}

#[cfg(feature = "private-field-api")]
impl CompatBindFactory for UploadsCompatFactory {
    type Authority<'a> = UploadsSelected<'a>;
    type Versions<'a> = AuthorizeGenericBindVersions<
        'a,
        crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts,
        crate::generic_bind_family_versions::StaffPortalCollaborationVersions,
        crate::generic_bind_family_versions::StaffSensitiveVersions,
        crate::generic_bind_family_versions::StaffRemainingVersions,
    >;

    fn authority<'a>(
        &'a self,
        context: &'a UploadsContext,
        receipt_scope: CompatReceiptScope,
    ) -> Self::Authority<'a> {
        UploadsSelected {
            context: context.sealed(),
            clock: self.clock.as_ref(),
            receipt_scope: Some(receipt_scope),
        }
    }

    fn versions<'a>(&'a self, role_modules: &'a [String], now: i64) -> Self::Versions<'a> {
        AuthorizeGenericBindVersions::new(
            &self.ports,
            &self.portal,
            &self.sensitive,
            &self.remaining,
            catalogue_refs().as_slice(),
            role_modules,
            now,
        )
    }
}

#[cfg(feature = "private-field-api")]
pub struct UploadIdentifiers;

#[cfg(feature = "private-field-api")]
impl erpx_platform_shared_server::public::IdentifierSource for UploadIdentifiers {
    fn next(&mut self) -> erpx_platform_shared_server::public::RecordId {
        erpx_platform_shared_server::public::RecordId::new(uuid::Uuid::new_v4().to_string())
            .expect("UUID is a valid record identifier")
    }
}

#[cfg(all(test, feature = "private-field-api"))]
mod uploads_task_authorization_tests {
    use super::*;
    use erpx_operations_server::public::staff_tasks::TaskRow;

    fn context() -> UploadsContext {
        UploadsContext {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            holding_id: "holding-1".into(),
            expires_at: 2_000,
            sealed: None,
        }
    }

    fn scope() -> AttachmentTargetScope {
        AttachmentTargetScope::new(
            CompanyId::new("company-1".to_owned()).unwrap(),
            Some("branch-1".into()),
            Some("dept-1".into()),
            3,
        )
        .unwrap()
    }

    fn dispatched() -> AttachmentDispatchActor {
        AttachmentDispatchActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            assignment_id: "assignment-1".into(),
            role: "staff".into(),
            email: String::new(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            permissions: vec!["records.read".into()],
            modules: vec!["operations".into()],
            holding_id: "holding-1".into(),
            assignment_scope: "branch".into(),
            scope_kind: "branch".into(),
            person_user_ids: vec!["user-1".into()],
            session_id: "session-1".into(),
            branch_slug: None,
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }

    #[test]
    fn uploads_task_authorization_tenant_scope_accepts_matching_tenant() {
        let holding = HoldingId::new("holding-1".to_owned()).unwrap();
        assert!(task_tenant_scope(&holding, &context(), &scope()).is_ok());
    }

    #[test]
    fn uploads_task_authorization_tenant_scope_refuses_drift() {
        let holding = HoldingId::new("holding-1".to_owned()).unwrap();
        let mut drifted = context();
        drifted.holding_id = "holding-2".into();
        let error = task_tenant_scope(&holding, &drifted, &scope()).unwrap_err();
        assert_eq!(error.code, "FILES_SCOPE_REQUIRED");
        let other_scope = AttachmentTargetScope::new(
            CompanyId::new("company-2".to_owned()).unwrap(),
            None,
            None,
            3,
        )
        .unwrap();
        let error = task_tenant_scope(&holding, &context(), &other_scope).unwrap_err();
        assert_eq!(error.code, "FILES_SCOPE_REQUIRED");
    }

    #[test]
    fn uploads_task_authorization_actor_copies_and_gates_currentness() {
        let actor = ops_task_actor(dispatched(), &context(), 1_000).unwrap();
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(actor.expires_at, 2_000);
        let expired = ops_task_actor(dispatched(), &context(), 2_000).unwrap_err();
        assert_eq!(expired.code, "WORK_CONTEXT_CHANGED");
        let mut no_module = dispatched();
        no_module.modules = vec!["finance".into()];
        no_module.permissions = vec!["records.write".into()];
        let actor = ops_task_actor(no_module, &context(), 1_000).unwrap();
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.modules, vec!["finance".to_owned()]);
        let mut drifted = dispatched();
        drifted.company_id = "company-2".into();
        let error = ops_task_actor(drifted, &context(), 1_000).unwrap_err();
        assert_eq!(error.code, "FILES_SCOPE_REQUIRED");
    }

    fn row(branch_id: Option<&str>, department_id: Option<&str>) -> TaskRow {
        TaskRow {
            id: "task-1".into(),
            company_id: "company-1".into(),
            branch_id: branch_id.map(ToOwned::to_owned),
            department_id: department_id.map(ToOwned::to_owned),
            title: "Task".into(),
            description: String::new(),
            creator_user_id: "user-1".into(),
            assignee_user_id: "user-1".into(),
            due_at: None,
            project_id: None,
            source_post_id: None,
            start_approvers_json: "[]".into(),
            completion_approvers_json: "[]".into(),
            state: "open".into(),
            blocked_reason: None,
            revision: 1,
            version: 3,
            template_id: None,
            template_version: None,
            schedule_id: None,
            occurrence_at: None,
            completion_note: String::new(),
            active_delegation_id: None,
            active_delegate_user_id: None,
            active_delegate_name: None,
            active_delegate_expires_at: None,
            active_delegate_reason: None,
            active_delegate_version: None,
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn uploads_task_read_gate_refuses_write_only_and_wrong_module() {
        let mut write_only = dispatched();
        write_only.permissions = vec!["records.write".into()];
        let actor = ops_task_actor(write_only, &context(), 1_000).unwrap();
        assert_eq!(
            actor.require_read(1_000).unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
        let mut wrong_module = dispatched();
        wrong_module.modules = vec!["finance".into()];
        let actor = ops_task_actor(wrong_module, &context(), 1_000).unwrap();
        assert_eq!(actor.require_read(1_000).unwrap_err().code, "MODULE_FORBIDDEN");
        let actor = ops_task_actor(dispatched(), &context(), 1_000).unwrap();
        assert!(actor.require_read(1_000).is_ok());
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(actor.department_id.as_deref(), Some("dept-1"));
    }

    #[test]
    fn uploads_task_scope_refuses_cross_branch_and_department_rows() {
        let actor = ops_task_actor(dispatched(), &context(), 1_000).unwrap();
        assert!(require_scope(&actor, &row(Some("branch-1"), Some("dept-1"))).is_ok());
        assert_eq!(
            require_scope(&actor, &row(Some("branch-2"), Some("dept-1")))
                .unwrap_err()
                .code,
            "TASK_SCOPE_REQUIRED"
        );
        assert_eq!(
            require_scope(&actor, &row(Some("branch-1"), Some("dept-2")))
                .unwrap_err()
                .code,
            "TASK_SCOPE_REQUIRED"
        );
        let mut wrong_assignment = dispatched();
        wrong_assignment.assignment_id = "assignment-2".into();
        wrong_assignment.permissions = vec!["records.write".into()];
        let actor = ops_task_actor(wrong_assignment, &context(), 1_000).unwrap();
        assert_eq!(
            actor.require_read(1_000).unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn uploads_task_pin_requires_exact_company_branch_department_version() {
        let scope = scope();
        let branch = Some("branch-1".to_owned());
        let department = Some("dept-1".to_owned());
        assert!(task_pin_matches(&scope, "company-1", &branch, &department, 3));
        assert!(!task_pin_matches(
            &scope,
            "company-2",
            &branch,
            &department,
            3
        ));
        assert!(!task_pin_matches(
            &scope,
            "company-1",
            &Some("branch-2".to_owned()),
            &department,
            3
        ));
        assert!(!task_pin_matches(
            &scope,
            "company-1",
            &branch,
            &Some("dept-2".to_owned()),
            3
        ));
        assert!(!task_pin_matches(&scope, "company-1", &branch, &department, 4));
        assert!(!task_pin_matches(&scope, "company-1", &None, &department, 3));
    }

    #[test]
    fn uploads_actor_gated_assignment_picks_unique_writer() {
        let permissions = vec![
            vec!["records.read".to_owned()],
            vec!["records.read".to_owned(), "records.write".to_owned()],
        ];
        assert_eq!(gated_assignment(&permissions), Some(1));
        let both = vec![
            vec!["records.write".to_owned()],
            vec!["records.write".to_owned()],
        ];
        assert_eq!(gated_assignment(&both), None);
        let neither = vec![vec!["records.read".to_owned()]];
        assert_eq!(gated_assignment(&neither), None);
        assert_eq!(gated_assignment(&[]), None);
    }

    #[test]
    fn uploads_task_assignment_prefers_read_capable_then_unique_writer() {
        let ops = vec!["operations".to_owned()];
        let finance = vec!["finance".to_owned()];
        let read_on_second = vec![
            vec!["records.write".to_owned()],
            vec!["records.read".to_owned()],
        ];
        let modules = vec![ops.clone(), ops.clone()];
        assert_eq!(task_assignment(&read_on_second, &modules), Some(1));
        assert_eq!(read_assignment(&read_on_second, &modules), Some(1));
        let write_only = vec![
            vec!["records.write".to_owned()],
            vec!["records.read".to_owned()],
        ];
        let wrong_module = vec![ops.clone(), finance.clone()];
        assert_eq!(task_assignment(&write_only, &wrong_module), Some(0));
        assert_eq!(read_assignment(&write_only, &wrong_module), None);
        let both_read = vec![
            vec!["records.read".to_owned(), "records.write".to_owned()],
            vec!["records.read".to_owned()],
        ];
        assert_eq!(task_assignment(&both_read, &modules), Some(0));
        assert_eq!(read_assignment(&both_read, &modules), None);
        let neither_unique = vec![
            vec!["records.write".to_owned()],
            vec!["records.write".to_owned()],
        ];
        assert_eq!(task_assignment(&neither_unique, &modules), None);
        assert_eq!(task_assignment(&[], &[]), None);
    }
}
