//! Files `support_ticket` facts mount over Support's
//! `PgSupportTicketFilesFacts` (R8W350 D1 bind packet, verified at
//! HEAD `41b66eabaa70b193c5e51cd9efa130cd3f011e71`).
//!
//! Mounts the Files port `SupportTicketFactsPort`
//! (`erpx_files_server::public::support_ticket_policy`) on
//! `StaffAttachmentDispatcherPorts::Support`, replacing the
//! fail-closed `unavailable_port!(Support, support)` delegation.
//! `read_ticket` runs the retained purchase gate first
//! (`read_support_ticket_after_purchase_gate`, capability
//! `support.tickets`, history purpose) and field-copies Support's
//! facts 1:1 onto the Files shape; `evidence_eligible` /
//! `evidence_guard` delegate 1:1. Business refusals propagate
//! unchanged; persistence failures map to the bind's unresolved
//! refusal (precedent `staff_task_files_owner_bind`).
//!
//! SEAM (lead D1): `resolve_ticket_context` always refuses with
//! `SUPPORT_TICKET_FILES_CONTEXT_UNRESOLVED`. `AuthorizedWorkContext`
//! is sealed (only the owning PG coordinator constructs it), and the
//! Files actor carries no selected assignment/role, so this bind
//! fails closed exactly like today's stub — never a grant — until
//! the lead settles how composition resolves the bundle once per
//! call on the caller's connection. Intended resolution, all
//! precedents in-tree: catalogue `current_package_catalogue()`
//! (`records.rs:266`); project/work modes via
//! `work_probe::package_mode` (`ERPX_PROJECTS_PACKAGE_ENFORCEMENT`
//! `operations.rs:379`, `ERPX_APPS_PACKAGE_ENFORCEMENT`
//! `operations.rs:394`); scheduled release via
//! `scheduled_pilot_module_released(connection, &company,
//! "operations", now)` (`staff_task_record_work_policy.rs:223`, fn
//! `messaging_attachment_history.rs:105`); `now` from the wall clock
//! (`operations.rs:207` precedent); ticket modes via
//! `TicketAttachmentPackageModes::from_environment` (mount
//! environment, `private_development_api.rs:5308` precedent).
//! `evidence_eligible` needs no bundle and is already live below.

#[cfg(feature = "existing-business")]
use crate::support_ticket_attachment_policy::{
    TicketAttachmentPackageModes, support_ticket_source_visible,
};
#[cfg(feature = "existing-business")]
use crate::support_ticket_staff_task_origin::{
    SupportTicketStaffTaskInput, support_ticket_staff_task_origin_visible,
    support_ticket_staff_task_purchase_access,
};
#[cfg(feature = "existing-business")]
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
#[cfg(feature = "existing-business")]
use erpx_commercial_server::public::purchases::{
    CommercialCatalogue, PackageDecisionCode, PackageEnforcementMode, current_package_catalogue,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::support_ticket_policy::{
    SupportTicketActor as FilesSupportTicketActor, SupportTicketFacts as FilesSupportTicketFacts,
    SupportTicketFactsPort,
};
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, SourceRecordKind, TimestampMillis,
};
#[cfg(feature = "existing-business")]
use erpx_support_server::public::support_ticket_purchase::{
    SupportPackageEnforcementMode, SupportTicketPurchaseCode, SupportTicketPurchaseDecision,
    SupportTicketPurchaseFacts, SupportTicketPurchasePort, read_support_ticket_after_purchase_gate,
    support_package_enforcement_mode,
};
#[cfg(feature = "existing-business")]
use erpx_support_server::public::support_ticket_read::{
    PgSupportTicketFilesFacts, SupportSourceReference, SupportTicketFilesActor,
    SupportTicketFilesFacts as SupportFacts, SupportTicketSourceVisibilityPort,
};
#[cfg(feature = "existing-business")]
use sqlx::PgConnection;

/// Context bundle the ticket helpers need, resolved once per call.
#[cfg(feature = "existing-business")]
struct ResolvedTicketContext {
    current: AuthorizedWorkContext,
    catalogue: CommercialCatalogue,
    project_mode: PackageEnforcementMode,
    work_mode: PackageEnforcementMode,
    scheduled_release: bool,
    modes: TicketAttachmentPackageModes,
    now: TimestampMillis,
}

#[cfg(feature = "existing-business")]
fn context_unresolved() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_TICKET_FILES_CONTEXT_UNRESOLVED",
        "Support Ticket Files facts require the resolved Ticket context, which composition has not mounted.",
    )
}

