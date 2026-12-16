//! People-owned `leave_request` attachment authorization facade for the
//! Files content authority, on the caller's already-open connection.
//!
//! This is the Rust facade for the TypeScript oracle: Files policy
//! (`leave_request` -> `db.leaveAccess`, with `publish` mapped to `read`
//! and `withdraw`/`revoke`/`revoke-history` mapped to `write`) into
//! `assertLeaveAttachmentAccess` (`application/leave-evidence.ts`):
//! purposes `medical_certificate` / `leave_supporting_photo`; `write`
//! requires the requester on a draft/rejected/pending request; `read`
//! and `bind` require the requester, `leave.evidence.read`, a recorded
//! approver decision, or the current approver (pending step), with
//! `bind` additionally requiring the current approver. The existing
//! application guard `assert_leave_attachment_access` encodes the same
//! decision but needs a full `LeaveCommandRepository` plus a
//! `LeaveApprovalPort`; this facade exposes the identical decision on a
//! bare `&mut PgConnection` for composition.
//!
//! No leave-row SQL is duplicated: the target row is read through the
//! existing owner plan `PgLeaveReader::leave_row` (`adapters/leave.rs`).
//! That plan's visibility bind is passed `evidence_reader = true` so it
//! returns the company-scoped target facts exactly like the TS target
//! read (`RD_LEAVE_EVIDENCE_TARGET`, id + company only); authorization
//! is then decided purely from the proven row (`decide_*`), so a
//! stranger gets Forbidden, not the row. Approval facts come from the
//! narrow `LeaveAttachmentApprovalPort`: any existing
//! `LeaveApprovalPort` adapts onto it (blanket impl below), and
//! `PgLeaveAttachmentApproval` is the owner-local PG impl (recorded
//! decision = the Workflow `wf_native_leave_evidence_decision`
//! statement; current approver = latest pending instance's pending
//! current step naming this actor, not blocked, not self-approval).
//! The full Workflow approval view (active assignment scope,
//! required-role workflow permission, department/HR policy-step
//! eligibility, override chain) stays with a composition-supplied
//! `LeaveApprovalPort`; the PG impl proves only the named-step facts.
//! Fresh assignment authority likewise stays a composition duty: this
//! facade only rechecks the supplied actor (`require_current`).
//!
//! The caller connection must be in a transaction, as for the other
//! People owner reads; no transaction is opened or committed here.
use crate::adapters::leave::PgLeaveReader;
use crate::application::leave::{LeaveApprovalPort, LeaveCommandFuture};
use crate::domain::leave::{
    LEAVE_APPROVAL_RECORD_TYPE, LEAVE_EVIDENCE_PURPOSES, LeaveAttachmentAccess, LeaveRequestRow,
    has_permission, leave_approval_port_unavailable, leave_attachment_access_error,
    purpose_allowed, require_current,
};
use crate::domain::workforce::WorkforceCommandActor;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Contract version of this attachment-access facade.
pub const CONTRACT_VERSION: &str = "people-payroll.leave-attachment-read.v1";

/// Files target type for leave evidence.
pub const TARGET_TYPE: &str = "leave_request";

/// Purposes registered for `leave_request` attachments (Files policy
/// registry; both `record` and `action` component kinds). Re-exported
/// from the domain constant so the guard and this facade cannot drift.
pub const PURPOSES: &[&str] = &LEAVE_EVIDENCE_PURPOSES;

/// Registered Files component kinds for every leave purpose.
pub const COMPONENT_KINDS: &[&str] = &["record", "action"];

/// The leave-evidence operation, mirroring the Files `leaveAccess`
/// input. Composition maps the wider Files operations onto this:
/// `publish` -> `Read`; `withdraw` / `revoke` / `revoke-history` ->
/// `Write`; `read` / `write` / `bind` pass through.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeaveAttachmentOperation {
    Read,
    Write,
    Bind,
}

impl LeaveAttachmentOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Bind => "bind",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            _ => None,
        }
    }
}

