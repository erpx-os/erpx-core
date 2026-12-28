//! Native Talent lifecycle composition.
//!
//! Account session, current IAM authority and the serializable Holding unit are
//! resolved here; candidate/application/proposal/offer rules stay in the Talent
//! owner. Offers without a Finance money-snapshot producer fail closed.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchase_command_boundary::{
        PurchaseCommandBoundary, PurchaseCommandScope, lock_company_purchase_advisory_sources,
    },
    purchases::{
        CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
        lock_purchase_read_sources,
    },
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    selected_command_authority::require_selected_actor_current,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_talent_server::public::candidate::{
    CREATE_OPERATION as CREATE_CANDIDATE_OPERATION, CandidateFuture, CandidateRequest,
    CandidateRow, PgTalentCandidates, PrivacyAction, PrivacyEventRow, PrivacyRequest,
    TalentActor, TalentCandidateReadRepository, candidate_id, candidate_not_found,
    candidate_privacy_workspace, candidate_privacy_workspace_with_purchase,
    change_candidate_privacy_with_legacy_session,
    create_candidate, erased_email, is_erased, redacted_name,
    require_privacy_permission, require_privacy_scope,
};
use erpx_talent_server::public::offer::{
    OfferChange, OfferRequest, PgTalentOffers, change_offer, create_offer, hire_handoff_queue,
    hire_handoff_source,
};
use erpx_talent_server::public::talent_application::{
    ApplicationChange, ApplicationRequest, CREATE_APPLICATION_OPERATION, CREATE_PROPOSAL_OPERATION,
    PgTalentApplications, ProposalChange, ProposalRequest, application_id, change_application,
    change_proposal, create_application, create_proposal, proposal_id,
};
use erpx_talent_server::public::talent_http::{
    TalentLifecycleHttpBackend, TalentLifecycleHttpCommand, TalentLifecycleHttpFuture,
    TalentLifecycleHttpRequest, TalentLifecycleHttpResponse,
};
use erpx_talent_server::public::talent_purchase::{
    TalentCapability, TalentEnforcementMode, TalentPurchaseControl, TalentPurchaseFuture,
    TalentPurchaseRead, require_talent_history, talent_purchase_controls,
};
use erpx_talent_server::public::talent_workspace::{
    PgTalentWorkspace, TalentWorkspace, talent_workspace,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::{io::Write, sync::Arc};

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "TALENT_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_UNAVAILABLE",
        "The Talent service is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn parse<T: serde::de::DeserializeOwned>(body: &Value) -> Result<T, BusinessError> {
    serde_json::from_value(body.clone())
        .map_err(|_| BusinessError::invalid("TALENT_INPUT_INVALID", "Review the Talent input."))
}

fn talent_to_package_mode(mode: TalentEnforcementMode) -> PackageEnforcementMode {
    match mode {
        TalentEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
        TalentEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
        TalentEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
    }
}

fn package_to_talent_mode(mode: PackageEnforcementMode) -> TalentEnforcementMode {
    match mode {
        PackageEnforcementMode::Disabled => TalentEnforcementMode::Disabled,
        PackageEnforcementMode::Shadow => TalentEnforcementMode::Shadow,
        PackageEnforcementMode::Enforced => TalentEnforcementMode::Enforced,
    }
}

/// Composition binding of the Talent purchased-history port onto the
/// Commercial capability decision reader over the caller's unit:
/// `check_history` is `require` at purpose `history` (enforced denial
/// surfaces the package error, never rows downstream) and `accesses`
/// is the grouped purchase snapshot in request order. Modes map 1:1;
/// disabled never reaches this adapter because the Talent use cases
/// short-circuit it before any fact read.
struct TalentPurchaseAdapter<'c> {
    connection: &'c mut PgConnection,
    catalogue: &'c CommercialCatalogue,
}

impl<'c> TalentPurchaseAdapter<'c> {
    fn new(connection: &'c mut PgConnection, catalogue: &'c CommercialCatalogue) -> Self {
        Self {
            connection,
            catalogue,
        }
    }
}

