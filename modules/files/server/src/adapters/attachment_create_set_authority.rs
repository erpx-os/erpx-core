//! PostgreSQL [`AttachmentCreateSetAuthority`] over the Files dispatcher.
//!
//! Composition builds one per request inside its serializable unit from
//! the current work context (dispatcher actor, permission catalogue,
//! role modules) and a scanner/preview readiness port, then hands it to
//! `PostgresAttachmentCreateSet`. Read/write authorization runs the
//! single dispatch site (`authorize_attachment_target`) on the caller's
//! connection; the Leave lock takes the `leave_requests` row
//! `FOR UPDATE` and reauthorizes for write at the exact expected
//! version, mirroring retained `lockLeaveAttachmentMutation`. This
//! adapter opens no pool and commits nothing. Target families whose
//! dispatcher fact ports composition has not bound refuse through
//! those ports, never through a fabricated scope.
//!
//! Known delta: the retained TS lock rechecks the active session and
//! assignment (`readActiveWorkContexts2` / `readAssignments3`) before
//! locking the Leave row. [`AttachmentDispatchActor`] carries no
//! session/revision facts, so the Rust lock order is row lock first,
//! then the dispatcher's current-assignment assembly inside
//! `authorize_write`. Binding a session-recheck port ahead of the row
//! lock, and replacing [`SQL_LEAVE_ROW_LOCK`] with the people-payroll
//! registered plan if it differs, stay composition/people follow-ups.
use crate::adapters::attachment_create_set_postgres::AttachmentCreateSetAuthority;
use crate::adapters::attachment_create_set_use_cases::AttachmentIntakeReadiness;
use crate::adapters::attachment_link_postgres::AttachmentLinkAuthority;
use crate::adapters::portal_attachment_authority::{AttachmentIntakeProbe, system_clock};
use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, DispatchedAttachmentScope,
};
use crate::public::attachment_dispatcher::{
    AttachmentDispatcherPorts, authorize_attachment_target,
};
use crate::domain::attachment_read::{
    AttachmentReader, AttachmentTarget, AttachmentTargetScope,
};
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::PgConnection;
use std::sync::Arc;

fn cross_company() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTACHMENT_CROSS_COMPANY",
        "Files cannot cross Companies.",
    )
}

fn actor_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTACHMENT_ACTOR_INVALID",
        "Use the verified attachment actor.",
    )
}

fn owner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_OWNER_UNAVAILABLE",
        "File evidence ownership is unavailable.",
    )
}

fn read_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_READ_CHANGED",
        "The file metadata changed while it was being read.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => owner_unavailable(),
    }
}

/// Project a dispatched scope onto the create-set scope. A scope from
/// another Company refuses with the retained cross-company error; a
/// malformed company or version refuses as a changed read.
fn scope_of(
    scope: DispatchedAttachmentScope,
    company_id: &str,
) -> Result<AttachmentTargetScope, BusinessError> {
    if scope.company_id != company_id {
        return Err(cross_company());
    }
    let company = CompanyId::new(scope.company_id).map_err(|_| read_changed())?;
    AttachmentTargetScope::new(company, scope.branch_id, scope.department_id, scope.version)
}

/// Exact-version fence for the locked Leave scope (TS
/// `reauthorizeLockedLeaveAttachment` write branch).
fn leave_scope_check(
    scope: &AttachmentTargetScope,
    reader: &AttachmentReader,
    expected_target_version: i64,
) -> Result<(), BusinessError> {
    if scope.company_id != *reader.company_id() {
        return Err(cross_company());
    }
    if scope.version != expected_target_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "ATTACHMENT_TARGET_CHANGED",
            "The leave request changed. Refresh before changing its evidence.",
        ));
    }
    Ok(())
}

/// Scanner/preview readiness port for the effective V2 flag. The
/// verdict triple is the retained `AttachmentIntakeReadiness`:
/// `enabled` tracks the caller's effective flag, `ready` is the
/// scanner verdict and `preview_ready` the preview-tools verdict.
pub trait AttachmentIntakeReadinessPort: Send + Sync {
    fn readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError>;
}

