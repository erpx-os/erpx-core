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
use erpx_files_server::public::generic_attachment_bind::AuthorizeGenericBindVersions;
#[cfg(feature = "private-field-api")]
use erpx_files_server::public::native_r3_uploads::{
    CompatBindFactory, CompatReceiptScope, PeelLeg, PeelLegService, UnboundPeelDispatch,
    UploadsActorResolver, UploadsContext, UploadsDispatchActor, UploadsFuture, UploadsPeelDispatch,
    UploadsSessionResolver,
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
            module: Some("files".into()),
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
        user_id: &str,
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        now: i64,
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
        let mut tx = self.pool.begin().await.map_err(|_| actor_unavailable())?;
        sqlx::query(
            "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members IN SHARE MODE",
        )
        .execute(&mut *tx)
        .await
        .map_err(|_| actor_unavailable())?;
        lock_hierarchy_sources(&mut tx)
            .await
            .map_err(|_| actor_unavailable())?;
        let rows = sqlx::query(SQL_UPLOAD_ACTOR_ASSIGNMENTS)
            .bind(user_id)
            .bind(company_id)
            .bind(now)
            .fetch_all(&mut *tx)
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
        let (fact, scope_kind, role_permissions) = match applicable.len() {
            1 => applicable.pop().expect("len checked"),
            0 => return Err(actor_assignment_not_found()),
            _ => return Err(actor_unavailable()),
        };
        let permissions = effective_authority_permissions(
            &fact.role,
            &crate::attachment_dispatcher_ports::string_list(&role_permissions)?,
            crate::attachment_dispatcher_ports::hr_appointment(&mut tx, company_id, user_id, now)
                .await?,
        );
        let person_user_ids =
            crate::attachment_dispatcher_ports::person_user_ids(&mut tx, company_id, user_id)
                .await?;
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
            },
            catalogue: crate::generic_attachment_bind::permission_ids().clone(),
            role_modules: fact.modules.clone(),
        })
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
        _operation: QualityHoldOperation,
        now: i64,
    ) -> UploadsFuture<'a, UploadsDispatchActor> {
        Box::pin(async move {
            self.resolve_flat(user_id, company_id, branch_id, department_id, now)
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
            self.resolve_flat(
                &context.user_id,
                &context.company_id,
                context.branch_id.as_deref(),
                context.department_id.as_deref(),
                now,
            )
            .await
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