impl TalentPurchaseRead for TalentPurchaseAdapter<'_> {
    fn check_history<'a>(
        &'a mut self,
        company_id: &'a str,
        capability: TalentCapability,
        mode: TalentEnforcementMode,
        now_ms: i64,
    ) -> TalentPurchaseFuture<'a, ()> {
        Box::pin(async move {
            let company = CompanyId::new(company_id.to_owned())?;
            let check = PgCapabilityDecisionReader::new(
                company,
                &mut *self.connection,
                self.catalogue,
            )
            .require(
                capability.as_str(),
                CapabilityPurpose::History,
                talent_to_package_mode(mode),
                TimestampMillis::new(now_ms),
            )
            .await
            .map_err(business)?;
            if mode == TalentEnforcementMode::Shadow
                && let (Some(decision), Some(revision)) = (&check.decision, &check.revision)
            {
                log_purchase_observation(&serde_json::json!({
                    "event": "commercial.purchase.shadow", "phase": "read",
                    "companyId": company_id, "capability": capability.as_str(),
                    "purpose": "history", "code": decision.code.as_code(),
                    "purchaseRevision": revision,
                }));
            }
            Ok(())
        })
    }

    fn accesses<'a>(
        &'a mut self,
        company_id: &'a str,
        capabilities: &'a [TalentCapability],
        mode: TalentEnforcementMode,
        now_ms: i64,
    ) -> TalentPurchaseFuture<'a, Vec<TalentPurchaseControl>> {
        Box::pin(async move {
            let company = CompanyId::new(company_id.to_owned())?;
            let names: Vec<String> = capabilities
                .iter()
                .map(|capability| capability.as_str().to_owned())
                .collect();
            let accesses =
                PgCapabilityDecisionReader::new(company, &mut *self.connection, self.catalogue)
                    .accesses(
                        &names,
                        talent_to_package_mode(mode),
                        TimestampMillis::new(now_ms),
                    )
                    .await
                    .map_err(business)?;
            let mut out = Vec::with_capacity(capabilities.len());
            for capability in capabilities {
                let access = accesses
                    .get(capability.as_str())
                    .ok_or_else(unavailable)?;
                if mode == TalentEnforcementMode::Shadow {
                    for (purpose, code) in [
                        ("new-work", access.codes.new_work),
                        ("settle-existing", access.codes.settle_existing),
                        ("history", access.codes.history),
                    ] {
                        log_purchase_observation(&serde_json::json!({
                            "event": "commercial.purchase.shadow", "phase": "read",
                            "companyId": company_id, "capability": capability.as_str(),
                            "purpose": purpose, "code": code.as_code(),
                            "purchaseRevision": access.revision,
                        }));
                    }
                }
                out.push(TalentPurchaseControl {
                    new_work: access.new_work,
                    settle_existing: access.settle_existing,
                    history: access.history,
                    revision: access.revision.clone(),
                });
            }
            Ok(out)
        })
    }
}

/// Detail-payload purchase resolver (lead binding for
/// `retire.talent.detail-page-composition`): enforcement mode resolves
/// composition-side via `privacy_package_mode()`; disabled yields wire
/// null without touching the port. Authority parity: the native detail
/// reader resolves IAM header facts before calling this port, so the TS
/// `requireTalentCurrentAuthority` re-witness side effects are dropped
/// as a stated parity exception (sheet decision 2, recommended default).
pub struct TalentDetailPurchaseResolver {
    catalogue: CommercialCatalogue,
}

impl TalentDetailPurchaseResolver {
    pub fn new() -> Result<Self, BusinessError> {
        Ok(Self {
            catalogue: current_package_catalogue()?,
        })
    }
}

impl erpx_talent_server::public::native_talent_detail::TalentDetailPurchases
    for TalentDetailPurchaseResolver
{
    fn purchases<'a>(
        &'a self,
        company_id: &'a str,
        now_ms: i64,
        connection: &'a mut PgConnection,
    ) -> erpx_talent_server::public::native_talent_detail::TalentDetailReadFuture<
        'a,
        Option<Vec<TalentPurchaseControl>>,
    > {
        Box::pin(async move {
            let mode = package_to_talent_mode(privacy_package_mode()?);
            if mode == TalentEnforcementMode::Disabled {
                return Ok(None);
            }
            let controls = TalentPurchaseAdapter::new(connection, &self.catalogue)
                .accesses(company_id, &TalentCapability::ALL, mode, now_ms)
                .await?;
            Ok(Some(controls))
        })
    }
}

/// Shares one `&mut PgConnection` between the candidate repository and
/// the purchase reader for the privacy read, whose owner phases
/// interleave both ports over the same serializable unit.
struct PrivacyRepository<'c> {
    connection: &'c tokio::sync::Mutex<&'c mut PgConnection>,
}

impl TalentCandidateReadRepository for PrivacyRepository<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        write: bool,
        now: i64,
    ) -> CandidateFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            PgTalentCandidates::new(&mut connection)
                .current_authority(actor, write, now)
                .await
        })
    }

    fn current_privacy_authority<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        now: i64,
    ) -> CandidateFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            PgTalentCandidates::new(&mut connection)
                .current_privacy_authority(actor, now)
                .await
        })
    }

    fn candidate<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        id: &'a str,
    ) -> CandidateFuture<'a, Option<CandidateRow>, Self::Error> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            PgTalentCandidates::new(&mut connection)
                .candidate(actor, id)
                .await
        })
    }

    fn privacy_events<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        id: &'a str,
    ) -> CandidateFuture<'a, Vec<PrivacyEventRow>, Self::Error> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            PgTalentCandidates::new(&mut connection)
                .privacy_events(actor, id)
                .await
        })
    }

    fn assignment_version<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> CandidateFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            PgTalentCandidates::new(&mut connection)
                .assignment_version(actor)
                .await
        })
    }
}