/// Exact `leave_requests` facts proven for one evidence access, plus
/// the derived requester/editable/evidence-reader and approval facts
/// the decision consumed. `version` is the request version the Files
/// scope must carry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveAttachmentAccessFacts {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub state: String,
    pub version: i64,
    pub created_by: String,
    pub requester: bool,
    pub editable: bool,
    pub evidence_reader: bool,
    pub recorded_decision: bool,
    pub current_approver: bool,
}

impl LeaveAttachmentAccessFacts {
    /// The Files target scope (`AttachmentTargetScope` shape) proven
    /// by this facade, identical to the existing guard's result.
    pub fn access(&self) -> LeaveAttachmentAccess {
        LeaveAttachmentAccess {
            company_id: self.company_id.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            version: self.version,
            editable: self.editable,
        }
    }
}

/// Narrow approval-fact port for this facade: only the two facts the
/// leave-evidence decision consumes. Composition may supply any
/// `LeaveApprovalPort` (blanket impl below) or the PG impl.
pub trait LeaveAttachmentApprovalPort: Send {
    /// Whether this actor already recorded an approve/reject/override
    /// decision on the request (Workflow-owned rows).
    fn recorded_decision<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        request_id: &'a str,
        user_id: &'a str,
    ) -> LeaveCommandFuture<'a, bool, Error>;

    /// Whether this actor is the current eligible approver. The
    /// facade only asks while the request is `pending_approval`,
    /// mirroring the TS oracle.
    fn current_approver<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        request_id: &'a str,
        actor: &'a WorkforceCommandActor,
    ) -> LeaveCommandFuture<'a, bool, Error>;
}

/// Fail-closed facts: no recorded decision, never current approver.
/// Reading still succeeds for requester / evidence-reader actors;
/// `bind` always fails closed under this port.
pub struct NoLeaveAttachmentApprovalPort;

impl LeaveAttachmentApprovalPort for NoLeaveAttachmentApprovalPort {
    fn recorded_decision<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _company_id: &'a str,
        _request_id: &'a str,
        _user_id: &'a str,
    ) -> LeaveCommandFuture<'a, bool, Error> {
        Box::pin(async { Ok(false) })
    }

    fn current_approver<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _company_id: &'a str,
        _request_id: &'a str,
        _actor: &'a WorkforceCommandActor,
    ) -> LeaveCommandFuture<'a, bool, Error> {
        Box::pin(async { Ok(false) })
    }
}

/// Adapter onto the existing full approval port: the current-approver
/// fact is the Workflow view's `can_decide || can_override`.
impl<A: LeaveApprovalPort> LeaveAttachmentApprovalPort for A {
    fn recorded_decision<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        request_id: &'a str,
        user_id: &'a str,
    ) -> LeaveCommandFuture<'a, bool, Error> {
        Box::pin(async move {
            self.recorded_decision(unit, company_id, request_id, user_id)
                .await
                .map_err(Error::from)
        })
    }

    fn current_approver<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        _company_id: &'a str,
        request_id: &'a str,
        actor: &'a WorkforceCommandActor,
    ) -> LeaveCommandFuture<'a, bool, Error> {
        Box::pin(async move {
            let view = self
                .view(unit, LEAVE_APPROVAL_RECORD_TYPE, request_id, actor)
                .await
                .map_err(Error::from)?;
            Ok(view.is_some_and(|view| view.can_decide || view.can_override))
        })
    }
}

/// PG impl of the narrow facts on the caller's connection. Recorded
/// decision replays the Workflow-owned
/// `wf_native_leave_evidence_decision` statement
/// (`modules/workflow/server/src/domain/workflow_wave3.rs`); current
/// approver reads the latest `leave` instance's current step. A
/// missing connection is the unavailable-port error, never a silent
/// `false`. Full view eligibility (active scope, required role,
/// policy-step and override rules) is not re-derived here.
pub struct PgLeaveAttachmentApproval;

const RECORDED_DECISION_SQL: &str = "SELECT 1 FROM approval_instances instance \
     JOIN approval_decisions decision ON decision.instance_id=instance.id \
     WHERE instance.company_id=$1 AND instance.record_type='leave' AND instance.record_id=$2 \
     AND decision.action IN ('approve','reject','override') \
     AND iam_same_person(decision.actor_user_id,$3,instance.company_id) LIMIT 1";