#[cfg(feature = "existing-business")]
fn map_error(error: PgTransactionError<BusinessError>) -> PgTransactionError<BusinessError> {
    match error {
        PgTransactionError::Business(business) => PgTransactionError::Business(business),
        PgTransactionError::Persistence(_) => PgTransactionError::Business(context_unresolved()),
    }
}

#[cfg(feature = "existing-business")]
fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(feature = "existing-business")]
async fn resolve_ticket_context(
    _connection: &mut PgConnection,
    _user_id: &str,
    _company_id: &str,
) -> Result<ResolvedTicketContext, BusinessError> {
    // TODO(lead D1): resolve AuthorizedWorkContext (sealed; selected
    // assignment/role/permissions), CommercialCatalogue, project/work
    // package modes, ticket modes, scheduled-release flag and now on
    // the caller's connection (precedents in the module docs).
    // Refuse until then; never fabricate.
    Err(context_unresolved())
}

#[cfg(feature = "existing-business")]
fn project_actor(
    actor: &FilesSupportTicketActor,
    resolved: &ResolvedTicketContext,
) -> SupportTicketFilesActor {
    let assignment = resolved.current.selection().assignment();
    SupportTicketFilesActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
    }
}

#[cfg(feature = "existing-business")]
fn purchase_mode(mode: SupportPackageEnforcementMode) -> PackageEnforcementMode {
    match mode {
        SupportPackageEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
        SupportPackageEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
        SupportPackageEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
    }
}

#[cfg(feature = "existing-business")]
fn purchase_code(code: PackageDecisionCode) -> SupportTicketPurchaseCode {
    match code {
        PackageDecisionCode::Granted => SupportTicketPurchaseCode::Granted,
        PackageDecisionCode::PackageRequired => SupportTicketPurchaseCode::PackageRequired,
        PackageDecisionCode::PackageDraining => SupportTicketPurchaseCode::PackageDraining,
        PackageDecisionCode::PackageInactive => SupportTicketPurchaseCode::PackageInactive,
        PackageDecisionCode::DependencyRequired => SupportTicketPurchaseCode::DependencyRequired,
    }
}

/// Commercial reader for capability `support.tickets` (precedent
/// `support_ticket_attachment_policy::purchase_history`:
/// `PgCapabilityDecisionReader::access(.., "support.tickets", ..)`).
/// The gate never consults this port in `disabled` mode
/// (`observed_facts` short-circuit); `access` answers the disabled
/// shape without a read regardless.
#[cfg(feature = "existing-business")]
struct SupportTicketPurchaseBind;

#[cfg(feature = "existing-business")]
impl SupportTicketPurchasePort for SupportTicketPurchaseBind {
    fn purchased_access<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, SupportTicketPurchaseFacts, BusinessError> {
        Box::pin(async move {
            let mode = purchase_mode(support_package_enforcement_mode()?);
            let catalogue = current_package_catalogue()?;
            let company =
                CompanyId::new(company_id.to_owned()).map_err(|_| context_unresolved())?;
            let access = PgCapabilityDecisionReader::new(company, c, &catalogue)
                .access("support.tickets", mode, TimestampMillis::new(now_millis()))
                .await
                .map_err(map_error)?;
            Ok(SupportTicketPurchaseFacts {
                new_work: SupportTicketPurchaseDecision {
                    allowed: access.new_work,
                    code: purchase_code(access.codes.new_work),
                },
                settle_existing: SupportTicketPurchaseDecision {
                    allowed: access.settle_existing,
                    code: purchase_code(access.codes.settle_existing),
                },
                history: SupportTicketPurchaseDecision {
                    allowed: access.history,
                    code: purchase_code(access.codes.history),
                },
                revision: access.revision,
            })
        })
    }
}

/// Records `visibleSourceRecord` replay for the Support visibility
/// seam (R8W350 mount point 2): `staff_task` via the exact origin
/// helpers (purchase first, then visibility); persisted Ticket
/// kinds (POS, PMS, Asset) via `support_ticket_source_visible`;
/// unknown or unparseable kinds read invisible (`Ok(false)`),
/// matching the TS null-on-refusal default — lead default per
/// R8W350. Errors other than absence propagate unchanged (subject
/// to lead D3).
///
/// D3 (version pin): `source.version` is deliberately not enforced
/// here — `support_ticket_staff_task_origin_visible` and
/// `StaffTaskRecordOrigin` carry no version. If the lead commissions
/// a version read, it lands in this impl before the helper calls.
#[cfg(feature = "existing-business")]
pub struct RecordsSourceVisibilityBind;