/// Adapts the retained synchronous composition probe
/// ([`AttachmentIntakeProbe`]: ClamAV ping/signature age, preview
/// executables) with the portal masking rule: a probe can never claim
/// enablement the caller did not grant.
pub struct ProbeIntakeReadiness(pub AttachmentIntakeProbe);

impl AttachmentIntakeReadinessPort for ProbeIntakeReadiness {
    fn readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        Box::pin(async move {
            let mut readiness = (self.0)(v2_enabled_effective);
            readiness.enabled = readiness.enabled && v2_enabled_effective;
            Ok(readiness)
        })
    }
}

/// Fail-closed readiness: intake is never ready. `enabled` still
/// tracks the effective flag so callers apply their retained codes.
pub struct UnavailableIntakeReadiness;

impl AttachmentIntakeReadinessPort for UnavailableIntakeReadiness {
    fn readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        Box::pin(async move {
            Ok(AttachmentIntakeReadiness {
                enabled: v2_enabled_effective,
                ready: false,
                preview_ready: false,
            })
        })
    }
}

/// Real provider readiness (TS `requireScannerReady` probes): the
/// ClamAV [`crate::adapters::clamav::ClamAvScanner`] ping/version/
/// definition-age check, mirrored by the disabled-scanner verdict
/// (`ready: true, enabled: false` when the effective flag is off),
/// plus the preview renderer's provider profile (configured
/// executables present and hashable). Available only with the
/// `preview-provider` feature, as the renderer itself is.
#[cfg(feature = "preview-provider")]
pub struct ProviderIntakeReadiness<C>
where
    C: erpx_platform_shared_server::public::Clock + Send + Sync + 'static,
{
    scanner: crate::adapters::clamav::ClamAvScanner,
    preview: crate::adapters::preview_process::BoundedPreviewRenderer,
    clock: Arc<C>,
}

#[cfg(feature = "preview-provider")]
impl<C> ProviderIntakeReadiness<C>
where
    C: erpx_platform_shared_server::public::Clock + Send + Sync + 'static,
{
    pub fn new(
        scanner: crate::adapters::clamav::ClamAvScanner,
        preview: crate::adapters::preview_process::BoundedPreviewRenderer,
        clock: Arc<C>,
    ) -> Self {
        Self {
            scanner,
            preview,
            clock,
        }
    }
}

#[cfg(feature = "preview-provider")]
impl<C> AttachmentIntakeReadinessPort for ProviderIntakeReadiness<C>
where
    C: erpx_platform_shared_server::public::Clock + Send + Sync + 'static,
{
    fn readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        Box::pin(async move {
            let preview_ready = self.preview.current_provider_profile().await.is_ok();
            let ready = !v2_enabled_effective
                || self.scanner.readiness(self.clock.as_ref()).await.is_ok();
            Ok(AttachmentIntakeReadiness {
                enabled: v2_enabled_effective,
                ready,
                preview_ready,
            })
        })
    }
}

/// Leave row lock (TS `readLeaveRequests4` locked read): takes the
/// `leave_requests` row `FOR UPDATE` on the caller's connection and
/// reports whether the row exists in this Company.
pub trait LeaveAttachmentLockPort: Send + Sync {
    fn lock_leave_row<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        leave_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
}

/// Retained bind order `(target_id, company_id)`, as the TS facts
/// record carries them. See the module delta on plan parity.
pub const SQL_LEAVE_ROW_LOCK: &str =
    "SELECT id FROM leave_requests WHERE id=$1 AND company_id=$2 FOR UPDATE";

/// PostgreSQL [`LeaveAttachmentLockPort`] over [`SQL_LEAVE_ROW_LOCK`].
#[derive(Clone, Copy, Debug, Default)]
pub struct PgLeaveAttachmentLock;

impl LeaveAttachmentLockPort for PgLeaveAttachmentLock {
    fn lock_leave_row<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        leave_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let row = sqlx::query(SQL_LEAVE_ROW_LOCK)
                .bind(leave_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(owner_unavailable()))?;
            Ok(row.is_some())
        })
    }
}