const CURRENT_APPROVER_SQL: &str = "SELECT 1 FROM approval_instances i \
     JOIN approval_steps s ON s.instance_id=i.id AND s.ordinal=i.current_step \
     WHERE i.id=(SELECT id FROM approval_instances \
       WHERE record_type='leave' AND record_id=$2 AND company_id=$1 \
       ORDER BY insertion_order DESC LIMIT 1) \
     AND i.state='pending' AND i.blocked_reason IS NULL AND s.state='pending' \
     AND COALESCE(iam_same_person(s.approver_user_id,$3,i.company_id),false) \
     AND NOT COALESCE(iam_same_person(i.requester_user_id,$3,i.company_id),false) \
     AND (i.assignee_user_id IS NULL \
       OR NOT COALESCE(iam_same_person(i.assignee_user_id,$3,i.company_id),false))";

impl LeaveAttachmentApprovalPort for PgLeaveAttachmentApproval {
    fn recorded_decision<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        request_id: &'a str,
        user_id: &'a str,
    ) -> LeaveCommandFuture<'a, bool, Error> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(leave_approval_port_unavailable()));
            };
            let row = sqlx::query(RECORDED_DECISION_SQL)
                .bind(company_id)
                .bind(request_id)
                .bind(user_id)
                .fetch_optional(connection)
                .await?;
            Ok(row.is_some())
        })
    }

    fn current_approver<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        request_id: &'a str,
        actor: &'a WorkforceCommandActor,
    ) -> LeaveCommandFuture<'a, bool, Error> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(leave_approval_port_unavailable()));
            };
            let row = sqlx::query(CURRENT_APPROVER_SQL)
                .bind(company_id)
                .bind(request_id)
                .bind(actor.user_id.as_str())
                .fetch_optional(connection)
                .await?;
            Ok(row.is_some())
        })
    }
}

/// Whether `purpose` is a registered `leave_request` attachment
/// purpose (the domain guard's exact set).
pub fn is_registered_leave_purpose(purpose: &str) -> bool {
    purpose_allowed(purpose)
}

/// Registered Files component kinds for a leave purpose, if any:
/// both purposes are `record` and `action`.
pub fn registered_leave_component_kinds(purpose: &str) -> Option<&'static [&'static str]> {
    is_registered_leave_purpose(purpose).then_some(COMPONENT_KINDS)
}

fn purpose_error() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "LEAVE_EVIDENCE_PURPOSE",
        "Choose a supported leave evidence purpose.",
    )
}

/// Pure purpose decision, mirroring the existing guard's order: the
/// supplied actor must be current first (`require_current`), then the
/// purpose must be registered (`LEAVE_EVIDENCE_PURPOSE`).
pub fn authorize_leave_attachment_purpose(
    actor: &WorkforceCommandActor,
    purpose: &str,
    now: TimestampMillis,
) -> Result<(), BusinessError> {
    require_current(actor, now)?;
    if !purpose_allowed(purpose) {
        return Err(purpose_error());
    }
    Ok(())
}

fn editable(actor: &WorkforceCommandActor, row: &LeaveRequestRow) -> bool {
    row.is_requester(&actor.user_id)
        && matches!(
            row.state.as_str(),
            "draft" | "rejected" | "pending_approval"
        )
}

fn facts(
    actor: &WorkforceCommandActor,
    row: &LeaveRequestRow,
    recorded_decision: bool,
    current_approver: bool,
) -> LeaveAttachmentAccessFacts {
    LeaveAttachmentAccessFacts {
        id: row.id.clone(),
        company_id: row.company_id.clone(),
        branch_id: Some(row.branch_id.clone()),
        department_id: row.department_id.clone(),
        state: row.state.clone(),
        version: row.version,
        created_by: row.created_by.clone(),
        requester: row.is_requester(&actor.user_id),
        editable: editable(actor, row),
        evidence_reader: has_permission(actor, "leave.evidence.read"),
        recorded_decision,
        current_approver,
    }
}