struct PrivacyPurchases<'c> {
    connection: &'c tokio::sync::Mutex<&'c mut PgConnection>,
    catalogue: &'c CommercialCatalogue,
}

impl TalentPurchaseRead for PrivacyPurchases<'_> {
    fn check_history<'a>(
        &'a mut self,
        company_id: &'a str,
        capability: TalentCapability,
        mode: TalentEnforcementMode,
        now_ms: i64,
    ) -> TalentPurchaseFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            TalentPurchaseAdapter::new(&mut connection, self.catalogue)
                .check_history(company_id, capability, mode, now_ms)
                .await
        })
    }

    fn accesses<'a>(
        &'a mut self,
        company_id: &'a str,
        capabilities: &'a [TalentCapability],
        mode: TalentEnforcementMode,
        now_ms: i64,
    ) -> TalentPurchaseFuture<'a, Vec<TalentPurchaseControl>> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            TalentPurchaseAdapter::new(&mut connection, self.catalogue)
                .accesses(company_id, capabilities, mode, now_ms)
                .await
        })
    }
}

fn talent_workspace_value(
    workspace: &TalentWorkspace,
    can_write: bool,
    purchases: Option<&[TalentPurchaseControl]>,
) -> Value {
    let mut value = serde_json::json!({
        "requisitions": workspace.requisitions.iter().map(|row| serde_json::json!({
            "id": row.id,
            "company_id": row.company_id,
            "branch_id": row.branch_id,
            "department_id": row.department_id,
            "job_title": row.job_title,
            "openings": row.openings,
            "target_start_date": row.target_start_date,
            "description": row.description,
            "status": row.status,
            "created_by": row.created_by,
            "reviewed_by": row.reviewed_by,
            "version": row.version,
            "created_at": row.created_at,
            "updated_at": row.updated_at,
        })).collect::<Vec<_>>(),
        "candidates": workspace.candidates.iter().map(|row| serde_json::json!({
            "id": row.id,
            "legal_name": redacted_name(&row.status, &row.legal_name),
            "email": if is_erased(&row.status) { erased_email(&row.id) } else { row.email.clone() },
            "phone": if is_erased(&row.status) { None } else { row.phone.clone() },
            "retention_until": row.retention_until,
            "status": row.status,
            "version": row.version,
            "updated_at": row.updated_at,
        })).collect::<Vec<_>>(),
        "applications": workspace.applications.iter().map(|row| serde_json::json!({
            "id": row.id,
            "company_id": row.company_id,
            "requisition_id": row.requisition_id,
            "requisition_version": row.requisition_version,
            "candidate_id": row.candidate_id,
            "status": row.status,
            "owner_id": row.owner_id,
            "created_by": row.created_by,
            "version": row.version,
            "created_at": row.created_at,
            "updated_at": row.updated_at,
            "job_title": row.job_title,
            "candidate_name": redacted_name(&row.candidate_status, &row.candidate_name),
            "candidate_status": row.candidate_status,
            "interview_starts_at": row.interview_starts_at,
            "interview_ends_at": row.interview_ends_at,
            "owner_eligible": row.owner_eligible,
        })).collect::<Vec<_>>(),
        "people": workspace.people.iter().map(|row| serde_json::json!({
            "id": row.id,
            "name": row.name,
        })).collect::<Vec<_>>(),
        "actorId": workspace.actor_id,
        "canReview": workspace.can_review,
        "canWrite": can_write,
    });
    if let Some(controls) = purchases {
        let object = controls
            .iter()
            .zip(TalentCapability::ALL.iter())
            .map(|(control, capability)| {
                (
                    capability.as_str().to_owned(),
                    serde_json::json!({
                        "newWork": control.new_work,
                        "settleExisting": control.settle_existing,
                        "history": control.history,
                        "revision": control.revision,
                    }),
                )
            })
            .collect::<serde_json::Map<String, Value>>();
        value["purchases"] = Value::Object(object);
    }
    value
}

#[derive(Clone, Copy)]
struct CandidatePrivacySources {
    write: bool,
    read: bool,
}

impl HoldingWorkSourcePreparation for CandidatePrivacySources {
    fn prepare<'c>(&'c self, connection: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if !self.write && !self.read {
                return Ok(());
            }
            if !self.write {
                lock_purchase_read_sources(&mut *connection).await?;
                return Ok(());
            }
            sqlx::query("LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE NOWAIT")
                .execute(&mut *connection)
                .await
                .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
            sqlx::query("LOCK TABLE company_package_history_rights IN SHARE MODE NOWAIT")
                .execute(&mut *connection)
                .await
                .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
            sqlx::query(
                "LOCK TABLE talent_requisitions,talent_candidates,talent_applications,talent_proposals,\
                 talent_offers,talent_hire_handoffs,talent_hire_consumption_receipts \
                 IN SHARE ROW EXCLUSIVE MODE NOWAIT",
            )
            .execute(connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
            Ok(())
        })
    }
}

