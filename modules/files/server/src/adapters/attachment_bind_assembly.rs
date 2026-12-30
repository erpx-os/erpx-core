use crate::adapters::attachment_dispatcher::{AttachmentDispatcherPorts, PgDispatchContext};
use crate::application::attachment_bind_assembly::{
    AttachmentBindInput, AttachmentBindPlan, BindGuardStatement, BindPreparePlan,
    BindPrepareQuery, StageGuard,
    is_brand_publication_target, is_finance_version_target, unavailable,
};
use crate::application::attachment_dispatcher::AttachmentDispatchActor;
use crate::domain::attachment_features::{
    AttachmentEnvironment, require_attachment_uploads_not_frozen_binding, require_attachments_v2,
};
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

/// Assemble one record bind: write-surface gate → native-project /
/// support refusals → brand/component gate → dispatcher authorize
/// (`bind`) → binding freeze → version-guard staging → prepare
/// staging. `environment` is the retained feature lookup;
/// `catalogue`/`role_modules` feed actor assembly (see dispatcher).
#[allow(clippy::too_many_arguments)]
pub fn authorize_attachment_bind<'a, P, G>(
    c: &'a mut PgConnection,
    ports: &'a P,
    bind_ports: &'a G,
    actor: &'a AttachmentDispatchActor,
    input: &'a AttachmentBindInput,
    environment: AttachmentEnvironment<'_>,
    now: i64,
    catalogue: &'a [&'a str],
    role_modules: &'a [String],
) -> PgWorkFuture<'a, AttachmentBindPlan, BusinessError>
where
    P: AttachmentDispatcherPorts,
    G: AttachmentBindPorts,
{
    // Environment gates are evaluated synchronously, before the
    // boxed future is formed, so the non-Send environment closure
    // is never captured by the future; error precedence below is
    // unchanged.
    let write_gate_error = if !input.compatibility_adapter {
        require_attachments_v2(environment).err()
    } else if crate::domain::attachment_features::attachments_v2_read_only(environment) {
        Some(unavailable(
            FailureKind::Unavailable,
            "ATTACHMENTS_READ_ONLY",
            "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
        ))
    } else {
        None
    };
    let freeze_error = require_attachment_uploads_not_frozen_binding(environment).err();

    Box::pin(async move {
        // 1. Write-surface gate (retained requireAttachmentWrite).
        if let Some(error) = write_gate_error {
            return Err(error.into());
        }

        // 2. Native-owner refusals (retained requireGenericFileTarget +
        // support-ticket bind refusal).
        if input.target_type == "project" {
            return Err(unavailable(
                FailureKind::Unavailable,
                "NATIVE_PROJECT_FILES_REQUIRED",
                "Project files are served by the native project file service.",
            )
            .into());
        }
        if input.target_type == "support_ticket" {
            return Err(unavailable(
                FailureKind::Unavailable,
                "SUPPORT_FILES_NATIVE_REQUIRED",
                "Support evidence is bound by the native Support command.",
            )
            .into());
        }

        // 3. Brand/component gate (record binds only, brand publication
        // sources excepted).
        let brand_source = is_brand_publication_target(&input.target_type)
            && input.component_kind == "publication";
        if input.component_kind != "record" && !brand_source {
            return Err(BusinessError::invalid(
                "ACTION_EVIDENCE_DOMAIN_BIND_REQUIRED",
                "Action, line and event evidence must bind inside its domain command.",
            )
            .into());
        }

        // 4. Authorize through the dispatcher (bind operation).
        let scope = {
            let mut ctx = PgDispatchContext::new(ports, c);
            crate::application::attachment_dispatcher::authorize_attachment_target(
                &mut ctx,
                actor,
                &input.target_type,
                &input.purpose_key,
                &input.target_id,
                Operation::Bind,
                now,
                catalogue,
                role_modules,
            )
            .await?
        };

        // 5. Binding freeze — after authorization, before any guard
        // staging (retained prepare position).
        if let Some(error) = freeze_error {
            return Err(error.into());
        }

        let finance_version_target = !brand_source && is_finance_version_target(&input.target_type);

        // 6. Version-guard staging (skipped on the finance direct-bind
        // path, where the native finance binder owns freshness).
        let version_guard = if finance_version_target {
            None
        } else {
            let staged = bind_ports
                .stage_version_guard(
                    c,
                    &input.command_id,
                    StageGuard {
                        target_type: &input.target_type,
                        target_id: &input.target_id,
                        company_id: &actor.company_id,
                        expected_version: input.expected_target_version,
                        index: 0,
                    },
                )
                .await?;
            Some(staged.ok_or_else(|| {
                PgTransactionError::from(BusinessError::invalid(
                    "ATTACHMENT_TARGET_UNSUPPORTED",
                    "This file target has no atomic version guard.",
                ))
            })?)
        };

        // 7. Prepare staging (set-row checks + files-owned prepare
        // statements execute composition-side).
        let query = BindPrepareQuery {
            target_type: input.target_type.clone(),
            purpose_key: input.purpose_key.clone(),
            component_kind: input.component_kind.clone(),
            component_ref: input.component_ref.clone(),
            target_id: input.target_id.clone(),
            expected_target_version: input.expected_target_version,
            command_id: input.command_id.clone(),
            binding_id: input.binding_id.clone(),
            set_ids: input.set_ids.clone(),
            historical_leave: input.target_type == "leave_request",
            skip_version_guard: finance_version_target,
        };
        let prepared = bind_ports.stage_prepare(c, &query).await?;

        // 8. Record version step (skipped for brand sources, whose
        // publication step composition owns).
        let version_step = if brand_source {
            None
        } else {
            let staged = bind_ports
                .stage_version_step(
                    c,
                    &input.target_type,
                    &input.target_id,
                    input.expected_target_version,
                    now,
                )
                .await?;
            Some(staged.ok_or_else(|| {
                PgTransactionError::from(BusinessError::invalid(
                    "RECORD_ATTACHMENT_BIND_UNSUPPORTED",
                    "This record does not support standalone document binding.",
                ))
            })?)
        };

        Ok(AttachmentBindPlan {
            scope,
            brand_source,
            finance_version_target,
            version_guard,
            version_step,
            manifest: prepared.manifest,
            guard_statements: prepared.guard_statements,
            step_statements: prepared.step_statements,
        })
    })
}