/// Pure read/write/bind decision over a proven target row plus the
/// approval facts — the exact oracle of `assert_leave_attachment_access`
/// and TS `assertLeaveAttachmentAccess`, shared by every caller:
///
/// * `write`: requester-only while draft/rejected/pending, else
///   Forbidden `LEAVE_EVIDENCE_REQUESTER_REQUIRED`;
/// * `read`/`bind`: requester, evidence reader, recorded decision or
///   current approver, else Forbidden `LEAVE_EVIDENCE_FORBIDDEN`;
///   `bind` additionally requires the current approver, else Forbidden
///   `CURRENT_APPROVER_REQUIRED`.
#[allow(clippy::too_many_arguments)]
pub fn decide_leave_attachment_access(
    actor: &WorkforceCommandActor,
    row: &LeaveRequestRow,
    purpose: &str,
    operation: LeaveAttachmentOperation,
    recorded_decision: bool,
    current_approver: bool,
    now: TimestampMillis,
) -> Result<LeaveAttachmentAccessFacts, BusinessError> {
    authorize_leave_attachment_purpose(actor, purpose, now)?;
    let proven = facts(actor, row, recorded_decision, current_approver);
    if operation == LeaveAttachmentOperation::Write {
        if !proven.editable {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "LEAVE_EVIDENCE_REQUESTER_REQUIRED",
                "Only the requester can add or withdraw leave evidence before final approval.",
            ));
        }
    } else {
        if !(proven.requester
            || proven.evidence_reader
            || proven.recorded_decision
            || proven.current_approver)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "LEAVE_EVIDENCE_FORBIDDEN",
                "Restricted leave evidence is available only to the requester, the current reviewer, recorded decision makers, and authorized HR.",
            ));
        }
        if operation == LeaveAttachmentOperation::Bind && !proven.current_approver {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "CURRENT_APPROVER_REQUIRED",
                "Only the current eligible approver can bind the reviewed leave evidence.",
            ));
        }
    }
    Ok(proven)
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_FILE_READ_CHANGED",
        "The private file routing, evidence or current authority changed while it was being read.",
    )
}

/// Company-scoped target read through the existing owner plan. The
/// plan's evidence-reader bind is the company-scope bypass (see the
/// module docs); the pure decision above is what authorizes the actor.
async fn read_company_target(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    request_id: &str,
) -> Result<LeaveRequestRow, Error> {
    PgLeaveReader::new(connection)
        .leave_row(
            &actor.company_id,
            request_id,
            &actor.user_id,
            true,
            None,
            None,
        )
        .await?
        .ok_or_else(|| Error::Business(leave_attachment_access_error()))
}

/// Authorize one leave-evidence operation on the caller's connection
/// and return the exact proven facts. Approval facts are read through
/// `approval` on the same connection (`read`/`bind` only; `write`
/// never consults approval, mirroring the oracle).
///
/// Failures: expired actor is Conflict `WORK_CONTEXT_CHANGED`;
/// unregistered purpose is InvalidInput `LEAVE_EVIDENCE_PURPOSE`;
/// missing or foreign-company request is NotFound `LEAVE_NOT_FOUND`;
/// decision failures carry the oracle's Forbidden codes above. A
/// caller connection outside a transaction is a Persistence error
/// from the owner reader (`PEOPLE_LEAVE_TRANSACTION_REQUIRED`).
#[allow(clippy::too_many_arguments)]
pub async fn authorize_leave_attachment_access<A: LeaveAttachmentApprovalPort>(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    request_id: &str,
    purpose: &str,
    operation: LeaveAttachmentOperation,
    approval: &mut A,
    now: TimestampMillis,
) -> Result<LeaveAttachmentAccessFacts, Error> {
    authorize_leave_attachment_purpose(actor, purpose, now)?;
    let row = read_company_target(connection, actor, request_id).await?;
    let (recorded_decision, current_approver) = if operation == LeaveAttachmentOperation::Write {
        (false, false)
    } else {
        let recorded_decision = approval
            .recorded_decision(
                Some(&mut *connection),
                actor.company_id.as_str(),
                &row.id,
                &actor.user_id,
            )
            .await?;
        let current_approver = if row.state == "pending_approval" {
            approval
                .current_approver(
                    Some(&mut *connection),
                    actor.company_id.as_str(),
                    &row.id,
                    actor,
                )
                .await?
        } else {
            false
        };
        (recorded_decision, current_approver)
    };
    let proven = decide_leave_attachment_access(
        actor,
        &row,
        purpose,
        operation,
        recorded_decision,
        current_approver,
        now,
    )?;
    if proven.company_id != actor.company_id.as_str() {
        return Err(Error::Business(leave_attachment_access_error()));
    }
    Ok(proven)
}

