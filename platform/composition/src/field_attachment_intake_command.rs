//! Source-ordered Workflow composition for native Field visit set intake.
use crate::field_attachment::{AttachmentContext, Proof, proof};
use crate::field_attachment_intake::FieldAttachmentIntakeAuthority;
use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_files_server::public::field_visit_intake::{
    FieldIntakeAvailability, FieldSetCreationPlan, FieldSetRequest, RecordedFieldSetKind,
    WrittenFieldSet, prepare_field_intake, prepare_field_set_creation, recorded_field_set,
};
use erpx_identity_access_server::public::{
    command_metadata::project_command_iam,
    effective_authority::{
        AuthorizedWorkContext, HoldingPreparedSource, TypedHoldingWorkSourcePreparation,
    },
    work_context::WorkScopeKind,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, IdentifierSource, RecordId,
};
use erpx_workflow_server::public::{
    commands::*,
    field_intake_command_evidence::{
        FieldIntakeCommandClock, FieldIntakeCommandGeneratedIds, PlannedFieldIntakeCommandEvidence,
        RetainedFieldIntakeCommandEvidence, plan_field_intake_command_evidence,
        verify_historical_field_intake_command,
    },
};
use sqlx::PgConnection;
use std::{future::Future, pin::Pin};
/// Trusted runtime probe, sampled only for a fresh command after replay checks.
pub trait FieldIntakeProviderReadiness: Send + Sync {
    fn probe(
        &self,
    ) -> Pin<Box<dyn Future<Output = Result<FieldIntakeProviderStatus, BusinessError>> + Send + '_>>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldIntakeProviderStatus {
    pub scanner_enabled: bool,
    pub scanner_ready: bool,
    pub preview_ready: bool,
}
type Error = PgTransactionError<BusinessError>;
fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SERVICE_ATTACHMENT_CHANGED",
        "The original Service visit or selected role changed before its evidence committed.",
    )
}
#[derive(Clone)]
pub struct FieldAttachmentIntakeCommandSources;
pub struct FieldIntakeFence(erpx_commercial_server::public::purchases::PurchaseWriteSourceLocks);
impl HoldingPreparedSource for FieldIntakeFence {
    fn require_current<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            self.0.require_current(c).await?;
            erpx_finance_server::public::field_service_workspace::require_service_workspace_customers_held(c).await?;
            erpx_support_server::public::field_service_workspace::require_service_workspace_tickets_held(c).await?;
            erpx_assets_server::public::field_service_workspace::require_service_workspace_assets_held(c).await?;
            erpx_people_payroll_server::public::field_service_workspace::require_service_workspace_people_held(c).await?;
            erpx_identity_access_server::public::field_service_workspace::require_service_workspace_authority_fenced_held(c).await?;
            erpx_field_service_server::public::file_source::require_field_file_sources_held(
                c,
                erpx_field_service_server::public::file_source::FieldFileSourceLockMode::Read,
            )
            .await?;
            erpx_files_server::public::field_visit_link::require_field_visit_link_sources_held(c)
                .await?;
            erpx_workflow_server::public::record_origin::require_record_origin_sources_held(c)
                .await?;
            Ok(())
        })
    }
}
impl TypedHoldingWorkSourcePreparation for FieldAttachmentIntakeCommandSources {
    type Token = FieldIntakeFence;
    fn prepare_typed<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, FieldIntakeFence, BusinessError> {
        Box::pin(async move {
            let mut commercial =
                erpx_commercial_server::public::purchases::lock_purchase_write_sources(c).await?;
            let c = commercial.connection();
            erpx_finance_server::public::field_service_workspace::lock_service_workspace_customers(
                c,
            )
            .await?;
            erpx_support_server::public::field_service_workspace::lock_service_workspace_tickets(c)
                .await?;
            erpx_assets_server::public::field_service_workspace::lock_service_workspace_assets(c)
                .await?;
            erpx_people_payroll_server::public::field_service_workspace::lock_service_workspace_people(c).await?;
            erpx_identity_access_server::public::field_service_workspace::lock_service_workspace_authority_fenced(c).await?;
            erpx_field_service_server::public::file_source::lock_field_file_sources(c).await?;
            erpx_files_server::public::field_visit_link::lock_field_visit_link_sources(c).await?;
            erpx_workflow_server::public::record_origin::lock_record_origin_sources(c).await?;
            Ok(FieldIntakeFence(commercial.bind().await?))
        })
    }
}