/// Dispatcher-backed [`AttachmentCreateSetAuthority`]. Composition
/// constructs it per request from the current work context: the
/// dispatcher ports aggregate, the dispatch actor built from that
/// context, the live permission catalogue and role modules, and a
/// readiness port. `L` defaults to the PostgreSQL Leave row lock.
pub struct PgAttachmentCreateSetAuthority<
    P: AttachmentDispatcherPorts,
    L: LeaveAttachmentLockPort = PgLeaveAttachmentLock,
> {
    ports: P,
    actor: AttachmentDispatchActor,
    catalogue: Vec<String>,
    role_modules: Vec<String>,
    intake: Arc<dyn AttachmentIntakeReadinessPort>,
    leave_lock: L,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl<P: AttachmentDispatcherPorts, L: LeaveAttachmentLockPort>
    PgAttachmentCreateSetAuthority<P, L>
{
    pub fn with_leave_lock(
        ports: P,
        actor: AttachmentDispatchActor,
        catalogue: Vec<String>,
        role_modules: Vec<String>,
        intake: Arc<dyn AttachmentIntakeReadinessPort>,
        leave_lock: L,
    ) -> Self {
        Self {
            ports,
            actor,
            catalogue,
            role_modules,
            intake,
            leave_lock,
            clock: system_clock(),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    fn require_reader(&self, reader: &AttachmentReader) -> Result<(), BusinessError> {
        if reader.user_id() != self.actor.user_id
            || reader.company_id().as_str() != self.actor.company_id
        {
            return Err(actor_invalid());
        }
        Ok(())
    }

    async fn authorize_scope(
        &self,
        c: &mut PgConnection,
        reader: &AttachmentReader,
        target: &AttachmentTarget<'_>,
        operation: Operation,
    ) -> Result<AttachmentTargetScope, BusinessError> {
        self.require_reader(reader)?;
        let catalogue: Vec<&str> = self.catalogue.iter().map(String::as_str).collect();
        let scope = authorize_attachment_target(
            c,
            &self.ports,
            &self.actor,
            target.target_type,
            target.purpose_key,
            target.target_id,
            operation,
            (self.clock)(),
            &catalogue,
            &self.role_modules,
        )
        .await
        .map_err(business)?;
        scope_of(scope, &self.actor.company_id)
    }
}

impl<P: AttachmentDispatcherPorts> PgAttachmentCreateSetAuthority<P> {
    pub fn new(
        ports: P,
        actor: AttachmentDispatchActor,
        catalogue: Vec<String>,
        role_modules: Vec<String>,
        intake: Arc<dyn AttachmentIntakeReadinessPort>,
    ) -> Self {
        Self::with_leave_lock(
            ports,
            actor,
            catalogue,
            role_modules,
            intake,
            PgLeaveAttachmentLock,
        )
    }

    /// Convenience over the retained synchronous composition probe.
    pub fn with_probe(
        ports: P,
        actor: AttachmentDispatchActor,
        catalogue: Vec<String>,
        role_modules: Vec<String>,
        probe: AttachmentIntakeProbe,
    ) -> Self {
        Self::new(
            ports,
            actor,
            catalogue,
            role_modules,
            Arc::new(ProbeIntakeReadiness(probe)),
        )
    }
}

impl<P: AttachmentDispatcherPorts, L: LeaveAttachmentLockPort> AttachmentCreateSetAuthority
    for PgAttachmentCreateSetAuthority<P, L>
{
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            self.authorize_scope(c, reader, target, Operation::Read)
                .await
                .map_err(PgTransactionError::from)
        })
    }

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            self.authorize_scope(c, reader, target, Operation::Write)
                .await
                .map_err(PgTransactionError::from)
        })
    }

    fn lock_leave_mutation<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
        expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
        Box::pin(async move {
            if target.target_type != "leave_request" {
                return Ok(None);
            }
            self.require_reader(reader)
                .map_err(PgTransactionError::from)?;
            let locked = self
                .leave_lock
                .lock_leave_row(c, reader.company_id().as_str(), target.target_id)
                .await?;
            if !locked {
                return Err(PgTransactionError::Business(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Leave request not found.",
                )));
            }
            let scope = self
                .authorize_scope(c, reader, target, Operation::Write)
                .await
                .map_err(PgTransactionError::from)?;
            leave_scope_check(&scope, reader, expected_target_version)
                .map_err(PgTransactionError::from)?;
            Ok(Some(scope))
        })
    }

    fn intake_readiness<'a>(
        &'a self,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        self.intake.readiness(v2_enabled_effective)
    }
}