/// Convenience form of `authorize_leave_attachment_access` with the
/// PG approval impl — the bare-connection binding for composition:
/// `authorize_leave_attachment_access_pg(connection, actor, id,
/// purpose, operation, now)`.
pub async fn authorize_leave_attachment_access_pg(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    request_id: &str,
    purpose: &str,
    operation: LeaveAttachmentOperation,
    now: TimestampMillis,
) -> Result<LeaveAttachmentAccessFacts, Error> {
    authorize_leave_attachment_access(
        connection,
        actor,
        request_id,
        purpose,
        operation,
        &mut PgLeaveAttachmentApproval,
        now,
    )
    .await
}

/// Revalidate `facts` on the caller's connection after deferred
/// effects, before commit: the re-decided facts (row plus approval
/// facts for `operation`) must still be exactly the proven tuple. Any
/// drift, including the row leaving the company, fails with Conflict
/// `ATTACHMENT_FILE_READ_CHANGED`.
#[allow(clippy::too_many_arguments)]
pub async fn require_leave_attachment_access_current<A: LeaveAttachmentApprovalPort>(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    facts: &LeaveAttachmentAccessFacts,
    purpose: &str,
    operation: LeaveAttachmentOperation,
    approval: &mut A,
    now: TimestampMillis,
) -> Result<(), Error> {
    let current = authorize_leave_attachment_access(
        connection, actor, &facts.id, purpose, operation, approval, now,
    )
    .await
    .map_err(|_| Error::Business(changed()))?;
    // Equality over the whole proven tuple (row facts plus the
    // approval facts the decision consumed) is the drift check.
    if current != *facts {
        return Err(Error::Business(changed()));
    }
    Ok(())
}