fn privacy_package_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_TALENT_PACKAGE_ENFORCEMENT").as_deref() {
        Ok("disabled") | Err(std::env::VarError::NotPresent) => PackageEnforcementMode::Disabled,
        Ok("shadow") => PackageEnforcementMode::Shadow,
        Ok("enforced") => PackageEnforcementMode::Enforced,
        _ => return Err(BusinessError::new(
            FailureKind::Unavailable, "PACKAGE_ENFORCEMENT_CONFIGURATION",
            "Package enforcement is unavailable.",
        )),
    };
    if mode != PackageEnforcementMode::Disabled
        && !matches!(std::env::var("ERPX_ENVIRONMENT").as_deref(), Ok("development" | "local"))
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable, "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn log_purchase_observation(event: &impl serde::Serialize) {
    let mut output = std::io::stdout().lock();
    if serde_json::to_writer(&mut output, event).is_ok() {
        let _ = output.write_all(b"\n");
    }
}

const CANDIDATE_SOURCE_IMAGE_QUERY: &str =
    "SELECT to_jsonb(c)::text FROM talent_candidates c WHERE c.id=$1 AND c.company_id=$2";
const APPLICATION_SOURCE_IMAGE_QUERY: &str =
    "SELECT to_jsonb(a)::text FROM talent_applications a WHERE a.id=$1 AND a.company_id=$2";
const PROPOSAL_SOURCE_IMAGE_QUERY: &str = "SELECT to_jsonb(p)::text FROM talent_proposals p JOIN talent_applications a ON a.id=p.application_id WHERE p.id=$1 AND a.company_id=$2";

fn create_purpose(replay: bool) -> CapabilityPurpose {
    if replay {
        return CapabilityPurpose::History;
    }
    CapabilityPurpose::NewWork
}

async fn source_image(
    connection: &mut PgConnection,
    company: &CompanyId,
    record_id: &str,
    query: &'static str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar(query)
        .bind(record_id)
        .bind(company.as_str())
        .fetch_optional(connection)
        .await?)
}

async fn privacy_source_image(
    connection: &mut PgConnection,
    company: &CompanyId,
    candidate_id: &str,
) -> Result<Option<String>, Error> {
    source_image(
        connection,
        company,
        candidate_id,
        CANDIDATE_SOURCE_IMAGE_QUERY,
    )
    .await
}

async fn begin_create_purchase(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    actor: &TalentActor,
    holding: &HoldingId,
    mode: PackageEnforcementMode,
    now: i64,
    key: &str,
    operation: &str,
    record_id: &str,
    capability: TalentCapability,
    boundary_key: String,
) -> Result<Option<(PurchaseCommandBoundary, CommercialCatalogue)>, Error> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    require_selected_actor_current(connection, current, now).await?;
    lock_company_purchase_advisory_sources(connection, &actor.company_id).await?;
    let replay: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 \
         AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4 AND record_id=$5)",
    )
    .bind(key)
    .bind(operation)
    .bind(actor.user_id.as_str())
    .bind(actor.company_id.as_str())
    .bind(record_id)
    .fetch_one(&mut *connection)
    .await?;
    let catalogue = current_package_catalogue()?;
    let purpose = create_purpose(replay);
    let admission =
        PgCapabilityDecisionReader::new(actor.company_id.clone(), connection, &catalogue)
            .require(
                capability.as_str(),
                purpose,
                mode,
                TimestampMillis::new(now),
            )
            .await?;
    if mode == PackageEnforcementMode::Shadow
        && let (Some(decision), Some(revision)) = (admission.decision, admission.revision)
    {
        log_purchase_observation(&serde_json::json!({
            "event": "commercial.purchase.shadow", "phase": "read",
            "companyId": actor.company_id.as_str(), "capability": capability.as_str(),
            "purpose": purpose, "code": decision.code.as_code(), "purchaseRevision": revision,
        }));
    }
    let mut purchase = PurchaseCommandBoundary::new(
        mode,
        boundary_key,
        PurchaseCommandScope {
            company_id: actor.company_id.clone(),
            capability: capability.as_str().to_owned(),
            purpose,
        },
    )?
    .ok_or_else(unavailable)?;
    purchase.begin(connection, holding, &catalogue).await?;
    Ok(Some((purchase, catalogue)))
}