fn command_actor(current: &AuthorizedWorkContext, now: i64) -> Result<CommandActor, BusinessError> {
    current.require_permission("records.read")?;
    if now >= current.expires_at() {
        return Err(changed());
    }
    let s = current.selection();
    let w = s.workspace();
    let a = s.assignment();
    Ok(CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: a.id.clone(),
        role: a.role.clone(),
        company_id: w.company_id.clone(),
        branch_id: w
            .branch_id
            .as_ref()
            .map(|v| CommandField::Value(v.as_str().into()))
            .unwrap_or(CommandField::Null),
        department_id: w
            .department_id
            .as_ref()
            .map(|v| CommandField::Value(v.as_str().into()))
            .unwrap_or(CommandField::Null),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: s.revision(),
            assignment_version: a.version,
        }),
        iam: CommandField::Value(CommandJson::from_serializable(&project_command_iam(
            current,
        )?)?),
        assignment_scope_kind: match a.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: a.scope_node_id.as_ref().map(|v| v.as_str().into()),
    })
}

struct Authority<'a, C> {
    ctx: &'a AttachmentContext<'a, C>,
    fence: &'a FieldIntakeFence,
    request: &'a WorkflowRequest,
    proof: Option<Proof>,
    replay: bool,
}
impl<C: Clock + Sync> PgCommandAuthority for Authority<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        self.fence.require_current(c).await
    }
    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        r: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if r.key != self.request.key
            || r.record_id != self.request.record_id
            || r.operation != self.request.operation
            || r.input.as_str() != self.request.input.as_str()
        {
            return Err(changed().into());
        }
        Ok(command_actor(self.ctx.actor, self.ctx.clock.now().get())?)
    }
    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        a: &CommandActor,
        _: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        if command_actor(self.ctx.actor, self.ctx.clock.now().get())? != *a {
            return Err(changed().into());
        }
        let replay = disposition == CommandDisposition::Replay;
        if !replay {
            self.ctx.actor.require_permission("records.write")?;
        }
        if self.proof.is_none() || self.replay != replay {
            self.proof = Some(proof(c, self.ctx, &self.request.record_id, !replay).await?);
            self.replay = replay;
        }
        self.proof
            .as_ref()
            .ok_or_else(changed)?
            .current(
                c,
                self.ctx.actor,
                self.ctx.holding,
                self.ctx.company,
                self.ctx.catalogue,
                self.ctx.clock,
            )
            .await
    }
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResultMetadata {
    set_id: String,
    expected_target_version: i64,
    policy_version: i64,
}
fn replay_matches(outcome: &ResultMetadata, data: &serde_json::Value) -> bool {
    data["id"].as_str() == Some(outcome.set_id.as_str())
        && data["expectedTargetVersion"].as_i64() == Some(outcome.expected_target_version)
        && data["policyVersion"].as_i64() == Some(outcome.policy_version)
}
async fn replayed_response<C: Clock + Sync>(
    c: &mut PgConnection,
    actor: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    clock: &C,
    request: &WorkflowRequest,
    ordered: &SourceOrderedWorkflowRequest,
    input: &FieldSetRequest,
    key: &str,
    availability: &FieldIntakeAvailability,
    outcome: &CommandOutcome,
) -> Result<FieldSetCommandResponse, Error> {
    let metadata: ResultMetadata =
        serde_json::from_str(outcome.result.as_str()).map_err(|_| changed())?;
    let lookup = FieldAttachmentIntakeAuthority::new(actor, holding, company, catalogue, clock);
    let read = prepare_field_intake(c, &lookup, actor, &input.target_id, false, clock.now().get())
        .await?;
    let recorded = recorded_field_set(c, &read, input, key, availability, clock.now().get())
        .await?
        .filter(|r| r.kind == RecordedFieldSetKind::Native)
        .ok_or_else(changed)?;
    if !replay_matches(&metadata, &recorded.data) {
        return Err(changed().into());
    }
    let recorded_metadata = ResultMetadata {
        set_id: recorded.data["id"].as_str().ok_or_else(changed)?.into(),
        expected_target_version: recorded.data["expectedTargetVersion"]
            .as_i64()
            .ok_or_else(changed)?,
        policy_version: recorded.data["policyVersion"]
            .as_i64()
            .ok_or_else(changed)?,
    };
    let historical_scope = CommandEventScope {
        company_id: company.clone(),
        branch_id: recorded
            .branch_id
            .clone()
            .map(CommandField::Value)
            .unwrap_or(CommandField::Null),
        department_id: recorded
            .department_id
            .clone()
            .map(CommandField::Value)
            .unwrap_or(CommandField::Null),
    };
    let output = WorkflowOutput {
        version: recorded_metadata.expected_target_version,
        result: CommandJson::from_serializable(&recorded_metadata)?,
        event_scope: Some(historical_scope),
    };
    let current_actor = command_actor(actor, clock.now().get())?;
    verify_historical_field_intake_command(
        c,
        &current_actor,
        request,
        ordered,
        &output,
        recorded.anchor.as_ref().ok_or_else(changed)?,
    )
    .await?;
    read.require_current(c, clock.now().get()).await?;
    let current = recorded_field_set(c, &read, input, key, availability, clock.now().get())
        .await?
        .ok_or_else(changed)?;
    if current.kind != RecordedFieldSetKind::Native
        || current.data != recorded.data
        || current.anchor != recorded.anchor
        || current.branch_id != recorded.branch_id
        || current.department_id != recorded.department_id
    {
        return Err(changed().into());
    }
    Ok(FieldSetCommandResponse {
        data: current.data,
        replayed: true,
    })
}
struct Effects<'a, C> {
    ctx: &'a AttachmentContext<'a, C>,
    fence: &'a FieldIntakeFence,
    input: &'a FieldSetRequest,
    key: &'a str,
    availability: FieldIntakeAvailability,
    readiness: Option<&'a dyn FieldIntakeProviderReadiness>,
    source: &'a SourceOrderedWorkflowRequest,
    clock: FieldIntakeCommandClock,
    ids: &'a FieldIntakeCommandGeneratedIds,
    plan: Option<FieldSetCreationPlan>,
    proof: Option<Proof>,
    written: Option<WrittenFieldSet>,
    evidence: Option<PlannedFieldIntakeCommandEvidence>,
    retained: Option<RetainedFieldIntakeCommandEvidence>,
}
impl<C: Clock + Sync> PgOwnerCommandEffects for Effects<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        self.fence.require_current(c).await
    }
    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        r: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let authority = FieldAttachmentIntakeAuthority::new(
            self.ctx.actor,
            self.ctx.holding,
            self.ctx.company,
            self.ctx.catalogue,
            self.ctx.clock,
        );
        let now = self.ctx.clock.now().get();
        let read = prepare_field_intake(
            c,
            &authority,
            self.ctx.actor,
            &self.input.target_id,
            false,
            now,
        )
        .await?;
        let write = prepare_field_intake(
            c,
            &authority,
            self.ctx.actor,
            &self.input.target_id,
            true,
            now,
        )
        .await?;
        if write.scope().version != self.input.expected_target_version {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_TARGET_CHANGED",
                "The record changed. Refresh before adding files.",
            )
            .into());
        }
        erpx_files_server::public::field_visit_intake::validate_component_ref(
            erpx_files_server::public::field_visit_intake::component_ref(
                self.input.component_ref.as_deref(),
            ),
        )?;
        if let Some(readiness) = self.readiness {
            let status = readiness.probe().await.map_err(|_| BusinessError::new(
                FailureKind::Unavailable,
                "ATTACHMENT_SCANNER_UNAVAILABLE",
                "File intake is unavailable until the malware scanner and current signatures are ready.",
            ))?;
            self.availability.scanner_ready = status.scanner_enabled && status.scanner_ready;
            self.availability.preview_ready = status.preview_ready;
        }
        let plan = prepare_field_set_creation(
            c,
            &read,
            Some(&write),
            self.input,
            self.key,
            &self.availability,
            now,
        )
        .await?;
        if plan.disposition()
            == erpx_files_server::public::field_visit_intake::FieldSetDisposition::Replay
        {
            return Err(changed().into());
        }
        let source = proof(c, self.ctx, &self.input.target_id, true).await?;
        let result = ResultMetadata {
            set_id: plan.set_id().into(),
            expected_target_version: plan.expected_target_version(),
            policy_version: plan.policy_version(),
        };
        let scope = CommandEventScope {
            company_id: self.ctx.company.clone(),
            branch_id: read
                .scope()
                .branch_id
                .clone()
                .map(CommandField::Value)
                .unwrap_or(CommandField::Null),
            department_id: read
                .scope()
                .department_id
                .clone()
                .map(CommandField::Value)
                .unwrap_or(CommandField::Null),
        };
        let output = WorkflowOutput {
            version: result.expected_target_version,
            result: CommandJson::from_serializable(&result)?,
            event_scope: Some(scope),
        };
        self.evidence = Some(
            plan_field_intake_command_evidence(
                c,
                actor,
                r,
                self.source,
                &output,
                self.clock,
                self.ids,
            )
            .await?,
        );
        self.plan = Some(plan);
        self.proof = Some(source);
        Ok(output)
    }
    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let source = self.proof.as_ref().ok_or_else(changed)?;
        source
            .current(
                c,
                self.ctx.actor,
                self.ctx.holding,
                self.ctx.company,
                self.ctx.catalogue,
                self.ctx.clock,
            )
            .await?;
        let authority = FieldAttachmentIntakeAuthority::new(
            self.ctx.actor,
            self.ctx.holding,
            self.ctx.company,
            self.ctx.catalogue,
            self.ctx.clock,
        );
        let now = self.ctx.clock.now().get();
        let read = prepare_field_intake(
            c,
            &authority,
            self.ctx.actor,
            &self.input.target_id,
            false,
            now,
        )
        .await?;
        let write = prepare_field_intake(
            c,
            &authority,
            self.ctx.actor,
            &self.input.target_id,
            true,
            now,
        )
        .await?;
        let written = self
            .plan
            .as_ref()
            .ok_or_else(changed)?
            .apply_native(
                c,
                &read,
                Some(&write),
                now,
                self.evidence.as_ref().ok_or_else(changed)?,
            )
            .await?;
        source
            .current(
                c,
                self.ctx.actor,
                self.ctx.holding,
                self.ctx.company,
                self.ctx.catalogue,
                self.ctx.clock,
            )
            .await?;
        self.written = Some(written);
        Ok(())
    }
    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *c)
            .await?;
        self.proof
            .as_ref()
            .ok_or_else(changed)?
            .current(
                c,
                self.ctx.actor,
                self.ctx.holding,
                self.ctx.company,
                self.ctx.catalogue,
                self.ctx.clock,
            )
            .await?;
        self.written
            .as_ref()
            .ok_or_else(changed)?
            .require_current(c)
            .await?;
        self.retained = Some(
            self.evidence
                .as_ref()
                .ok_or_else(changed)?
                .retain(c, self.ids)
                .await?,
        );
        Ok(())
    }
}
struct Ids;
impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandInput<'a> {
    wire_key: &'a str,
    target_type: &'a str,
    target_id: &'a str,
    component_kind: &'a str,
    component_ref: Option<&'a str>,
    purpose_key: &'a str,
    expected_target_version: i64,
}
#[derive(serde::Serialize)]
pub struct FieldSetCommandResponse {
    pub data: serde_json::Value,
    pub replayed: bool,
}