/// Link-reuse authority over the same dispatcher. The reuse ports need
/// exactly owning-record read/write authorization and the Leave lock,
/// so forwarding keeps one authorization implementation for create-set
/// and link-reuse; intake readiness stays create-set-only.
impl<P: AttachmentDispatcherPorts, L: LeaveAttachmentLockPort> AttachmentLinkAuthority
    for PgAttachmentCreateSetAuthority<P, L>
{
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        <Self as AttachmentCreateSetAuthority>::authorize_read(self, c, reader, target)
    }

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        <Self as AttachmentCreateSetAuthority>::authorize_write(self, c, reader, target)
    }

    fn lock_leave_mutation<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
        expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
        <Self as AttachmentCreateSetAuthority>::lock_leave_mutation(
            self,
            c,
            reader,
            target,
            expected_target_version,
        )
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::portal_attachment_authority::UnavailableFacts;
    use crate::public::current_attachment_actor::CurrentAssignmentFactsPort;
    use crate::application::leave_request_policy::{LeaveRequestQuery};
use crate::public::leave_request_policy::{LeaveRequestFactsPort};
    use crate::application::portal_attachment_commands::{
        PORTAL_COMPONENT_KIND, PORTAL_PURPOSE_KEY, PORTAL_TARGET_TYPE,
    };
    use crate::application::portal_collaboration_policy::{
        PortalBindingQuery,
    };