async fn complete_create_purchase<C: Clock>(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    clock: &C,
    holding: &HoldingId,
    mut purchase: PurchaseCommandBoundary,
    catalogue: &CommercialCatalogue,
    company: &CompanyId,
    record_id: &str,
    image_query: &'static str,
    changed_message: &'static str,
) -> Result<(), Error> {
    let image = source_image(connection, company, record_id, image_query).await?;
    sqlx::raw_sql(
        "SET CONSTRAINTS finance_book_projection IMMEDIATE; \
         SET CONSTRAINTS finance_book_projection DEFERRED; SET CONSTRAINTS ALL IMMEDIATE",
    )
    .execute(&mut *connection)
    .await?;
    require_selected_actor_current(connection, current, clock.now().get()).await?;
    if image.is_none() || source_image(connection, company, record_id, image_query).await? != image {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TALENT_SOURCE_CHANGED",
            changed_message,
        )
        .into());
    }
    let completed = purchase.complete(connection, holding, catalogue).await?;
    if let Some(observation) = completed.observation {
        log_purchase_observation(&observation);
    }
    Ok(())
}

#[derive(Clone)]
pub struct TalentConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl TalentConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn talent_actor(current: &AuthorizedWorkContext) -> Result<TalentActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(TalentActor {
        user_id: current.user_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        role: Some(assignment.role.clone()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: current.expires_at(),
    })
}

async fn today(connection: &mut PgConnection) -> Result<String, Error> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')",
    )
    .fetch_one(&mut *connection)
    .await?)
}

