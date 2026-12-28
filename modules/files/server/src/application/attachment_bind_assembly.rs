//! Files-side bind-path assembly: retained `bindRecordAttachmentSet`
//! dispatcher.
//!
//! Retained order (TypeScript `application/attachments/service.ts`):
//! write-surface gate → project/support native refusals →
//! brand/component gate → authorize (`bind`) → **binding freeze**
//! → per-set prepare (set checks, re-authorize, owner version
//! guard staging) → record version step → prepare steps; finance
//! version targets skip the generic version guard and bind through
//! the native finance binder instead.
//!
//! This assembly collapses the retained double-authorize (outer
//! bind authorize + inner prepare authorize) into the single
//! dispatcher call — error precedence is preserved (authorization
//! refusals still precede the freeze; the freeze still precedes
//! version-guard staging). Set-row checks (target/context/state/
//! stale/links/scan/required/attestation) and every write effect
//! stay composition/owner execution behind the prepare port; this
//! module stages and orders, it never writes.
use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, AttachmentDispatcherPorts, DispatchedAttachmentScope,
    authorize_attachment_target,
};
use crate::domain::attachment_features::{
    AttachmentEnvironment, require_attachment_uploads_not_frozen_binding, require_attachments_v2,
};
use crate::domain::finance_operations_policy::target_kind as finance_target_kind;
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

/// One staged guard/step statement supplied by composition
/// (owner-family version guard or record version step). The SQL
/// text and binds are composition-owned; files executes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindGuardStatement {
    pub label: String,
    pub sql: String,
}

/// One prepared manifest row (retained `PreparedAttachmentBinding`
/// manifest item).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindManifestItem {
    pub link_id: String,
    pub source_id: String,
    pub purpose_key: String,
    pub checksum_sha256: String,
    pub media_type: String,
    pub bytes: i64,
}

/// The bind input the assembly carries into prepare staging
/// (retained `prepareAttachmentBinding` input for one set; the
/// caller resolves the compatibility-adapter marking ahead).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentBindInput {
    pub target_type: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub target_id: String,
    pub expected_target_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub set_ids: Vec<String>,
    pub compatibility_adapter: bool,
}

/// The prepare port's staged output: manifest plus the
/// files-owned prepare guard/step statements in retained order
/// (version guard staged by this assembly is spliced by
/// composition at its retained position: after authorization,
/// before link guards).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindPreparePlan {
    pub manifest: Vec<BindManifestItem>,
    pub guard_statements: Vec<String>,
    pub step_statements: Vec<String>,
}

/// The query the prepare port receives (retained prepare inputs
/// plus the already-authorized scope facts it must not re-derive).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindPrepareQuery {
    pub target_type: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub target_id: String,
    pub expected_target_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub set_ids: Vec<String>,
    pub historical_leave: bool,
    pub skip_version_guard: bool,
}

pub struct StageGuard<'a> {
    pub target_type: &'a str,
    pub target_id: &'a str,
    pub company_id: &'a str,
    pub expected_version: i64,
    pub index: usize,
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

/// Brand publication targets (retained `brandPublicationTargets`).
pub fn is_brand_publication_target(target_type: &str) -> bool {
    matches!(
        target_type,
        "holding_brand"
            | "branch_brand"
            | "company_storefront_brand"
            | "pms_property"
            | "pms_room_type"
    )
}

/// Finance version targets (retained
/// `isFinanceAttachmentVersionTarget`): finance-operations policy
/// targets plus `invoice_payment` / `supplier_bill`.
pub fn is_finance_version_target(target_type: &str) -> bool {
    finance_target_kind(target_type).is_some()
        || matches!(target_type, "invoice_payment" | "supplier_bill")
}