#[cfg(feature = "existing-business")]
impl SupportTicketSourceVisibilityPort for RecordsSourceVisibilityBind {
    fn source_visible<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SupportTicketFilesActor,
        source: &'a SupportSourceReference,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            // Cheap refusals first: an unknown kind or malformed id
            // reads invisible without resolving any context.
            let Ok(kind) = SourceRecordKind::parse(&source.kind) else {
                return Ok(false);
            };
            let Ok(id) = RecordId::new(source.id.as_str()) else {
                return Ok(false);
            };
            let resolved = resolve_ticket_context(c, &actor.user_id, &actor.company_id)
                .await
                .map_err(PgTransactionError::Business)?;
            match kind {
                SourceRecordKind::StaffTask => {
                    support_ticket_staff_task_purchase_access(
                        c,
                        &resolved.current,
                        SupportTicketStaffTaskInput {
                            catalogue: &resolved.catalogue,
                            project_mode: resolved.project_mode,
                            work_mode: resolved.work_mode,
                            scheduled_release: resolved.scheduled_release,
                            task: &id,
                            now: resolved.now,
                        },
                    )
                    .await
                    .map_err(map_error)?;
                    support_ticket_staff_task_origin_visible(
                        c,
                        &resolved.current,
                        SupportTicketStaffTaskInput {
                            catalogue: &resolved.catalogue,
                            project_mode: resolved.project_mode,
                            work_mode: resolved.work_mode,
                            scheduled_release: resolved.scheduled_release,
                            task: &id,
                            now: resolved.now,
                        },
                    )
                    .await
                    .map_err(map_error)
                }
                SourceRecordKind::PosSale
                | SourceRecordKind::PmsRecord
                | SourceRecordKind::Asset => support_ticket_source_visible(
                    c,
                    &resolved.current,
                    &resolved.catalogue,
                    &resolved.modes,
                    kind,
                    &id,
                    resolved.now,
                )
                .await
                .map_err(map_error),
                _ => Ok(false),
            }
        })
    }
}

/// Files `support_ticket` facts port over Support's
/// `PgSupportTicketFilesFacts<RecordsSourceVisibilityBind>`.
#[cfg(feature = "existing-business")]
pub struct SupportTicketFilesBind {
    facts: PgSupportTicketFilesFacts<RecordsSourceVisibilityBind>,
    purchases: SupportTicketPurchaseBind,
}

#[cfg(feature = "existing-business")]
impl SupportTicketFilesBind {
    pub fn new() -> Self {
        Self {
            facts: PgSupportTicketFilesFacts::new(RecordsSourceVisibilityBind),
            purchases: SupportTicketPurchaseBind,
        }
    }
}

#[cfg(feature = "existing-business")]
impl Default for SupportTicketFilesBind {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "existing-business")]
fn project_facts(facts: SupportFacts) -> FilesSupportTicketFacts {
    FilesSupportTicketFacts {
        company_id: facts.company_id,
        branch_id: facts.branch_id,
        department_id: facts.department_id,
        version: facts.version,
        owner_id: facts.owner_id,
        owner_eligible: facts.owner_eligible,
        source_kind: facts.source_kind,
        status: facts.status,
        source_visible: facts.source_visible,
    }
}

#[cfg(feature = "existing-business")]
impl SupportTicketFactsPort for SupportTicketFilesBind {
    fn read_ticket<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FilesSupportTicketActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, Option<FilesSupportTicketFacts>, BusinessError> {
        Box::pin(async move {
            let resolved = resolve_ticket_context(c, &actor.user_id, &actor.company_id)
                .await
                .map_err(PgTransactionError::Business)?;
            let support_actor = project_actor(actor, &resolved);
            let mode = support_package_enforcement_mode()?;
            let facts = read_support_ticket_after_purchase_gate(
                c,
                &self.purchases,
                &self.facts,
                &support_actor,
                target_id,
                mode,
            )
            .await
            .map_err(map_error)?;
            Ok(facts.map(project_facts))
        })
    }

    fn evidence_eligible<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        user_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            self.facts
                .evidence_eligible(c, target_id, user_id)
                .await
                .map_err(map_error)
        })
    }

    fn evidence_guard<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a FilesSupportTicketActor,
        target_id: &'a str,
        expected_version: i64,
        key: &'a str,
        manager: bool,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            // The guard binds exclude assignment/role
            // (`support_ticket_files_facts.rs` guard INSERT), so no
            // resolved context is needed here; the owner guard
            // statement still binds company, expected ticket
            // version, branch, department and user on this connection.
            let support_actor = SupportTicketFilesActor {
                user_id: actor.user_id.clone(),
                company_id: actor.company_id.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                assignment_id: String::new(),
                role: String::new(),
            };
            self.facts
                .evidence_guard(c, &support_actor, target_id, expected_version, key, manager)
                .await
                .map_err(map_error)
        })
    }
}