pub struct TalentService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: TalentConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> TalentService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: TalentConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    async fn candidate_privacy_command(
        &self,
        host: &str,
        proof: DeviceProof,
        mut selection: HoldingWorkspaceRequest,
        candidate_id: String,
        body: Value,
        idempotency_key: String,
    ) -> Result<TalentLifecycleHttpResponse, Error> {
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        selection.mutation = true;
        if selection.expected.is_none() {
            return Err(scope().into());
        }
        self.authorizer
            .execute_with_sources_deferred(
                host, proof, move || Ok(selection),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "talent".into(),
                    api: true,
                },
                CandidatePrivacySources {
                    write: privacy_package_mode()
                        .is_ok_and(|mode| mode != PackageEnforcementMode::Disabled),
                    read: false,
                },
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let candidate_id = candidate_id.clone();
                    let body = body.clone();
                    let idempotency_key = idempotency_key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        let actor = talent_actor(current)?;
                        let now = clock.now();
                        let input: PrivacyRequest = parse(&body)?;
                        let key = CommandKey::new(idempotency_key)?;
                        let mode = privacy_package_mode()?;
                        if mode == PackageEnforcementMode::Disabled {
                            let mut repository = PgTalentCandidates::new(connection);
                            let data = change_candidate_privacy_with_legacy_session(
                                &mut repository, &actor, &key, &candidate_id, &input, now.get(),
                                current.session_id(),
                            ).await?;
                            return Ok(TalentLifecycleHttpResponse { data, context: context(current) });
                        }

                        require_privacy_scope(&actor, now.get())?;
                        require_privacy_permission(&actor, input.action)?;
                        require_selected_actor_current(connection, current, now.get()).await?;
                        lock_company_purchase_advisory_sources(connection, &actor.company_id).await?;
                        let replay: bool = sqlx::query_scalar(
                            "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 \
                             AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4)",
                        )
                        .bind(key.as_str())
                        .bind(input.action.operation())
                        .bind(actor.user_id.as_str())
                        .bind(actor.company_id.as_str())
                        .fetch_one(&mut *connection)
                        .await?;
                        if privacy_source_image(connection, &actor.company_id, &candidate_id).await?.is_none() {
                            return Err(candidate_not_found().into());
                        }
                        let purpose = if replay || input.action != PrivacyAction::Withdraw {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::SettleExisting
                        };
                        let catalogue = current_package_catalogue()?;
                        let admission = PgCapabilityDecisionReader::new(actor.company_id.clone(), connection, &catalogue)
                            .require("recruit.candidates", purpose, mode, now)
                            .await?;
                        if mode == PackageEnforcementMode::Shadow
                            && let (Some(decision), Some(revision)) = (admission.decision, admission.revision)
                        {
                            log_purchase_observation(&serde_json::json!({
                                "event": "commercial.purchase.shadow", "phase": "read",
                                "companyId": actor.company_id.as_str(), "capability": "recruit.candidates",
                                "purpose": purpose, "code": decision.code.as_code(), "purchaseRevision": revision,
                            }));
                        }
                        let mut purchase = PurchaseCommandBoundary::new(
                            mode, format!("talent-privacy:{}", key.as_str()),
                            PurchaseCommandScope {
                                company_id: actor.company_id.clone(),
                                capability: "recruit.candidates".to_owned(),
                                purpose,
                            },
                        )?.ok_or_else(unavailable)?;
                        purchase.begin(connection, &holding, &catalogue).await?;
                        let mut repository = PgTalentCandidates::new(connection);
                        let data = change_candidate_privacy_with_legacy_session(
                            &mut repository, &actor, &key, &candidate_id, &input, now.get(),
                            current.session_id(),
                        ).await?;
                        let image = privacy_source_image(connection, &actor.company_id, &candidate_id).await?;
                        sqlx::raw_sql(
                            "SET CONSTRAINTS finance_book_projection IMMEDIATE; \
                             SET CONSTRAINTS finance_book_projection DEFERRED; SET CONSTRAINTS ALL IMMEDIATE",
                        )
                        .execute(&mut *connection)
                        .await?;
                        let after = clock.now();
                        require_selected_actor_current(connection, current, after.get()).await?;
                        if image.is_none() || privacy_source_image(connection, &actor.company_id, &candidate_id).await? != image {
                            return Err(BusinessError::new(
                                FailureKind::Conflict, "TALENT_SOURCE_CHANGED",
                                "The Recruitment source changed before commit. Refresh before retrying.",
                            ).into());
                        }
                        let completed = purchase.complete(connection, &holding, &catalogue).await?;
                        if let Some(observation) = completed.observation {
                            log_purchase_observation(&observation);
                        }
                        Ok(TalentLifecycleHttpResponse { data, context: context(current) })
                    })
                },
            )
            .await
    }

    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        command: TalentLifecycleHttpCommand,
    ) -> Result<TalentLifecycleHttpResponse, Error> {
        if let TalentLifecycleHttpCommand::CandidatePrivacyChange {
            candidate_id, body, idempotency_key,
        } = command {
            return self.candidate_privacy_command(
                host, proof, selection, candidate_id, body, idempotency_key,
            ).await;
        }
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        let candidate_mode =
            if matches!(&command, TalentLifecycleHttpCommand::CandidateCreate { .. }) {
                privacy_package_mode()?
            } else {
                PackageEnforcementMode::Disabled
            };
        let application_mode = if matches!(
            &command,
            TalentLifecycleHttpCommand::ApplicationCreate { .. }
        ) {
            privacy_package_mode()?
        } else {
            PackageEnforcementMode::Disabled
        };
        let proposal_mode = if matches!(&command, TalentLifecycleHttpCommand::ProposalCreate { .. })
        {
            privacy_package_mode()?
        } else {
            PackageEnforcementMode::Disabled
        };
        let read_mode = if matches!(
            &command,
            TalentLifecycleHttpCommand::Workspace
                | TalentLifecycleHttpCommand::CandidatePrivacy { .. }
        ) {
            privacy_package_mode()?
        } else {
            PackageEnforcementMode::Disabled
        };
        let mutation = !matches!(
            command,
            TalentLifecycleHttpCommand::Workspace
                | TalentLifecycleHttpCommand::CandidatePrivacy { .. }
                | TalentLifecycleHttpCommand::HireHandoff { .. }
                | TalentLifecycleHttpCommand::HireHandoffQueue
        );
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if request.company_id != expected {
                        return Err(scope());
                    }
                    request.mutation = mutation;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: if mutation {
                        "records.write".into()
                    } else {
                        "records.read".into()
                    },
                    module: Some("talent".into()),
                    destination: "talent".into(),
                    api: true,
                },
                CandidatePrivacySources {
                    write: candidate_mode != PackageEnforcementMode::Disabled
                        || application_mode != PackageEnforcementMode::Disabled
                        || proposal_mode != PackageEnforcementMode::Disabled,
                    read: read_mode != PackageEnforcementMode::Disabled,
                },
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let actor = talent_actor(current)?;
                        let now = clock.now().get();
                        let data = match command {
                            TalentLifecycleHttpCommand::Workspace => {
                                let mode = privacy_package_mode()?;
                                let mut controls = None;
                                if mode != PackageEnforcementMode::Disabled {
                                    require_selected_actor_current(connection, current, now)
                                        .await?;
                                    let catalogue = current_package_catalogue()?;
                                    let mut purchases =
                                        TalentPurchaseAdapter::new(connection, &catalogue);
                                    require_talent_history(
                                        &mut purchases,
                                        actor.company_id.as_str(),
                                        &TalentCapability::ALL,
                                        package_to_talent_mode(mode),
                                        now,
                                    )
                                    .await?;
                                    controls = talent_purchase_controls(
                                        &mut purchases,
                                        actor.company_id.as_str(),
                                        package_to_talent_mode(mode),
                                        now,
                                    )
                                    .await?;
                                }
                                let mut repository = PgTalentWorkspace::new(connection);
                                let workspace =
                                    talent_workspace(&mut repository, &actor, now).await?;
                                talent_workspace_value(
                                    &workspace,
                                    current.has_permission("records.write"),
                                    controls.as_deref(),
                                )
                            }
                            TalentLifecycleHttpCommand::CandidateCreate {
                                body,
                                idempotency_key,
                            } => {
                                let input: CandidateRequest = parse(&body)?;
                                let key =
                                    erpx_platform_shared_server::public::CommandKey::new(idempotency_key)?;
                                let record_id = candidate_id(key.as_str());
                                let admitted = begin_create_purchase(
                                    connection,
                                    current,
                                    &actor,
                                    &holding,
                                    candidate_mode,
                                    now,
                                    key.as_str(),
                                    CREATE_CANDIDATE_OPERATION,
                                    &record_id,
                                    TalentCapability::Candidates,
                                    format!("talent-candidate:{}", key.as_str()),
                                )
                                .await?;
                                let date = today(connection).await?;
                                let mut repository = PgTalentCandidates::new(connection);
                                let data = create_candidate(
                                    &mut repository, &actor, &key, &input, &date, now,
                                )
                                .await?;
                                if let Some((purchase, catalogue)) = admitted {
                                    complete_create_purchase(
                                        connection,
                                        current,
                                        &*clock,
                                        &holding,
                                        purchase,
                                        &catalogue,
                                        &actor.company_id,
                                        &record_id,
                                        CANDIDATE_SOURCE_IMAGE_QUERY,
                                        "The candidate changed before commit. Refresh before retrying.",
                                    )
                                    .await?;
                                }
                                data
                            }
                            TalentLifecycleHttpCommand::CandidatePrivacy { candidate_id } => {
                                let mode = privacy_package_mode()?;
                                if mode == PackageEnforcementMode::Disabled {
                                    let mut repository = PgTalentCandidates::new(connection);
                                    candidate_privacy_workspace(
                                        &mut repository,
                                        &actor,
                                        &candidate_id,
                                        now,
                                    )
                                    .await?
                                } else {
                                    require_selected_actor_current(connection, current, now)
                                        .await?;
                                    let catalogue = current_package_catalogue()?;
                                    let shared = tokio::sync::Mutex::new(connection);
                                    let mut repository = PrivacyRepository {
                                        connection: &shared,
                                    };
                                    let mut purchases = PrivacyPurchases {
                                        connection: &shared,
                                        catalogue: &catalogue,
                                    };
                                    candidate_privacy_workspace_with_purchase(
                                        &mut repository,
                                        &mut purchases,
                                        &actor,
                                        &candidate_id,
                                        package_to_talent_mode(mode),
                                        false,
                                        now,
                                    )
                                    .await?
                                }
                            }
                            TalentLifecycleHttpCommand::CandidatePrivacyChange { .. } => unreachable!(),
                            TalentLifecycleHttpCommand::ApplicationCreate {
                                body,
                                idempotency_key,
                            } => {
                                let input: ApplicationRequest = parse(&body)?;
                                let key =
                                    erpx_platform_shared_server::public::CommandKey::new(idempotency_key)?;
                                let record_id = application_id(key.as_str());
                                let admitted = begin_create_purchase(
                                    connection,
                                    current,
                                    &actor,
                                    &holding,
                                    application_mode,
                                    now,
                                    key.as_str(),
                                    CREATE_APPLICATION_OPERATION,
                                    &record_id,
                                    TalentCapability::Applications,
                                    format!("talent-application:{}", key.as_str()),
                                )
                                .await?;
                                let date = today(connection).await?;
                                let mut repository = PgTalentApplications::new(connection);
                                let data = create_application(
                                    &mut repository,
                                    &actor,
                                    &key,
                                    &input,
                                    &date,
                                    now,
                                )
                                .await?;
                                if let Some((purchase, catalogue)) = admitted {
                                    complete_create_purchase(
                                        connection,
                                        current,
                                        &*clock,
                                        &holding,
                                        purchase,
                                        &catalogue,
                                        &actor.company_id,
                                        &record_id,
                                        APPLICATION_SOURCE_IMAGE_QUERY,
                                        "The application changed before commit. Refresh before retrying.",
                                    )
                                    .await?;
                                }
                                data
                            }
                            TalentLifecycleHttpCommand::ApplicationChange {
                                application_id,
                                body,
                                idempotency_key,
                            } => {
                                let input: ApplicationChange = parse(&body)?;
                                let key =
                                    erpx_platform_shared_server::public::CommandKey::new(idempotency_key)?;
                                let date = today(connection).await?;
                                let mut repository = PgTalentApplications::new(connection);
                                change_application(
                                    &mut repository,
                                    &actor,
                                    &key,
                                    &application_id,
                                    &input,
                                    &date,
                                    now,
                                )
                                .await?
                            }
                            TalentLifecycleHttpCommand::ProposalCreate {
                                body,
                                idempotency_key,
                            } => {
                                let input: ProposalRequest = parse(&body)?;
                                let key =
                                    erpx_platform_shared_server::public::CommandKey::new(idempotency_key)?;
                                let record_id = proposal_id(key.as_str());
                                let admitted = begin_create_purchase(
                                    connection,
                                    current,
                                    &actor,
                                    &holding,
                                    proposal_mode,
                                    now,
                                    key.as_str(),
                                    CREATE_PROPOSAL_OPERATION,
                                    &record_id,
                                    TalentCapability::Applications,
                                    format!("talent-proposal:{}", key.as_str()),
                                )
                                .await?;
                                let date = today(connection).await?;
                                let mut repository = PgTalentApplications::new(connection);
                                let data = create_proposal(&mut repository, &actor, &key, &input, &date, now)
                                    .await?;
                                if let Some((purchase, catalogue)) = admitted {
                                    complete_create_purchase(
                                        connection,
                                        current,
                                        &*clock,
                                        &holding,
                                        purchase,
                                        &catalogue,
                                        &actor.company_id,
                                        &record_id,
                                        PROPOSAL_SOURCE_IMAGE_QUERY,
                                        "The proposal changed before commit. Refresh before retrying.",
                                    )
                                    .await?;
                                }
                                data
                            }
                            TalentLifecycleHttpCommand::ProposalChange {
                                proposal_id,
                                body,
                                idempotency_key,
                            } => {
                                let input: ProposalChange = parse(&body)?;
                                let key =
                                    erpx_platform_shared_server::public::CommandKey::new(idempotency_key)?;
                                let date = today(connection).await?;
                                let mut repository = PgTalentApplications::new(connection);
                                change_proposal(
                                    &mut repository,
                                    &actor,
                                    &key,
                                    &proposal_id,
                                    &input,
                                    &date,
                                    now,
                                )
                                .await?
                            }
                            TalentLifecycleHttpCommand::OfferCreate {
                                body,
                                idempotency_key,
                            } => {
                                let input: OfferRequest = parse(&body)?;
                                let key =
                                    erpx_platform_shared_server::public::CommandKey::new(idempotency_key)?;
                                let date = today(connection).await?;
                                let mut repository = PgTalentOffers::new(connection);
                                create_offer(&mut repository, &actor, &key, &input, &date, now)
                                    .await?
                            }
                            TalentLifecycleHttpCommand::OfferChange {
                                offer_id,
                                body,
                                idempotency_key,
                            } => {
                                let input: OfferChange = parse(&body)?;
                                let key =
                                    erpx_platform_shared_server::public::CommandKey::new(idempotency_key)?;
                                let date = today(connection).await?;
                                let mut repository = PgTalentOffers::new(connection);
                                change_offer(
                                    &mut repository,
                                    &actor,
                                    &key,
                                    &offer_id,
                                    &input,
                                    &date,
                                    now,
                                )
                                .await?
                            }
                            TalentLifecycleHttpCommand::HireHandoff { handoff_id } => {
                                let mut repository = PgTalentOffers::new(connection);
                                hire_handoff_source(&mut repository, &actor, &handoff_id, now)
                                    .await?
                            }
                            TalentLifecycleHttpCommand::HireHandoffQueue => {
                                let mut repository = PgTalentOffers::new(connection);
                                hire_handoff_queue(&mut repository, &actor, now).await?
                            }
                        };
                        Ok(TalentLifecycleHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

pub struct TalentBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<TalentService<C>>,
}