fn unavailable(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

/// The assembled bind plan composition executes: authorized scope,
/// staged version guard (absent only on the finance direct-bind
/// path), record version step (absent for brand sources), and the
/// prepare staging output. Effect execution order retained:
/// prepare guards (with the version guard spliced after
/// authorization), then the version step, then prepare steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentBindPlan {
    pub scope: DispatchedAttachmentScope,
    pub brand_source: bool,
    pub finance_version_target: bool,
    pub version_guard: Option<BindGuardStatement>,
    pub version_step: Option<BindGuardStatement>,
    pub manifest: Vec<BindManifestItem>,
    pub guard_statements: Vec<String>,
    pub step_statements: Vec<String>,
}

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
        let scope = authorize_attachment_target(
            c,
            ports,
            actor,
            &input.target_type,
            &input.purpose_key,
            &input.target_id,
            Operation::Bind,
            now,
            catalogue,
            role_modules,
        )
        .await?;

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

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    impl crate::application::portal_collaboration_policy::ReadableSocialPostPort for StubBind {
        fn readable_post<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::portal_collaboration_policy::PortalCollaborationActor,
            _post_id: &'a str,
            _now: i64,
        ) -> PgWorkFuture<
            'a,
            crate::domain::portal_collaboration_policy::SocialPostFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("ReadableSocialPostPort") })
        }
    }

    impl crate::application::portal_collaboration_policy::SupportIncidentFactsPort for StubBind {
        fn support_incident<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::portal_collaboration_policy::PortalCollaborationActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            crate::domain::portal_collaboration_policy::SupportIncidentFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("SupportIncidentFactsPort") })
        }
    }

    impl crate::application::sensitive_policy::PeoplePayrollSensitiveFactsPort for StubBind {
        fn read_employee_person<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::EmployeePersonFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_lifecycle_case<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::LifecycleCaseFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_clearance_task<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::ClearanceTaskFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_payroll_run<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<'a, Option<crate::domain::sensitive_policy::PayrollRunFacts>, BusinessError>
        {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_payroll_advance<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::PayrollAdvanceFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_final_pay<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::ClearanceTaskFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
        fn read_benefit_plan<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::BenefitPlanFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeoplePayrollSensitiveFactsPort") })
        }
    }

    impl crate::application::sensitive_policy::TalentSensitiveFactsPort for StubBind {
        fn read_talent_candidate<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::TalentCandidateFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("TalentSensitiveFactsPort") })
        }
        fn read_talent_offer<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::TalentOfferFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("TalentSensitiveFactsPort") })
        }
    }

    impl crate::application::sensitive_policy::LearningSensitiveFactsPort for StubBind {
        fn read_learning_course<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::LearningCourseFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("LearningSensitiveFactsPort") })
        }
        fn read_learning_assignment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::LearningAssignmentFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("LearningSensitiveFactsPort") })
        }
    }

    impl crate::application::sensitive_policy::BenefitsSensitiveFactsPort for StubBind {
        fn read_benefit_dependent<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::BenefitDependentFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("BenefitsSensitiveFactsPort") })
        }
        fn read_benefit_election<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::sensitive_policy::SensitiveOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::sensitive_policy::BenefitElectionFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("BenefitsSensitiveFactsPort") })
        }
    }

    impl crate::application::sensitive_policy::EvaluationSensitiveFactsPort for StubBind {
        fn evaluation_authority<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _permission: &'a str,
        ) -> PgWorkFuture<'a, crate::domain::sensitive_policy::SensitiveActor, BusinessError>
        {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
        fn evaluation_assessment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            crate::domain::sensitive_policy::EvaluationAssessmentFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
        fn evaluation_definition<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::sensitive_policy::SensitiveActor,
            _definition_id: &'a str,
            _kind: &'a str,
        ) -> PgWorkFuture<
            'a,
            crate::domain::sensitive_policy::EvaluationDefinitionFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("EvaluationSensitiveFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::FinanceOwnerFactsPort for StubBind {
        fn read_finance_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("FinanceOwnerFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::PosOwnerFactsPort for StubBind {
        fn read_pos_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PosOwnerFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::PmsOwnerFactsPort for StubBind {
        fn read_pms_kind_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PmsOwnerFactsPort") })
        }
        fn read_pms_property_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PmsOwnerFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::OvertimeFactsPort for StubBind {
        fn overtime<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::finance_operations_policy::FinanceOperationsActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<'a, crate::domain::finance_operations_policy::OvertimeFacts, BusinessError>
        {
            Box::pin(async move { self.err("OvertimeFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::TimeEntryOwnerFactsPort for StubBind {
        fn read_time_entry_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("TimeEntryOwnerFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::OrganizationOwnerFactsPort for StubBind {
        fn read_organization_node<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("OrganizationOwnerFactsPort") })
        }
        fn read_organization_change<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("OrganizationOwnerFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::IamEvidenceOwnerFactsPort for StubBind {
        fn read_iam_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("IamEvidenceOwnerFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::CompanyReleaseOwnerFactsPort for StubBind {
        fn read_company_release_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CompanyReleaseOwnerFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::PeopleProvisionOwnerFactsPort for StubBind {
        fn read_people_provision_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PeopleProvisionOwnerFactsPort") })
        }
    }

    impl crate::application::finance_operations_policy::CompanyProvisioningOwnerFactsPort for StubBind {
        fn read_company_provisioning_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::finance_operations_policy::FinanceOperationsOwnerQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::finance_operations_policy::FinanceOperationsOwnerFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CompanyProvisioningOwnerFactsPort") })
        }
    }

    impl crate::application::remaining_operational_policy::InventoryTransferFactsPort for StubBind {
        fn read_inventory_transfer<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::InventoryTransferFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("InventoryTransferFactsPort") })
        }
    }

    impl crate::application::remaining_operational_policy::ModuleScopedFactsPort for StubBind {
        fn read_module_scoped<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_type: &'a str,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("ModuleScopedFactsPort") })
        }
    }

    impl crate::application::remaining_operational_policy::CommerceOrderFactsPort for StubBind {
        fn read_purchase_order<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::PurchaseOrderFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CommerceOrderFactsPort") })
        }
        fn read_signed_quote_order<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CommerceOrderFactsPort") })
        }
    }

    impl crate::application::remaining_operational_policy::SupplierBillMatchFactsPort for StubBind {
        fn read_supplier_bill_match<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("SupplierBillMatchFactsPort") })
        }
    }

    impl crate::application::remaining_operational_policy::InventoryQualitySpecFactsPort for StubBind {
        fn read_inventory_quality_spec<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("InventoryQualitySpecFactsPort") })
        }
    }

    impl crate::application::remaining_operational_policy::EcommerceListingFactsPort for StubBind {
        fn read_ecommerce_listing<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("EcommerceListingFactsPort") })
        }
    }

    impl crate::application::remaining_operational_policy::MarketingAssetFactsPort for StubBind {
        fn read_marketing_asset<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::MarketingAssetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("MarketingAssetFactsPort") })
        }
    }

    impl crate::application::remaining_operational_policy::ManufacturingSpecFactsPort for StubBind {
        fn read_manufacturing_spec<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::remaining_operational_policy::OperationalTargetFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("ManufacturingSpecFactsPort") })
        }
    }

    impl crate::application::messaging_room_policy::MessagingRoomFactsPort for StubBind {
        fn read_messaging_room<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::messaging_room_policy::MessagingRoomQuery,
        ) -> PgWorkFuture<'a, crate::domain::messaging_room_policy::MessagingRoomFacts, BusinessError>
        {
            Box::pin(async move { self.err("MessagingRoomFactsPort") })
        }
    }

    impl crate::application::legal_item_policy::LegalItemFactsPort for StubBind {
        fn read_legal_item<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::legal_item_policy::LegalItemQuery,
        ) -> PgWorkFuture<'a, crate::domain::legal_item_policy::LegalItemFacts, BusinessError>
        {
            Box::pin(async move { self.err("LegalItemFactsPort") })
        }
    }

    impl crate::application::leave_request_policy::LeaveRequestFactsPort for StubBind {
        fn read_leave_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::leave_request_policy::LeaveRequestQuery,
        ) -> PgWorkFuture<'a, crate::domain::leave_request_policy::LeaveRequestFacts, BusinessError>
        {
            Box::pin(async move { self.err("LeaveRequestFactsPort") })
        }
    }

    impl crate::application::pos_product_image_policy::PosProductImageFactsPort for StubBind {
        fn read_pos_product<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::pos_product_image_policy::PosProductImageQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::pos_product_image_policy::PosProductImageFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PosProductImageFactsPort") })
        }
    }

    impl crate::application::commerce_order_delivery_policy::CommerceOrderDeliveryFactsPort
        for StubBind
    {
        fn read_sales_delivery<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::commerce_order_delivery_policy::CommerceOrderDeliveryFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CommerceOrderDeliveryFactsPort") })
        }
    }

    impl crate::application::purchase_receipt_policy::PurchaseReceiptFactsPort for StubBind {
        fn read_purchase_receipt<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::purchase_receipt_policy::PurchaseReceiptFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PurchaseReceiptFactsPort") })
        }
    }

    impl crate::application::commerce_fulfillment_policy::CommerceFulfillmentFactsPort for StubBind {
        fn read_fulfillment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::commerce_fulfillment_policy::CommerceFulfillmentFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("CommerceFulfillmentFactsPort") })
        }
    }

    impl crate::application::purchase_order_receipt_policy::PurchaseOrderReceiptFactsPort for StubBind {
        fn read_purchase_order<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::purchase_order_receipt_policy::PurchaseOrderReceiptFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PurchaseOrderReceiptFactsPort") })
        }
    }

    impl crate::application::inventory_transit_policy::InventoryTransitFactsPort for StubBind {
        fn read_inventory_transit<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::inventory_transit_policy::InventoryTransitFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("InventoryTransitFactsPort") })
        }
    }

    impl crate::application::product_policy::ProductFactsPort for StubBind {
        fn read_product<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, Option<crate::domain::product_policy::ProductFacts>, BusinessError>
        {
            Box::pin(async move { self.err("ProductFactsPort") })
        }
    }

    impl crate::application::project_policy::ProjectFactsPort for StubBind {
        fn read_project<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
            _user_id: &'a str,
        ) -> PgWorkFuture<'a, Option<crate::domain::project_policy::ProjectFacts>, BusinessError>
        {
            Box::pin(async move { self.err("ProjectFactsPort") })
        }
    }

    impl crate::application::crm_policy::CrmAccountFactsPort for StubBind {
        fn read_crm_account<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _user_id: &'a str,
            _department_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, Option<crate::domain::crm_policy::CrmAccountFacts>, BusinessError>
        {
            Box::pin(async move { self.err("CrmAccountFactsPort") })
        }
    }

    impl crate::application::crm_policy::CrmOpportunityFactsPort for StubBind {
        fn read_crm_opportunity<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> PgWorkFuture<'a, Option<crate::domain::crm_policy::CrmOpportunityFacts>, BusinessError>
        {
            Box::pin(async move { self.err("CrmOpportunityFactsPort") })
        }
    }

    impl crate::application::marketing_campaign_policy::MarketingCampaignFactsPort for StubBind {
        fn read_marketing_campaign<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::marketing_campaign_policy::MarketingCampaignFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("MarketingCampaignFactsPort") })
        }
    }

    impl crate::application::support_ticket_policy::SupportTicketFactsPort for StubBind {
        fn read_ticket<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::support_ticket_policy::SupportTicketActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::support_ticket_policy::SupportTicketFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
        fn evidence_eligible<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _user_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
        fn evidence_guard<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::support_ticket_policy::SupportTicketActor,
            _target_id: &'a str,
            _expected_version: i64,
            _key: &'a str,
            _manager: bool,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { self.err("SupportTicketFactsPort") })
        }
    }

    impl crate::application::employee_request_policy::EmployeeRequestFactsPort for StubBind {
        fn read_employee_request<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::employee_request_policy::EmployeeRequestQuery,
        ) -> PgWorkFuture<
            'a,
            crate::domain::employee_request_policy::EmployeeRequestFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("EmployeeRequestFactsPort") })
        }
        fn require_employee_request_upload<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::employee_request_policy::EmployeeRequestQuery,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { self.err("EmployeeRequestFactsPort") })
        }
    }

    impl crate::application::expense_claim_policy::ExpenseClaimFactsPort for StubBind {
        fn read_expense_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::expense_claim_policy::ExpenseClaimActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            crate::domain::expense_claim_policy::ExpenseClaimOwnerFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("ExpenseClaimFactsPort") })
        }
    }

    impl crate::application::expense_payment_policy::ExpensePaymentFactsPort for StubBind {
        fn read_expense_payment_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::expense_payment_policy::ExpensePaymentQuery,
        ) -> PgWorkFuture<
            'a,
            crate::domain::expense_payment_policy::ExpensePaymentOwnerFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("ExpensePaymentFactsPort") })
        }
    }

    impl crate::application::invoice_payment_policy::InvoicePaymentFactsPort for StubBind {
        fn read_invoice_payment_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::invoice_payment_policy::InvoicePaymentActor,
            _target_id: &'a str,
            _editable: bool,
        ) -> PgWorkFuture<
            'a,
            crate::domain::invoice_payment_policy::InvoicePaymentOwnerFacts,
            BusinessError,
        > {
            Box::pin(async move { self.err("InvoicePaymentFactsPort") })
        }
    }

    impl crate::application::staff_task_policy::StaffTaskOwnerPort for StubBind {
        fn staff_task_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::staff_task_policy::StaffTaskActor,
            _target_id: &'a str,
        ) -> PgWorkFuture<'a, crate::domain::staff_task_policy::StaffTaskOwnerFacts, BusinessError>
        {
            Box::pin(async move { self.err("StaffTaskOwnerPort") })
        }
    }

    impl crate::application::social_draft_policy::SocialDraftFactsPort for StubBind {
        fn read_social_upload_owner<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::social_draft_policy::SocialDraftQuery,
        ) -> PgWorkFuture<'a, crate::domain::social_draft_policy::SocialDraftFacts, BusinessError>
        {
            Box::pin(async move { self.err("SocialDraftFactsPort") })
        }
    }

    impl crate::application::brand_policy::BrandFactsPort for StubBind {
        fn read_active_branch<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move { self.err("BrandFactsPort") })
        }
        fn read_active_company<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move { self.err("BrandFactsPort") })
        }
    }

    impl crate::application::asset_descriptor_policy::AssetDescriptorFactsPort for StubBind {
        fn read_asset_descriptor<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::asset_descriptor_policy::AssetDescriptorFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("AssetDescriptorFactsPort") })
        }
    }

    impl crate::application::records_descriptor_policy::RecordsDescriptorFactsPort for StubBind {
        fn read_records_descriptor<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _kind: crate::domain::records_descriptor_policy::RecordsTargetKind,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::records_descriptor_policy::RecordsDescriptorFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("RecordsDescriptorFactsPort") })
        }
    }

    impl crate::application::generic_descriptor_policy::GenericDescriptorFactsPort for StubBind {
        fn read_generic_descriptor<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_type: &'a str,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::generic_descriptor_policy::GenericDescriptorFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("GenericDescriptorFactsPort") })
        }
    }

    use crate::application::attachment_dispatcher::{
        AttachmentDispatcherPorts, authorize_attachment_target as _dispatch_for_test,
    };
    use crate::application::current_attachment_actor::CurrentAssignmentFactsPort;
    use crate::application::portal_collaboration_policy::PortalBindingFactsPort;
    use crate::application::quality_hold_policy::QualityHoldFactsPort;
    use crate::domain::current_attachment_actor::CurrentAssignmentFacts;
    use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
    use std::sync::{Arc, Mutex};

    fn unavailable() -> BusinessError {
        BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Unavailable,
            "STUB_UNAVAILABLE",
            "stub port",
        )
    }

    #[derive(Clone)]
    struct StubBind {
        calls: Arc<Mutex<Vec<&'static str>>>,
        current: Option<CurrentAssignmentFacts>,
        guard: Result<Option<BindGuardStatement>, BusinessError>,
        step: Result<Option<BindGuardStatement>, BusinessError>,
    }

    impl StubBind {
        fn new(current: Option<CurrentAssignmentFacts>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                current,
                guard: Ok(Some(BindGuardStatement {
                    label: "owner-version-guard".into(),
                    sql: "SELECT 1".into(),
                })),
                step: Ok(Some(BindGuardStatement {
                    label: "record-version-step".into(),
                    sql: "UPDATE x".into(),
                })),
            }
        }
        fn record(&self, name: &'static str) {
            self.calls.lock().unwrap().push(name);
        }
        fn called(&self, name: &str) -> bool {
            self.calls.lock().unwrap().contains(&name)
        }
        fn err<T>(&self, name: &'static str) -> Result<T, PgTransactionError<BusinessError>> {
            self.record(name);
            Err(PgTransactionError::Business(unavailable()))
        }
    }

    impl PortalBindingFactsPort for StubBind {
        fn read_portal_binding<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a crate::application::portal_collaboration_policy::PortalBindingQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::portal_collaboration_policy::PortalBindingFacts>,
            BusinessError,
        > {
            Box::pin(async move { self.err("PortalBindingFactsPort") })
        }
    }

    impl CurrentAssignmentFactsPort for StubBind {
        fn read_current_assignment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a crate::domain::current_attachment_actor::AttachmentActorView,
            _now: i64,
        ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
            Box::pin(async move {
                self.record("current_assignment");
                Ok(self.current.clone())
            })
        }
    }

    impl QualityHoldFactsPort for StubBind {
        fn read_quality_hold<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_id: &'a str,
            _company_id: &'a str,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::quality_hold_policy::QualityHoldFacts>,
            BusinessError,
        > {
            Box::pin(async move {
                self.record("quality_hold");
                Ok(Some(crate::domain::quality_hold_policy::QualityHoldFacts {
                    company_id: "company".into(),
                    branch_id: Some("branch".into()),
                    version: 3,
                }))
            })
        }
    }

    impl AttachmentBindPorts for StubBind {
        fn stage_version_guard<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _command_id: &'a str,
            _call: StageGuard<'a>,
        ) -> PgWorkFuture<'a, Option<BindGuardStatement>, BusinessError> {
            Box::pin(async move {
                self.record("stage_version_guard");
                self.guard.clone().map_err(PgTransactionError::from)
            })
        }

        fn stage_version_step<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _target_type: &'a str,
            _target_id: &'a str,
            _expected_version: i64,
            _now: i64,
        ) -> PgWorkFuture<'a, Option<BindGuardStatement>, BusinessError> {
            Box::pin(async move {
                self.record("stage_version_step");
                self.step.clone().map_err(PgTransactionError::from)
            })
        }

        fn stage_prepare<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            query: &'a BindPrepareQuery,
        ) -> PgWorkFuture<'a, BindPreparePlan, BusinessError> {
            Box::pin(async move {
                self.record("stage_prepare");
                assert_eq!(query.target_id, "hold-1");
                Ok(BindPreparePlan {
                    manifest: vec![BindManifestItem {
                        link_id: "link-1".into(),
                        source_id: "file-1".into(),
                        purpose_key: query.purpose_key.clone(),
                        checksum_sha256: "abc".into(),
                        media_type: "image/png".into(),
                        bytes: 10,
                    }],
                    guard_statements: vec!["set-guard".into()],
                    step_statements: vec!["set-step".into()],
                })
            })
        }
    }

    struct StubPorts {
        stub: StubBind,
    }

    impl AttachmentDispatcherPorts for StubPorts {
        type CurrentAssignment = StubBind;
        type PortalBinding = StubBind;
        type PortalSocial = StubBind;
        type PortalIncident = StubBind;
        type SensitivePeoplePayroll = StubBind;
        type SensitiveTalent = StubBind;
        type SensitiveLearning = StubBind;
        type SensitiveBenefits = StubBind;
        type SensitiveEvaluation = StubBind;
        type Finance = StubBind;
        type FinancePos = StubBind;
        type FinancePms = StubBind;
        type FinanceOvertime = StubBind;
        type FinanceTimeEntry = StubBind;
        type FinanceOrganization = StubBind;
        type FinanceIam = StubBind;
        type FinanceRelease = StubBind;
        type FinanceProvision = StubBind;
        type FinanceProvisioning = StubBind;
        type RemainingTransfer = StubBind;
        type RemainingModuleScoped = StubBind;
        type RemainingCommerce = StubBind;
        type RemainingBillMatch = StubBind;
        type RemainingQualitySpec = StubBind;
        type RemainingEcommerce = StubBind;
        type RemainingMarketing = StubBind;
        type RemainingManufacturing = StubBind;
        type Messaging = StubBind;
        type Legal = StubBind;
        type Leave = StubBind;
        type PosProduct = StubBind;
        type Delivery = StubBind;
        type PurchaseReceipt = StubBind;
        type Fulfillment = StubBind;
        type PurchaseOrderReceipt = StubBind;
        type Quality = StubBind;
        type Transit = StubBind;
        type Product = StubBind;
        type Project = StubBind;
        type CrmAccount = StubBind;
        type CrmOpportunity = StubBind;
        type Marketing = StubBind;
        type Support = StubBind;
        type Employee = StubBind;
        type ExpenseClaim = StubBind;
        type ExpensePayment = StubBind;
        type InvoicePayment = StubBind;
        type StaffTask = StubBind;
        type Social = StubBind;
        type Brand = StubBind;
        type Asset = StubBind;
        type Records = StubBind;
        type Generic = StubBind;

        fn current_assignment(&self) -> &Self::CurrentAssignment {
            &self.stub
        }
        fn portal_binding(&self) -> &Self::PortalBinding {
            &self.stub
        }
        fn portal_social(&self) -> &Self::PortalSocial {
            &self.stub
        }
        fn portal_incident(&self) -> &Self::PortalIncident {
            &self.stub
        }
        fn sensitive_people_payroll(&self) -> &Self::SensitivePeoplePayroll {
            &self.stub
        }
        fn sensitive_talent(&self) -> &Self::SensitiveTalent {
            &self.stub
        }
        fn sensitive_learning(&self) -> &Self::SensitiveLearning {
            &self.stub
        }
        fn sensitive_benefits(&self) -> &Self::SensitiveBenefits {
            &self.stub
        }
        fn sensitive_evaluation(&self) -> &Self::SensitiveEvaluation {
            &self.stub
        }
        fn finance(&self) -> &Self::Finance {
            &self.stub
        }
        fn finance_pos(&self) -> &Self::FinancePos {
            &self.stub
        }
        fn finance_pms(&self) -> &Self::FinancePms {
            &self.stub
        }
        fn finance_overtime(&self) -> &Self::FinanceOvertime {
            &self.stub
        }
        fn finance_time_entry(&self) -> &Self::FinanceTimeEntry {
            &self.stub
        }
        fn finance_organization(&self) -> &Self::FinanceOrganization {
            &self.stub
        }
        fn finance_iam(&self) -> &Self::FinanceIam {
            &self.stub
        }
        fn finance_release(&self) -> &Self::FinanceRelease {
            &self.stub
        }
        fn finance_provision(&self) -> &Self::FinanceProvision {
            &self.stub
        }
        fn finance_provisioning(&self) -> &Self::FinanceProvisioning {
            &self.stub
        }
        fn remaining_transfer(&self) -> &Self::RemainingTransfer {
            &self.stub
        }
        fn remaining_module_scoped(&self) -> &Self::RemainingModuleScoped {
            &self.stub
        }
        fn remaining_commerce(&self) -> &Self::RemainingCommerce {
            &self.stub
        }
        fn remaining_bill_match(&self) -> &Self::RemainingBillMatch {
            &self.stub
        }
        fn remaining_quality_spec(&self) -> &Self::RemainingQualitySpec {
            &self.stub
        }
        fn remaining_ecommerce(&self) -> &Self::RemainingEcommerce {
            &self.stub
        }
        fn remaining_marketing(&self) -> &Self::RemainingMarketing {
            &self.stub
        }
        fn remaining_manufacturing(&self) -> &Self::RemainingManufacturing {
            &self.stub
        }
        fn messaging(&self) -> &Self::Messaging {
            &self.stub
        }
        fn legal(&self) -> &Self::Legal {
            &self.stub
        }
        fn leave(&self) -> &Self::Leave {
            &self.stub
        }
        fn pos_product(&self) -> &Self::PosProduct {
            &self.stub
        }
        fn delivery(&self) -> &Self::Delivery {
            &self.stub
        }
        fn purchase_receipt(&self) -> &Self::PurchaseReceipt {
            &self.stub
        }
        fn fulfillment(&self) -> &Self::Fulfillment {
            &self.stub
        }
        fn purchase_order_receipt(&self) -> &Self::PurchaseOrderReceipt {
            &self.stub
        }
        fn quality(&self) -> &Self::Quality {
            &self.stub
        }
        fn transit(&self) -> &Self::Transit {
            &self.stub
        }
        fn product(&self) -> &Self::Product {
            &self.stub
        }
        fn project(&self) -> &Self::Project {
            &self.stub
        }
        fn crm_account(&self) -> &Self::CrmAccount {
            &self.stub
        }
        fn crm_opportunity(&self) -> &Self::CrmOpportunity {
            &self.stub
        }
        fn marketing(&self) -> &Self::Marketing {
            &self.stub
        }
        fn support(&self) -> &Self::Support {
            &self.stub
        }
        fn employee(&self) -> &Self::Employee {
            &self.stub
        }
        fn expense_claim(&self) -> &Self::ExpenseClaim {
            &self.stub
        }
        fn expense_payment(&self) -> &Self::ExpensePayment {
            &self.stub
        }
        fn invoice_payment(&self) -> &Self::InvoicePayment {
            &self.stub
        }
        fn staff_task(&self) -> &Self::StaffTask {
            &self.stub
        }
        fn social(&self) -> &Self::Social {
            &self.stub
        }
        fn brand(&self) -> &Self::Brand {
            &self.stub
        }
        fn asset(&self) -> &Self::Asset {
            &self.stub
        }
        fn records(&self) -> &Self::Records {
            &self.stub
        }
        fn generic(&self) -> &Self::Generic {
            &self.stub
        }
    }

    fn dispatch_actor() -> AttachmentDispatchActor {
        AttachmentDispatchActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            assignment_id: "a1".into(),
            role: "employee".into(),
            email: "user@example.com".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            permissions: vec![
                "quality.read".into(),
                "quality.hold".into(),
                "finance.read".into(),
                "finance.write".into(),
            ],
            modules: vec!["finance".into()],
            holding_id: "holding".into(),
            assignment_scope: "holding".into(),
            scope_kind: "holding".into(),
            person_user_ids: vec!["user-1".into()],
            session_id: "session-1".into(),
            branch_slug: None,
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }

    fn current_row() -> CurrentAssignmentFacts {
        CurrentAssignmentFacts {
            permissions: vec![
                "quality.read".into(),
                "quality.hold".into(),
                "finance.read".into(),
                "finance.write".into(),
            ],
            assigned_modules: vec!["finance".into()],
            role_permissions: Vec::new(),
        }
    }

    fn input(target_type: &str, component_kind: &str) -> AttachmentBindInput {
        AttachmentBindInput {
            target_type: target_type.into(),
            purpose_key: "defect_photo".into(),
            component_kind: component_kind.into(),
            component_ref: None,
            target_id: "hold-1".into(),
            expected_target_version: 3,
            command_id: "cmd-1".into(),
            binding_id: "hold-1".into(),
            set_ids: vec!["set-1".into()],
            compatibility_adapter: false,
        }
    }

    fn env(frozen: bool) -> impl Fn(&str) -> Option<String> {
        move |key: &str| match key {
            "ERPX_ATTACHMENTS_V2" => Some("true".into()),
            "ERPX_ATTACHMENT_UPLOAD_FREEZE" if frozen => Some("true".into()),
            _ => None,
        }
    }

    #[tokio::test]
    async fn bind_assembly_freeze_precedence_guard_and_happy_staging_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let catalogue = &[
                "quality.read",
                "quality.hold",
                "finance.read",
                "finance.write",
            ];
            let env_calm = env(false);
            let env_frozen = env(true);
            let role_modules = &["finance".to_owned()];

            // Happy path: authorize -> freeze(pass) -> guard ->
            // prepare -> version step, in recorded order.
            let stub = StubBind::new(Some(current_row()));
            let ports = StubPorts { stub: stub.clone() };
            let plan = authorize_attachment_bind(
                &mut connection,
                &ports,
                &stub,
                &dispatch_actor(),
                &input("quality_hold", "record"),
                &env_calm,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap();
            assert_eq!(plan.scope.version, 3);
            assert_eq!(
                plan.version_guard.as_ref().unwrap().label,
                "owner-version-guard"
            );
            assert_eq!(
                plan.version_step.as_ref().unwrap().label,
                "record-version-step"
            );
            assert_eq!(plan.manifest.len(), 1);
            assert!(!plan.brand_source && !plan.finance_version_target);
            let order = stub.calls.lock().unwrap().clone();
            let pos = |name: &str| order.iter().position(|c| *c == name).unwrap();
            assert!(pos("current_assignment") < pos("quality_hold"));
            assert!(pos("quality_hold") < pos("stage_version_guard"));
            assert!(pos("stage_version_guard") < pos("stage_prepare"));
            assert!(pos("stage_prepare") < pos("stage_version_step"));

            // Freeze refuses after authorize, before guard staging.
            let stub = StubBind::new(Some(current_row()));
            let ports = StubPorts { stub: stub.clone() };
            let error = authorize_attachment_bind(
                &mut connection,
                &ports,
                &stub,
                &dispatch_actor(),
                &input("quality_hold", "record"),
                &env_frozen,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "ATTACHMENT_UPLOAD_FREEZE");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }
            assert!(stub.called("quality_hold"));
            assert!(!stub.called("stage_version_guard"));
            assert!(!stub.called("stage_prepare"));

            // Guard denial propagates before prepare staging.
            let mut stub = StubBind::new(Some(current_row()));
            stub.guard = Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Conflict,
                "STUB_GUARD_DENIED",
                "guard denied",
            ));
            let ports = StubPorts { stub: stub.clone() };
            let error = authorize_attachment_bind(
                &mut connection,
                &ports,
                &stub,
                &dispatch_actor(),
                &input("quality_hold", "record"),
                &env_calm,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "STUB_GUARD_DENIED");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }
            assert!(!stub.called("stage_prepare"));

            // Missing guard statement: retained 422 terminal.
            let mut stub = StubBind::new(Some(current_row()));
            stub.guard = Ok(None);
            let ports = StubPorts { stub: stub.clone() };
            let error = authorize_attachment_bind(
                &mut connection,
                &ports,
                &stub,
                &dispatch_actor(),
                &input("quality_hold", "record"),
                &env_calm,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "ATTACHMENT_TARGET_UNSUPPORTED");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }

            // Finance version target: generic guard staging skipped.
            let stub = StubBind::new(Some(current_row()));
            let ports = StubPorts { stub: stub.clone() };
            let error = authorize_attachment_bind(
                &mut connection,
                &ports,
                &stub,
                &dispatch_actor(),
                &input("supplier_bill", "record"),
                &env_calm,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            // Dispatcher generic authorize reaches the generic stub,
            // which refuses; the key assertion is guard staging was
            // never consulted on the finance path up to that point.
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "STUB_UNAVAILABLE");
                }
                PgTransactionError::Persistence(_) => panic!("stub refusal expected"),
            }
            assert!(!stub.called("stage_version_guard"));
        })
        .await;
    }
}