/// Convenience form of `require_leave_attachment_access_current` with
/// the PG approval impl.
#[allow(clippy::too_many_arguments)]
pub async fn require_leave_attachment_access_current_pg(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    facts: &LeaveAttachmentAccessFacts,
    purpose: &str,
    operation: LeaveAttachmentOperation,
    now: TimestampMillis,
) -> Result<(), Error> {
    require_leave_attachment_access_current(
        connection,
        actor,
        facts,
        purpose,
        operation,
        &mut PgLeaveAttachmentApproval,
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(user: &str, permissions: &[&str]) -> WorkforceCommandActor {
        WorkforceCommandActor {
            user_id: user.into(),
            holding_id: HoldingId::new("holding").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment".into(),
            role: "employee".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            work_context: "a".repeat(64),
            expires_at: NOW.get() + 100_000,
            beta: true,
        }
    }

    fn owner() -> WorkforceCommandActor {
        actor("owner", &["leave.self"])
    }

    fn pending() -> LeaveRequestRow {
        LeaveRequestRow {
            id: "leave-1".into(),
            number: "LR-1".into(),
            employee_id: "employee".into(),
            company_id: "company".into(),
            branch_id: "branch".into(),
            department_id: Some("department".into()),
            person_id: Some("person".into()),
            engagement_id: Some("engagement".into()),
            start_date: "2026-03-02".into(),
            end_date: Some("2026-03-04".into()),
            days: 3,
            calculated_units: Some(3.0),
            handover_note: "Handover".into(),
            leave_type_id: Some("type".into()),
            leave_type_name: Some("Annual".into()),
            policy_version_id: Some("policy".into()),
            state: "pending_approval".into(),
            version: 2,
            created_by: "owner".into(),
            prepared_by: None,
            decided_by: None,
            decision_note: None,
            cancellation_state: None,
            evidence_policy_snapshot: None,
            evidence_due_at: None,
            evidence_version: 0,
            submitted_at: None,
            created_at: NOW.get(),
            updated_at: NOW.get(),
        }
    }

    fn decide(
        actor: &WorkforceCommandActor,
        row: &LeaveRequestRow,
        operation: LeaveAttachmentOperation,
        recorded: bool,
        current: bool,
    ) -> Result<LeaveAttachmentAccessFacts, BusinessError> {
        decide_leave_attachment_access(
            actor,
            row,
            "medical_certificate",
            operation,
            recorded,
            current,
            NOW,
        )
    }

    #[test]
    fn purposes_are_exactly_the_registered_set() {
        assert_eq!(PURPOSES, &["medical_certificate", "leave_supporting_photo"]);
        for purpose in PURPOSES {
            assert!(is_registered_leave_purpose(purpose), "{purpose}");
            assert_eq!(
                registered_leave_component_kinds(purpose),
                Some(COMPONENT_KINDS)
            );
            assert!(authorize_leave_attachment_purpose(&owner(), purpose, NOW).is_ok());
        }
        for purpose in ["evidence", "receipt", "payment_slip", "medical-certificate"] {
            assert!(!is_registered_leave_purpose(purpose), "{purpose}");
            assert_eq!(registered_leave_component_kinds(purpose), None);
            let error = authorize_leave_attachment_purpose(&owner(), purpose, NOW).unwrap_err();
            assert_eq!(error.code, "LEAVE_EVIDENCE_PURPOSE", "{purpose}");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        // Legacy `evidence` is a manifest alias, never a purpose key.
        assert_eq!(TARGET_TYPE, "leave_request");
        assert_eq!(
            LeaveAttachmentOperation::parse("bind"),
            Some(LeaveAttachmentOperation::Bind)
        );
        assert_eq!(LeaveAttachmentOperation::parse("publish"), None);
    }

    #[test]
    fn purpose_is_checked_after_current_actor() {
        let mut expired = owner();
        expired.expires_at = NOW.get();
        let error =
            authorize_leave_attachment_purpose(&expired, "medical_certificate", NOW).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        let error = authorize_leave_attachment_purpose(&expired, "receipt", NOW).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn owner_reads_writes_and_facts_are_exact() {
        let proven = decide(
            &owner(),
            &pending(),
            LeaveAttachmentOperation::Read,
            false,
            false,
        )
        .unwrap();
        assert_eq!(proven.id, "leave-1");
        assert_eq!(proven.company_id, "company");
        assert_eq!(proven.branch_id.as_deref(), Some("branch"));
        assert_eq!(proven.department_id.as_deref(), Some("department"));
        assert_eq!(proven.state, "pending_approval");
        assert_eq!(proven.version, 2);
        assert_eq!(proven.created_by, "owner");
        assert!(proven.requester && proven.editable && !proven.evidence_reader);
        assert!(!proven.recorded_decision && !proven.current_approver);
        let scope = proven.access();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.version, 2);
        assert!(scope.editable);
        assert!(
            decide(
                &owner(),
                &pending(),
                LeaveAttachmentOperation::Write,
                false,
                false
            )
            .is_ok()
        );
        // The requester alone cannot bind: bind is current-approver only.
        let error = decide(
            &owner(),
            &pending(),
            LeaveAttachmentOperation::Bind,
            false,
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, "CURRENT_APPROVER_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn write_is_requester_only_and_state_bound() {
        let approver = actor("approver", &["leave.self"]);
        let error = decide(
            &approver,
            &pending(),
            LeaveAttachmentOperation::Write,
            false,
            true,
        )
        .unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_REQUESTER_REQUIRED");
        // Even the requester cannot write after final approval.
        let mut approved = pending();
        approved.state = "approved".into();
        let error = decide(
            &owner(),
            &approved,
            LeaveAttachmentOperation::Write,
            false,
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_REQUESTER_REQUIRED");
        // …but can still read the approved request's evidence.
        assert!(
            decide(
                &owner(),
                &approved,
                LeaveAttachmentOperation::Read,
                false,
                false
            )
            .is_ok()
        );
        // Draft and rejected stay editable; cancelled does not.
        for (state, allowed) in [("draft", true), ("rejected", true), ("cancelled", false)] {
            let mut row = pending();
            row.state = state.into();
            assert_eq!(
                decide(
                    &owner(),
                    &row,
                    LeaveAttachmentOperation::Write,
                    false,
                    false
                )
                .is_ok(),
                allowed,
                "{state}"
            );
        }
    }

    #[test]
    fn approver_reads_and_binds_but_stranger_is_forbidden() {
        let approver = actor("approver", &["leave.self"]);
        let read = decide(
            &approver,
            &pending(),
            LeaveAttachmentOperation::Read,
            false,
            true,
        )
        .unwrap();
        assert!(read.current_approver && !read.requester && !read.editable);
        assert!(
            decide(
                &approver,
                &pending(),
                LeaveAttachmentOperation::Bind,
                false,
                true
            )
            .is_ok()
        );
        let stranger = actor("stranger", &["leave.self"]);
        for operation in [
            LeaveAttachmentOperation::Read,
            LeaveAttachmentOperation::Bind,
        ] {
            let error = decide(&stranger, &pending(), operation, false, false).unwrap_err();
            assert_eq!(error.code, "LEAVE_EVIDENCE_FORBIDDEN", "{operation:?}");
        }
    }

    #[test]
    fn evidence_reader_and_recorded_decision_read_but_do_not_bind() {
        let hr = actor("hr", &["leave.evidence.read"]);
        let proven = decide(
            &hr,
            &pending(),
            LeaveAttachmentOperation::Read,
            false,
            false,
        )
        .unwrap();
        assert!(proven.evidence_reader);
        let error = decide(
            &hr,
            &pending(),
            LeaveAttachmentOperation::Bind,
            false,
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, "CURRENT_APPROVER_REQUIRED");

        let decider = actor("decider", &["leave.self"]);
        let proven = decide(
            &decider,
            &pending(),
            LeaveAttachmentOperation::Read,
            true,
            false,
        )
        .unwrap();
        assert!(proven.recorded_decision);
        let error = decide(
            &decider,
            &pending(),
            LeaveAttachmentOperation::Bind,
            true,
            false,
        )
        .unwrap_err();
        assert_eq!(error.code, "CURRENT_APPROVER_REQUIRED");
    }

    #[test]
    fn both_purposes_decide_identically() {
        for purpose in PURPOSES {
            let proven = decide_leave_attachment_access(
                &owner(),
                &pending(),
                purpose,
                LeaveAttachmentOperation::Read,
                false,
                false,
                NOW,
            )
            .unwrap();
            assert_eq!(proven.version, 2, "{purpose}");
        }
    }

    #[tokio::test]
    async fn pg_approval_port_without_connection_fails_closed() {
        fn code(error: PgTransactionError<BusinessError>) -> &'static str {
            match error {
                PgTransactionError::Business(error) => error.code,
                other => panic!("expected business error, got {other:?}"),
            }
        }
        let mut port = PgLeaveAttachmentApproval;
        let error = port
            .recorded_decision(None, "company", "leave-1", "owner")
            .await
            .unwrap_err();
        assert_eq!(code(error), "LEAVE_APPROVAL_PORT_UNAVAILABLE");
        let mut port = PgLeaveAttachmentApproval;
        let error = port
            .current_approver(None, "company", "leave-1", &owner())
            .await
            .unwrap_err();
        assert_eq!(code(error), "LEAVE_APPROVAL_PORT_UNAVAILABLE");
        // The no-op port answers false without a connection.
        let mut port = NoLeaveAttachmentApprovalPort;
        assert!(
            !port
                .recorded_decision(None, "company", "leave-1", "owner")
                .await
                .unwrap()
        );
    }
}