impl<C: Clock + Send + Sync + 'static> TalentBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<TalentService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
        mutation: bool,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        let selection = if mutation {
            captured.resolve()?
        } else {
            captured.resolve_read(self.service.company().clone())?
        };
        Ok((inbound.into_proof(), selection))
    }
}

impl<C: Clock + Send + Sync + 'static> TalentLifecycleHttpBackend for TalentBackend<C> {
    fn execute<'a>(
        &'a self,
        request: TalentLifecycleHttpRequest<'a>,
    ) -> TalentLifecycleHttpFuture<'a, TalentLifecycleHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = if matches!(&request.command, TalentLifecycleHttpCommand::CandidatePrivacyChange { .. }) {
                let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
                if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                    return Err(not_found());
                }
                let (branch, department) = self.scopes.slugs(request.headers)?;
                let selected = CapturedHoldingMutation::capture(request.headers, branch, department).resolve()?;
                (inbound.into_proof(), selected)
            } else {
                let mutation = !matches!(
                    &request.command,
                    TalentLifecycleHttpCommand::Workspace
                        | TalentLifecycleHttpCommand::CandidatePrivacy { .. }
                        | TalentLifecycleHttpCommand::HireHandoff { .. }
                        | TalentLifecycleHttpCommand::HireHandoffQueue
                );
                self.context(request.headers, mutation)?
            };
            self.service
                .command(request.host, proof, selection, request.command)
                .await
                .map_err(business)
        })
    }
}