/// Owner version-guard / version-step / prepare staging port.
/// Composition resolves the retained per-family guard chain
/// (specials first, then owner facts) and stages the files-owned
/// prepare statements; `None` from a guard lookup mirrors the
/// retained terminal refusals in the assembly. Fails loud until
/// bound ([`NoAttachmentBindPorts`]).
pub trait AttachmentBindPorts: Send + Sync {
    fn stage_version_guard<'a>(
        &'a self,
        c: &'a mut PgConnection,
        command_id: &'a str,
        call: StageGuard<'a>,
    ) -> PgWorkFuture<'a, Option<BindGuardStatement>, BusinessError>;

    fn stage_version_step<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PgWorkFuture<'a, Option<BindGuardStatement>, BusinessError>;

    fn stage_prepare<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a BindPrepareQuery,
    ) -> PgWorkFuture<'a, BindPreparePlan, BusinessError>;
}

/// Fail-loud bind ports for unbound compositions.
pub struct NoAttachmentBindPorts;

fn bind_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_BIND_PORT_UNAVAILABLE",
        "The attachment bind staging ports are unavailable.",
    )
}

impl AttachmentBindPorts for NoAttachmentBindPorts {
    fn stage_version_guard<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _command_id: &'a str,
        _call: StageGuard<'a>,
    ) -> PgWorkFuture<'a, Option<BindGuardStatement>, BusinessError> {
        Box::pin(async move { Err(bind_unavailable().into()) })
    }

    fn stage_version_step<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_type: &'a str,
        _target_id: &'a str,
        _expected_version: i64,
        _now: i64,
    ) -> PgWorkFuture<'a, Option<BindGuardStatement>, BusinessError> {
        Box::pin(async move { Err(bind_unavailable().into()) })
    }

    fn stage_prepare<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _query: &'a BindPrepareQuery,
    ) -> PgWorkFuture<'a, BindPreparePlan, BusinessError> {
        Box::pin(async move { Err(bind_unavailable().into()) })
    }
}