/// Execute a native Files set command or return exact legacy/native history.
/// Authorization, Files origin and Workflow evidence remain in the caller's serializable unit.
pub struct FieldAttachmentIntakeCommand<'a, C> {
    pub actor: &'a AuthorizedWorkContext,
    pub fence: &'a FieldIntakeFence,
    pub holding: &'a HoldingId,
    pub company: &'a CompanyId,
    pub catalogue: &'a CommercialCatalogue,
    pub clock: &'a C,
    pub input: &'a FieldSetRequest,
    pub key: &'a str,
    pub availability: &'a FieldIntakeAvailability,
}
pub async fn execute_field_attachment_intake<C: Clock + Sync>(
    c: &mut PgConnection,
    command: FieldAttachmentIntakeCommand<'_, C>,
) -> Result<FieldSetCommandResponse, Error> {
    execute_inner(c, command, None).await
}
pub async fn execute_field_attachment_intake_with_live_readiness<C: Clock + Sync>(
    c: &mut PgConnection,
    command: FieldAttachmentIntakeCommand<'_, C>,
    readiness: &dyn FieldIntakeProviderReadiness,
) -> Result<FieldSetCommandResponse, Error> {
    execute_inner(c, command, Some(readiness)).await
}
async fn execute_inner<C: Clock + Sync>(
    c: &mut PgConnection,
    command: FieldAttachmentIntakeCommand<'_, C>,
    readiness: Option<&dyn FieldIntakeProviderReadiness>,
) -> Result<FieldSetCommandResponse, Error> {
    let FieldAttachmentIntakeCommand {
        actor,
        fence,
        holding,
        company,
        catalogue,
        clock,
        input,
        key,
        availability,
    } = command;
    validate_key(key)?;
    fence.require_current(c).await?;
    let ctx = AttachmentContext {
        actor,
        holding,
        company,
        catalogue,
        clock,
    };
    let input_json = CommandJson::from_serializable(&CommandInput {
        wire_key: key,
        target_type: &input.target_type,
        target_id: &input.target_id,
        component_kind: &input.component_kind,
        component_ref: erpx_files_server::public::field_visit_intake::component_ref(
            input.component_ref.as_deref(),
        ),
        purpose_key: &input.purpose_key,
        expected_target_version: input.expected_target_version,
    })?;
    let identity = WorkflowRecordIdentity::from_utf16(input.target_id.encode_utf16().collect());
    let ledger_key = erpx_files_server::public::field_visit_intake::field_set_command_id(
        company.as_str(),
        actor.user_id().as_str(),
        key,
    );
    let request = WorkflowRequest {
        key: ledger_key.clone(),
        operation: "attachment.set.create".into(),
        record_id: identity.physical_text().into(),
        input: input_json.clone(),
    };
    let ordered = SourceOrderedWorkflowRequest {
        key: ledger_key,
        operation: request.operation.clone(),
        record_id: identity,
        input: input_json,
    };
    let lookup = FieldAttachmentIntakeAuthority::new(actor, holding, company, catalogue, clock);
    let read = prepare_field_intake(
        c,
        &lookup,
        actor,
        &input.target_id,
        false,
        clock.now().get(),
    )
    .await?;
    let recorded =
        recorded_field_set(c, &read, input, key, availability, clock.now().get()).await?;
    let fixed = FieldIntakeCommandClock::sample(clock)?;
    let mut ids = Ids;
    let generated = FieldIntakeCommandGeneratedIds::reserve(&mut ids);
    let mut wrapped = generated.wrap(&mut ids);
    let mut authority = Authority {
        ctx: &ctx,
        fence,
        request: &request,
        proof: None,
        replay: false,
    };
    let mut effects = Effects {
        ctx: &ctx,
        fence,
        input,
        key,
        availability: availability.clone(),
        readiness,
        source: &ordered,
        clock: fixed,
        ids: &generated,
        plan: None,
        proof: None,
        written: None,
        evidence: None,
        retained: None,
    };
    if let Some(recorded) = recorded
        .as_ref()
        .filter(|r| r.kind == RecordedFieldSetKind::Native)
    {
        let metadata = ResultMetadata {
            set_id: recorded.data["id"].as_str().ok_or_else(changed)?.into(),
            expected_target_version: recorded.data["expectedTargetVersion"]
                .as_i64()
                .ok_or_else(changed)?,
            policy_version: recorded.data["policyVersion"]
                .as_i64()
                .ok_or_else(changed)?,
        };
        let historical_scope = CommandEventScope {
            company_id: company.clone(),
            branch_id: recorded
                .branch_id
                .clone()
                .map(CommandField::Value)
                .unwrap_or(CommandField::Null),
            department_id: recorded
                .department_id
                .clone()
                .map(CommandField::Value)
                .unwrap_or(CommandField::Null),
        };
        let output = WorkflowOutput {
            version: metadata.expected_target_version,
            result: CommandJson::from_serializable(&metadata)?,
            event_scope: Some(historical_scope),
        };
        let current_actor = command_actor(actor, clock.now().get())?;
        verify_historical_field_intake_command(
            c,
            &current_actor,
            &request,
            &ordered,
            &output,
            recorded.anchor.as_ref().ok_or_else(changed)?,
        )
        .await?;
        read.require_current(c, clock.now().get()).await?;
        let current = recorded_field_set(c, &read, input, key, availability, clock.now().get())
            .await?
            .ok_or_else(changed)?;
        if current.kind != RecordedFieldSetKind::Native
            || current.data != recorded.data
            || current.anchor != recorded.anchor
            || current.branch_id != recorded.branch_id
            || current.department_id != recorded.department_id
        {
            return Err(changed().into());
        }
        return Ok(FieldSetCommandResponse {
            data: current.data,
            replayed: true,
        });
    }
    let replay = PgCommandLedger::new(company.clone(), c, &mut authority, &fixed, &mut wrapped)
        .replay_source_ordered(&ordered, &mut effects)
        .await?;
    if let Some(outcome) = &replay {
        return replayed_response(
            c, actor, holding, company, catalogue, clock, &request, &ordered, input, key,
            availability, outcome,
        )
        .await;
    }
    if let Some(recorded) = recorded {
        if recorded.kind != RecordedFieldSetKind::Legacy {
            return Err(changed().into());
        }
        read.require_current(c, clock.now().get()).await?;
        return Ok(FieldSetCommandResponse {
            data: recorded.data,
            replayed: true,
        });
    }
    let outcome = PgCommandLedger::new(company.clone(), c, &mut authority, &fixed, &mut wrapped)
        .execute_source_ordered(&ordered, &mut effects)
        .await?;
    if outcome.replayed {
        return replayed_response(
            c, actor, holding, company, catalogue, clock, &request, &ordered, input, key,
            availability, &outcome,
        )
        .await;
    }
    effects
        .proof
        .as_ref()
        .ok_or_else(changed)?
        .current(c, actor, holding, company, catalogue, clock)
        .await?;
    effects
        .written
        .as_ref()
        .ok_or_else(changed)?
        .require_current(c)
        .await?;
    effects
        .retained
        .as_ref()
        .ok_or_else(changed)?
        .require_current(c)
        .await?;
    read.require_current(c, clock.now().get()).await?;
    Ok(FieldSetCommandResponse {
        data: effects.written.as_ref().ok_or_else(changed)?.data().clone(),
        replayed: false,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn metadata() -> ResultMetadata {
        ResultMetadata {
            set_id: "set-1".into(),
            expected_target_version: 3,
            policy_version: 1,
        }
    }
    #[test]
    fn replay_matches_exact_receipt_and_set_data() {
        let data = serde_json::json!({"id":"set-1","expectedTargetVersion":3,"policyVersion":1});
        assert!(replay_matches(&metadata(), &data));
    }
    #[test]
    fn replay_rejects_other_or_incomplete_set_data() {
        let outcome = metadata();
        assert!(!replay_matches(
            &outcome,
            &serde_json::json!({"id":"set-2","expectedTargetVersion":3,"policyVersion":1})
        ));
        assert!(!replay_matches(
            &outcome,
            &serde_json::json!({"id":"set-1","expectedTargetVersion":4,"policyVersion":1})
        ));
        assert!(!replay_matches(
            &outcome,
            &serde_json::json!({"id":"set-1","expectedTargetVersion":3})
        ));
        assert!(!replay_matches(&outcome, &serde_json::json!({})));
    }
}