use crate::public::portal_collaboration_policy::{PortalBindingFactsPort};
    use crate::domain::portal_collaboration_policy::PortalBindingFacts;
    use crate::domain::current_attachment_actor::{
        AttachmentActorView, CurrentAssignmentFacts,
    };
    use crate::domain::leave_request_policy::LeaveRequestFacts;
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct FakeCurrent {
        row: Option<CurrentAssignmentFacts>,
        calls: Arc<Mutex<usize>>,
    }

    impl CurrentAssignmentFactsPort for FakeCurrent {
        fn read_current_assignment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a AttachmentActorView,
            _now: i64,
        ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    #[derive(Clone, Default)]
    struct FakeBinding {
        row: Option<PortalBindingFacts>,
    }

    impl PortalBindingFactsPort for FakeBinding {
        fn read_portal_binding<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a PortalBindingQuery,
        ) -> PgWorkFuture<'a, Option<PortalBindingFacts>, BusinessError> {
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    #[derive(Clone, Default)]
    struct FakeLeave {
        row: Option<LeaveRequestFacts>,
    }

    impl LeaveRequestFactsPort for FakeLeave {
        fn read_leave_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a LeaveRequestQuery,
        ) -> PgWorkFuture<'a, LeaveRequestFacts, BusinessError> {
            match &self.row {
                Some(row) => {
                    let row = row.clone();
                    Box::pin(async move { Ok(row) })
                }
                None => Box::pin(async move {
                    Err(PgTransactionError::Business(BusinessError::new(
                        FailureKind::NotFound,
                        "NOT_FOUND",
                        "Leave request not found.",
                    )))
                }),
            }
        }
    }

    #[derive(Clone, Default)]
    struct FakePorts {
        current: FakeCurrent,
        binding: FakeBinding,
        leave: FakeLeave,
        support: crate::public::support_ticket_policy::UnresolvedSupportTicketFacts,
        unavailable: UnavailableFacts,
    }

    macro_rules! unavailable_port {
        ($assoc:ident, $name:ident) => {
            type $assoc = UnavailableFacts;
            fn $name(&self) -> &Self::$assoc {
                &self.unavailable
            }
        };
    }

    impl AttachmentDispatcherPorts for FakePorts {
        type CurrentAssignment = FakeCurrent;
        type PortalBinding = FakeBinding;
        fn current_assignment(&self) -> &Self::CurrentAssignment {
            &self.current
        }
        fn portal_binding(&self) -> &Self::PortalBinding {
            &self.binding
        }
        unavailable_port!(PortalSocial, portal_social);
        unavailable_port!(PortalIncident, portal_incident);
        unavailable_port!(SensitivePeoplePayroll, sensitive_people_payroll);
        unavailable_port!(SensitiveTalent, sensitive_talent);
        unavailable_port!(SensitiveLearning, sensitive_learning);
        unavailable_port!(SensitiveBenefits, sensitive_benefits);
        unavailable_port!(SensitiveEvaluation, sensitive_evaluation);
        unavailable_port!(Finance, finance);
        unavailable_port!(FinancePos, finance_pos);
        unavailable_port!(FinancePms, finance_pms);
        unavailable_port!(FinanceOvertime, finance_overtime);
        unavailable_port!(FinanceTimeEntry, finance_time_entry);
        unavailable_port!(FinanceOrganization, finance_organization);
        unavailable_port!(FinanceIam, finance_iam);
        unavailable_port!(FinanceRelease, finance_release);
        unavailable_port!(FinanceProvision, finance_provision);
        unavailable_port!(FinanceProvisioning, finance_provisioning);
        unavailable_port!(RemainingTransfer, remaining_transfer);
        unavailable_port!(RemainingModuleScoped, remaining_module_scoped);
        unavailable_port!(RemainingCommerce, remaining_commerce);
        unavailable_port!(RemainingBillMatch, remaining_bill_match);
        unavailable_port!(RemainingQualitySpec, remaining_quality_spec);
        unavailable_port!(RemainingEcommerce, remaining_ecommerce);
        unavailable_port!(RemainingMarketing, remaining_marketing);
        unavailable_port!(RemainingManufacturing, remaining_manufacturing);
        unavailable_port!(Messaging, messaging);
        unavailable_port!(Legal, legal);
        type Leave = FakeLeave;
        fn leave(&self) -> &Self::Leave {
            &self.leave
        }
        unavailable_port!(PosProduct, pos_product);
        unavailable_port!(Delivery, delivery);
        unavailable_port!(PurchaseReceipt, purchase_receipt);
        unavailable_port!(Fulfillment, fulfillment);
        unavailable_port!(PurchaseOrderReceipt, purchase_order_receipt);
        unavailable_port!(Quality, quality);
        unavailable_port!(Transit, transit);
        unavailable_port!(Product, product);
        unavailable_port!(Project, project);
        unavailable_port!(CrmAccount, crm_account);
        unavailable_port!(CrmOpportunity, crm_opportunity);
        unavailable_port!(Marketing, marketing);
        type Support = crate::public::support_ticket_policy::UnresolvedSupportTicketFacts;
        fn support(&self) -> &Self::Support {
            &self.support
        }
        unavailable_port!(Employee, employee);
        unavailable_port!(ExpenseClaim, expense_claim);
        unavailable_port!(ExpensePayment, expense_payment);
        unavailable_port!(InvoicePayment, invoice_payment);
        unavailable_port!(StaffTask, staff_task);
        unavailable_port!(Social, social);
        unavailable_port!(Brand, brand);
        unavailable_port!(Asset, asset);
        unavailable_port!(Records, records);
        unavailable_port!(Generic, generic);
    }

    const NOW: i64 = 1_700_000_000_000;

    #[derive(Clone)]
    struct FakeLock {
        locked: bool,
        calls: Arc<Mutex<usize>>,
    }

    impl LeaveAttachmentLockPort for FakeLock {
        fn lock_leave_row<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _company_id: &'a str,
            _leave_id: &'a str,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            let locked = self.locked;
            Box::pin(async move { Ok(locked) })
        }
    }

    fn staff_actor() -> AttachmentDispatchActor {
        AttachmentDispatchActor {
            user_id: "staff-1".into(),
            company_id: "company-1".into(),
            assignment_id: "grant-1".into(),
            role: "employee".into(),
            email: String::new(),
            branch_id: None,
            department_id: None,
            permissions: Vec::new(),
            modules: Vec::new(),
            holding_id: "holding-1".into(),
            assignment_scope: "holding".into(),
            scope_kind: "holding".into(),
            person_user_ids: Vec::new(),
            session_id: "session-1".into(),
            branch_slug: None,
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }

    fn reader(user_id: &str, company_id: &str) -> AttachmentReader {
        AttachmentReader::new(
            user_id.to_owned(),
            CompanyId::new(company_id).unwrap(),
            None,
            None,
            NOW + 60_000,
        )
        .unwrap()
    }

    fn authority(
        ports: FakePorts,
        actor: AttachmentDispatchActor,
        lock: FakeLock,
    ) -> PgAttachmentCreateSetAuthority<FakePorts, FakeLock> {
        PgAttachmentCreateSetAuthority::with_leave_lock(
            ports,
            actor,
            Vec::new(),
            Vec::new(),
            Arc::new(UnavailableIntakeReadiness),
            lock,
        )
        .with_clock(Arc::new(|| NOW))
    }

    fn business_code(error: PgTransactionError<BusinessError>) -> &'static str {
        match error {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(_) => panic!("business refusal expected"),
        }
    }

    #[tokio::test]
    async fn intake_probe_masking_and_unavailable_match_portal_semantics() {
        let ready: AttachmentIntakeProbe = Arc::new(|_| AttachmentIntakeReadiness {
            enabled: true,
            ready: true,
            preview_ready: true,
        });
        let port = ProbeIntakeReadiness(ready);
        let on = port.readiness(true).await.unwrap();
        assert_eq!(
            on,
            AttachmentIntakeReadiness {
                enabled: true,
                ready: true,
                preview_ready: true
            }
        );
        let off = port.readiness(false).await.unwrap();
        assert_eq!(
            off,
            AttachmentIntakeReadiness {
                enabled: false,
                ready: true,
                preview_ready: true
            }
        );

        let down = UnavailableIntakeReadiness;
        for effective in [true, false] {
            let verdict = down.readiness(effective).await.unwrap();
            assert!(!verdict.ready && !verdict.preview_ready, "{verdict:?}");
            assert_eq!(verdict.enabled, effective, "{verdict:?}");
        }
    }

    #[test]
    fn scope_projection_refuses_cross_company_and_bad_version() {
        let scope = DispatchedAttachmentScope {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            version: 4,
            editable: true,
        };
        let projected = scope_of(scope.clone(), "company-1").unwrap();
        assert_eq!(projected.version, 4);
        assert_eq!(projected.branch_id.as_deref(), Some("branch-1"));

        let error = scope_of(scope.clone(), "company-2").unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_CROSS_COMPANY");

        let stale = DispatchedAttachmentScope {
            version: 0,
            ..scope
        };
        let error = scope_of(stale, "company-1").unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_READ_CHANGED");
    }

    #[test]
    fn leave_scope_check_uses_retained_changed_message() {
        let reader = reader("staff-1", "company-1");
        let scope = AttachmentTargetScope {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            version: 7,
        };
        assert!(leave_scope_check(&scope, &reader, 7).is_ok());

        let error = leave_scope_check(&scope, &reader, 3).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_TARGET_CHANGED");
        assert_eq!(
            error.message,
            "The leave request changed. Refresh before changing its evidence."
        );

        let foreign = AttachmentTargetScope {
            company_id: CompanyId::new("company-2").unwrap(),
            ..scope
        };
        let error = leave_scope_check(&foreign, &reader, 7).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_CROSS_COMPANY");
    }

    #[test]
    fn reader_must_match_dispatch_actor() {
        let auth = authority(
            FakePorts::default(),
            staff_actor(),
            FakeLock {
                locked: true,
                calls: Arc::new(Mutex::new(0)),
            },
        );
        assert!(auth.require_reader(&reader("staff-1", "company-1")).is_ok());
        assert_eq!(
            auth.require_reader(&reader("staff-2", "company-1"))
                .unwrap_err()
                .code,
            "ATTACHMENT_ACTOR_INVALID"
        );
        assert_eq!(
            auth.require_reader(&reader("staff-1", "company-2"))
                .unwrap_err()
                .code,
            "ATTACHMENT_ACTOR_INVALID"
        );
    }

    #[test]
    fn leave_lock_sql_binds_id_then_company_for_update() {
        assert_eq!(SQL_LEAVE_ROW_LOCK.matches('$').count(), 2);
        assert!(SQL_LEAVE_ROW_LOCK.contains("id=$1"));
        assert!(SQL_LEAVE_ROW_LOCK.contains("company_id=$2"));
        assert!(SQL_LEAVE_ROW_LOCK.ends_with("FOR UPDATE"));
    }

    #[tokio::test]
    async fn dispatcher_authorize_and_leave_lock_against_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();

            // Synthetic portal target: read+write scopes pass through
            // the dispatcher untouched; the current-assignment port is
            // never consulted.
            let ports = FakePorts {
                binding: FakeBinding {
                    row: Some(PortalBindingFacts {
                        company_id: "company-1".into(),
                        branch_id: Some("branch-1".into()),
                        department_id: Some("dept-1".into()),
                        version: 4,
                    }),
                },
                ..FakePorts::default()
            };
            let current_calls = ports.current.calls.clone();
            let customer = AttachmentDispatchActor {
                user_id: "customer-1".into(),
                company_id: "company-1".into(),
                assignment_id: "customer-portal:binding-1".into(),
                role: "external_customer".into(),
                email: "customer@example.test".into(),
                ..staff_actor()
            };
            let auth = authority(
                ports,
                customer,
                FakeLock {
                    locked: true,
                    calls: Arc::new(Mutex::new(0)),
                },
            );
            let customer_reader = reader("customer-1", "company-1");
            let portal_target = AttachmentTarget {
                target_type: PORTAL_TARGET_TYPE,
                target_id: "binding-1",
                purpose_key: PORTAL_PURPOSE_KEY,
                component_kind: PORTAL_COMPONENT_KIND,
            };
            let scope = <_ as AttachmentCreateSetAuthority>::authorize_read(
                &auth,
                &mut connection,
                &customer_reader,
                &portal_target,
            )
            .await
            .unwrap();
            assert_eq!(scope.version, 4);
            assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
            <_ as AttachmentCreateSetAuthority>::authorize_write(
                &auth,
                &mut connection,
                &customer_reader,
                &portal_target,
            )
            .await
            .unwrap();
            assert_eq!(*current_calls.lock().unwrap(), 0);

            // Leave: row lock first, then dispatcher reauthorize at
            // the exact expected version.
            let ports = FakePorts {
                current: FakeCurrent {
                    row: Some(CurrentAssignmentFacts {
                        permissions: Vec::new(),
                        assigned_modules: Vec::new(),
                        role_permissions: Vec::new(),
                    }),
                    calls: Arc::new(Mutex::new(0)),
                },
                leave: FakeLeave {
                    row: Some(LeaveRequestFacts {
                        company_id: "company-1".into(),
                        branch_id: None,
                        department_id: None,
                        version: 7,
                        editable: true,
                    }),
                },
                ..FakePorts::default()
            };
            let staff_reader = reader("staff-1", "company-1");
            let leave_target = AttachmentTarget {
                target_type: "leave_request",
                target_id: "leave-1",
                purpose_key: "medical_certificate",
                component_kind: "record",
            };
            let lock_calls = Arc::new(Mutex::new(0));
            let auth = authority(
                ports.clone(),
                staff_actor(),
                FakeLock {
                    locked: true,
                    calls: lock_calls.clone(),
                },
            );
            let locked = <_ as AttachmentCreateSetAuthority>::lock_leave_mutation(
                &auth,
                &mut connection,
                &staff_reader,
                &leave_target,
                7,
            )
            .await
            .unwrap();
            assert_eq!(locked.unwrap().version, 7);
            assert_eq!(*lock_calls.lock().unwrap(), 1);

            let error = <_ as AttachmentCreateSetAuthority>::lock_leave_mutation(
                &auth,
                &mut connection,
                &staff_reader,
                &leave_target,
                3,
            )
            .await
            .unwrap_err();
            assert_eq!(business_code(error), "ATTACHMENT_TARGET_CHANGED");

            // Missing Leave row: retained 404, dispatcher unreached.
            let auth = authority(
                ports,
                staff_actor(),
                FakeLock {
                    locked: false,
                    calls: Arc::new(Mutex::new(0)),
                },
            );
            let error = <_ as AttachmentCreateSetAuthority>::lock_leave_mutation(
                &auth,
                &mut connection,
                &staff_reader,
                &leave_target,
                7,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "NOT_FOUND");
                    assert_eq!(error.message, "Leave request not found.");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }

            // Non-Leave targets never take the lock or reauthorize.
            let lock_calls = Arc::new(Mutex::new(0));
            let auth = authority(
                FakePorts::default(),
                staff_actor(),
                FakeLock {
                    locked: true,
                    calls: lock_calls.clone(),
                },
            );
            let other = AttachmentTarget {
                target_type: "supplier_bill",
                ..leave_target
            };
            let none = <_ as AttachmentCreateSetAuthority>::lock_leave_mutation(
                &auth,
                &mut connection,
                &staff_reader,
                &other,
                7,
            )
            .await
            .unwrap();
            assert!(none.is_none());
            assert_eq!(*lock_calls.lock().unwrap(), 0);
        })
        .await;
    }

    #[tokio::test]
    async fn link_authority_forwards_to_create_set_authority() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let ports = FakePorts {
                binding: FakeBinding {
                    row: Some(PortalBindingFacts {
                        company_id: "company-1".into(),
                        branch_id: Some("branch-1".into()),
                        department_id: Some("dept-1".into()),
                        version: 4,
                    }),
                },
                ..FakePorts::default()
            };
            let customer = AttachmentDispatchActor {
                user_id: "customer-1".into(),
                company_id: "company-1".into(),
                assignment_id: "customer-portal:binding-1".into(),
                role: "external_customer".into(),
                email: "customer@example.test".into(),
                ..staff_actor()
            };
            let auth = authority(
                ports,
                customer,
                FakeLock {
                    locked: true,
                    calls: Arc::new(Mutex::new(0)),
                },
            );
            let link_auth: &dyn AttachmentLinkAuthority = &auth;
            let customer_reader = reader("customer-1", "company-1");
            let portal_target = AttachmentTarget {
                target_type: PORTAL_TARGET_TYPE,
                target_id: "binding-1",
                purpose_key: PORTAL_PURPOSE_KEY,
                component_kind: PORTAL_COMPONENT_KIND,
            };
            let scope = link_auth
                .authorize_read(&mut connection, &customer_reader, &portal_target)
                .await
                .unwrap();
            assert_eq!(scope.version, 4);
            link_auth
                .authorize_write(&mut connection, &customer_reader, &portal_target)
                .await
                .unwrap();
            let error = link_auth
                .authorize_read(
                    &mut connection,
                    &reader("customer-2", "company-1"),
                    &portal_target,
                )
                .await
                .unwrap_err();
            assert_eq!(business_code(error), "ATTACHMENT_ACTOR_INVALID");

            // The Leave lock forwards through the link trait too.
            let ports = FakePorts {
                current: FakeCurrent {
                    row: Some(CurrentAssignmentFacts {
                        permissions: Vec::new(),
                        assigned_modules: Vec::new(),
                        role_permissions: Vec::new(),
                    }),
                    calls: Arc::new(Mutex::new(0)),
                },
                leave: FakeLeave {
                    row: Some(LeaveRequestFacts {
                        company_id: "company-1".into(),
                        branch_id: None,
                        department_id: None,
                        version: 7,
                        editable: true,
                    }),
                },
                ..FakePorts::default()
            };
            let lock_calls = Arc::new(Mutex::new(0));
            let auth = authority(
                ports,
                staff_actor(),
                FakeLock {
                    locked: true,
                    calls: lock_calls.clone(),
                },
            );
            let link_auth: &dyn AttachmentLinkAuthority = &auth;
            let leave_target = AttachmentTarget {
                target_type: "leave_request",
                target_id: "leave-1",
                purpose_key: "medical_certificate",
                component_kind: "record",
            };
            let locked = link_auth
                .lock_leave_mutation(
                    &mut connection,
                    &reader("staff-1", "company-1"),
                    &leave_target,
                    7,
                )
                .await
                .unwrap();
            assert_eq!(locked.unwrap().version, 7);
            assert_eq!(*lock_calls.lock().unwrap(), 1);
        })
        .await;
    }
}


