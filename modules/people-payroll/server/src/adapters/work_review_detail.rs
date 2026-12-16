//! PostgreSQL detail reads for the Work review people branches
//! (`expense_detail`, `leave_detail`, `leave_evidence`).
//!
//! Standalone owner ports mirroring the Work Projection
//! `WorkIntakeReviewBackend` detail methods field-for-field (this
//! crate deliberately has no work-projection dependency, so the
//! fact structs below are the composition-adaptable 1:1 mirror of
//! `domain::work_intake_review::{ExpenseDetailFact, LeaveDetailFact,
//! AttachmentFact, ApprovalViewFact, ApprovalStepFact}` there; the
//! composition binding copies them across unchanged and supplies
//! the remaining trait branches itself — no branch is faked here).
//!
//! Retained semantics (TS oracle):
//!
//! * expense: `expenseDetail` (`adapters/expenses.ts`) over
//!   `expenseFromDatabase` (`adapters/expense-read.ts`):
//!   `people_payroll_rd_expense_visible_row` visibility, then the
//!   `createCurrentExpenseReader` recheck (shortcut / audit plan /
//!   participant plan / approval `canDecide`); missing, invisible
//!   or no-longer-readable is the single 404 `EXPENSE_NOT_FOUND`.
//!   Decorate follows `createExpenseApprovalFields` /
//!   `createExpenseWorkflowFields` branch-for-branch through the
//!   injected [`ExpenseApprovalPort`] (the `expense_work` decorate
//!   decisions); attachments are the claim v2/v1 registered plans
//!   selected by `attachmentsV2Readable`; `permittedActions` is
//!   `expensePermittedActions` over the decorated row after the
//!   purchased-read presentation (settle-existing zeroing) and the
//!   `nativeExpenseDetail` purchase filter. Legacy approval
//!   initialization writes stay excluded exactly as in
//!   `expense_approval` (read port never writes).
//! * leave: `getLeave` (`application/leave.ts` `createLeaveRead`):
//!   legacy pending warm-up, `people_payroll_rd_leave_request_row`
//!   visibility (participant clauses + `leave.evidence.read`),
//!   missing is 404 `NOT_FOUND`; approval facts from the full
//!   `PgLeaveApprovalFull` port (draft/rejected route-blocked
//!   override and cancellation actions included), steps from the
//!   same retained `approvalView("leave", …)` core.
//! * leave evidence: `getLeaveEvidence` (`application/work.ts`):
//!   `assertLeaveAttachmentAccess(medical_certificate, read)` via
//!   the landed `leave_attachment_read` facade (404 target / 403
//!   `LEAVE_EVIDENCE_FORBIDDEN`), then the Files work-evidence
//!   sets/legacy rows. Those two SELECTs are owned by the Files
//!   native lane-22 reader (`modules/files/.../native_lane_22/
//!   postgres.rs`, byte-identical constants below with provenance);
//!   read-only rollback selects the bound-only variant. The
//!   review assembly maps Forbidden/NotFound to its protected
//!   evidence message, so both refusals propagate unchanged.
//!
//! The caller owns the Holding transaction, the authorized actor
//! projection and the purchase/feature facts in [`DetailScope`];
//! every read runs on the caller's connection and grants nothing.
//! The request `headers` are carried explicitly for 1:1 trait
//! parity: the retained owner reads are cookie-independent (only
//! the review *request* branch consumes the cookie in TS), so the
//! headers are accepted and never consulted here.
use crate::adapters::expense_approval::{PgExpenseApprovalFull, approval_view_value};
use crate::adapters::expense_work::{
    ExpenseApprovalFacts, ExpenseApprovalPort, ExpenseWorkActor, ExpenseWorkPurchase,
    ExpenseWorkSourceRow,
};
use crate::adapters::leave_approval::{PgLeaveApprovalFull, approval_view as leave_approval_view};
use crate::adapters::leave_work::{LeaveApprovalPort, LeaveWorkActor, LeaveWorkSourceRow};
use crate::adapters::native_read_sql::{
    RD_EXPENSE_ATTACHMENTS_CLAIM_CURRENT, RD_EXPENSE_ATTACHMENTS_CLAIM_LEGACY,
    RD_EXPENSE_AUDIT_ASSIGNMENT, RD_EXPENSE_PARTICIPANT, RD_EXPENSE_VISIBLE_ROW,
    RD_LEAVE_REQUEST_LEGACY, RD_LEAVE_REQUEST_ROW, read_statement,
};
use crate::domain::workforce::WorkforceCommandActor;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis,
    UserId,
};
use serde_json::Value;
use sqlx::{Column as _, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Contract version of this detail port.
pub const CONTRACT_VERSION: &str = "people-payroll.work-review-detail.v1";

/// One `ApprovalView.steps` entry (mirror of the Work Projection
/// approval step fact).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ApprovalStepFact {
    pub stage: Option<String>,
    pub authority: String,
    pub approver_name: Option<String>,
    pub state: String,
    pub ordinal: i64,
}

/// The retained `approvalView(kind, id, actor)` projection the
/// review assembly reads. Always present (the retained view is an
/// object even with no instance: empty steps, no current step).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ApprovalViewFact {
    pub steps: Vec<ApprovalStepFact>,
    pub blocked_reason: Option<String>,
    pub current_approver_name: Option<String>,
    pub current_approver_ordinal: Option<i64>,
}

/// One evidence attachment row across the detail ports.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AttachmentFact {
    pub id: String,
    pub original_name: String,
    pub media_type: Option<String>,
    pub bytes: i64,
    pub set_id: Option<String>,
    pub preview_available: bool,
}

/// `expenseDetail` row fields read by the review assembly
/// (mirror of the Work Projection expense detail fact).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExpenseDetailFact {
    pub merchant: Option<String>,
    pub legal_name: Option<String>,
    pub status: String,
    pub version: i64,
    pub business_purpose: Option<String>,
    pub description: Option<String>,
    pub currency: String,
    pub amount_minor: i64,
    pub tax_minor: i64,
    pub expense_date: Option<String>,
    pub request_kind: String,
    pub workflow_stage: String,
    pub attachments: Vec<AttachmentFact>,
    pub approval: Option<ApprovalViewFact>,
    pub permitted_actions: Vec<String>,
}

/// `getLeave` row fields read by the review assembly (mirror of
/// the Work Projection leave detail fact). `requested_units` is
/// pre-rendered with JS `String(...)` semantics.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LeaveDetailFact {
    pub number: String,
    pub created_by: String,
    pub state: String,
    pub version: i64,
    pub handover_note: String,
    pub leave_type_name: Option<String>,
    pub start_date: String,
    pub end_date: Option<String>,
    pub requested_units: String,
    pub cancellation_state: String,
    pub approval: Option<ApprovalViewFact>,
    pub permitted_actions: Vec<String>,
}

/// Authorized actor facts the composition binding projects from
/// the Work context (the retained TS `WorkContext` fields the
/// owner reads bind). `person_user_ids` is `actor.iam.
/// personUserIds` (same-person alias resolution);
/// `work_context`/`expires_at`/`holding_id` feed the landed
/// leave-attachment facade's current-authority recheck.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetailActor {
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub person_user_ids: Vec<String>,
    pub work_context: String,
    pub expires_at: i64,
}

impl DetailActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained `canAccountExpenses`: `expense.read`.
    pub fn can_account(&self) -> bool {
        self.has_permission("expense.read")
    }

    /// Retained `evidenceReader`: `leave.evidence.read`.
    pub fn evidence_reader(&self) -> bool {
        self.has_permission("leave.evidence.read")
    }

    /// JS `samePerson(actor, candidate)` over the alias set.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            candidate == self.user_id || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }

    fn validate(&self) -> Result<(), Error> {
        CompanyId::new(self.company_id.clone()).map_err(Error::from)?;
        UserId::new(self.user_id.clone()).map_err(Error::from)?;
        AssignmentId::new(self.assignment_id.clone()).map_err(Error::from)?;
        if self.role.is_empty() {
            return Err(invalid_actor().into());
        }
        Ok(())
    }

    fn expense_actor(&self) -> ExpenseWorkActor {
        ExpenseWorkActor {
            user_id: self.user_id.clone(),
            company_id: self.company_id.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            permissions: self.permissions.clone(),
        }
    }

    fn leave_actor(&self) -> LeaveWorkActor {
        LeaveWorkActor {
            user_id: self.user_id.clone(),
            company_id: self.company_id.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            permissions: self.permissions.clone(),
        }
    }

    fn command_actor(&self) -> Result<WorkforceCommandActor, Error> {
        Ok(WorkforceCommandActor {
            user_id: self.user_id.clone(),
            holding_id: HoldingId::new(self.holding_id.clone()).map_err(Error::from)?,
            company_id: CompanyId::new(self.company_id.clone()).map_err(Error::from)?,
            branch_id: self
                .branch_id
                .as_deref()
                .map(RecordId::new)
                .transpose()
                .map_err(Error::from)?,
            department_id: self
                .department_id
                .as_deref()
                .map(RecordId::new)
                .transpose()
                .map_err(Error::from)?,
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            permissions: self.permissions.clone(),
            work_context: self.work_context.clone(),
            expires_at: self.expires_at,
            beta: false,
        })
    }
}

/// Composition-resolved facts: the `people.expenses` purchase
/// axes (`None` = enforcement disabled, exactly as
/// `expense_work`) and the Files attachment-feature verdicts the
/// retained adapter reads from the environment.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DetailScope {
    pub purchase: Option<ExpenseWorkPurchase>,
    pub attachments_v2_readable: bool,
    pub attachments_v2_read_only: bool,
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "WORK_REVIEW_DETAIL_ACTOR_INVALID",
        "Use one bounded work review detail context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_REVIEW_DETAIL_UNAVAILABLE",
        "The work review detail read is unavailable.",
    )
}

fn expense_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "EXPENSE_NOT_FOUND",
        "Expense claim not found in your workspace.",
    )
    .into()
}

fn leave_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Leave request not found.",
    )
    .into()
}

/// `?` → `$n` numbering, as in `expense_work::numbered`.
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn flag(value: bool) -> i64 {
    i64::from(value)
}

/// One visible expense row: the [`ExpenseWorkSourceRow`] the
/// decorate ports consume plus the detail-only columns
/// (`version`, `description` when the column exists).
struct ExpenseSource {
    work: ExpenseWorkSourceRow,
    version: i64,
    description: Option<String>,
}

fn claimant_last_index(row: &sqlx::postgres::PgRow) -> Option<usize> {
    row.columns()
        .iter()
        .rposition(|column| column.name() == "claimant_user_id")
}

fn map_expense_source(row: sqlx::postgres::PgRow) -> Result<ExpenseSource, Error> {
    let claimant = match claimant_last_index(&row) {
        Some(index) => row.try_get::<Option<String>, _>(index)?,
        None => row.try_get::<Option<String>, _>("claimant_user_id")?,
    };
    let description = if row
        .columns()
        .iter()
        .any(|column| column.name() == "description")
    {
        row.try_get::<Option<String>, _>("description")?
    } else {
        None
    };
    Ok(ExpenseSource {
        work: ExpenseWorkSourceRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            legal_name: row
                .try_get::<Option<String>, _>("legal_name")?
                .unwrap_or_default(),
            merchant: row.try_get("merchant")?,
            currency: row.try_get("currency")?,
            amount_minor: row.try_get("amount_minor")?,
            tax_minor: row.try_get("tax_minor")?,
            outstanding_minor: row.try_get("outstanding_minor")?,
            status: row.try_get("status")?,
            workflow_version: row.try_get("workflow_version")?,
            workflow_stage: row.try_get("workflow_stage")?,
            created_by: row.try_get("created_by")?,
            prepared_by: row.try_get("prepared_by")?,
            claimant_user_id: claimant,
            approved_by: row.try_get("approved_by")?,
            cancelled_at: row.try_get("cancelled_at")?,
            updated_at: row.try_get("updated_at")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            expense_date: row.try_get("expense_date")?,
            receipt_reference: row.try_get("receipt_reference")?,
            business_purpose: row.try_get("business_purpose")?,
            category_account_id: row.try_get("category_account_id")?,
            request_kind: row.try_get("request_kind")?,
            accounting_json: row
                .try_get("accounting_json")
                .unwrap_or_else(|_| "{}".into()),
        },
        version: row.try_get("version")?,
        description,
    })
}

/// Retained `expensePermittedActions` over the decorated row
/// (`domain/expense-permitted-actions.ts` +
/// `domain/expense-policy.ts`), alias-aware. `can_decide` /
/// `can_post` are the decorated 0/1 flags after purchase zeroing.
fn expense_permitted_actions(
    actor: &DetailActor,
    source: &ExpenseWorkSourceRow,
    status: &str,
    current_approver_id: Option<&str>,
    can_decide: i64,
    can_post: i64,
) -> Vec<String> {
    let may_edit = source.cancelled_at.is_none()
        && matches!(status, "draft" | "rejected")
        && (actor.same_person(Some(&source.created_by))
            || actor.same_person(source.claimant_user_id.as_deref()));
    let may_review = can_decide == 1
        && (source.workflow_version == 2 || actor.same_person(current_approver_id))
        && status == "in_review"
        && !actor.same_person(Some(&source.created_by))
        && !actor.same_person(source.prepared_by.as_deref())
        && !actor.same_person(source.claimant_user_id.as_deref());
    let mut actions = Vec::new();
    if may_edit {
        actions.push("save".into());
        actions.push("submit".into());
    }
    if may_review {
        actions.push("approve".into());
        actions.push("reject".into());
    }
    if can_post == 1 {
        actions.push("post".into());
        actions.push("reject".into());
    }
    if (source.claimant_user_id.as_deref() == Some(actor.user_id.as_str())
        || source.created_by == actor.user_id)
        && matches!(status, "draft" | "rejected" | "in_review")
    {
        actions.push("cancel".into());
    }
    actions
}

/// Parse the retained `approvalView` JSON
/// (`expense_approval::approval_view_value`) into the fact
/// shape. Step `approver_name` there coalesces to the approver
/// id (retained step read), never null.
fn approval_fact_from_json(view: &Value) -> ApprovalViewFact {
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
    let steps = view
        .get("steps")
        .and_then(Value::as_array)
        .map(|steps| {
            steps
                .iter()
                .map(|step| ApprovalStepFact {
                    stage: text(step.get("stage")),
                    authority: text(step.get("authority")).unwrap_or_default(),
                    approver_name: text(step.get("approver_name")),
                    state: text(step.get("state")).unwrap_or_default(),
                    ordinal: step.get("ordinal").and_then(Value::as_i64).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    let current = view.get("currentApprover").filter(|value| !value.is_null());
    ApprovalViewFact {
        steps,
        blocked_reason: text(view.get("blockedReason")),
        current_approver_name: current.and_then(|step| text(step.get("approver_name"))),
        current_approver_ordinal: current
            .and_then(|step| step.get("ordinal").and_then(Value::as_i64)),
    }
}

/// `expenseDetail(actor, id)` core over an injected approval
/// port (composition binds the full Workflow views; see
/// [`expense_detail`] for the owner-local PG binding). The
/// purchase history gate is fail-closed here: the retained
/// purchased-read wrapper refuses before the owner read when the
/// history axis is unpurchased, and its exact commercial error
/// stays composition-owned (module docs).
pub async fn expense_detail_with_port<P: ExpenseApprovalPort>(
    connection: &mut PgConnection,
    actor: &DetailActor,
    scope: &DetailScope,
    _headers: &HeaderMap,
    id: &str,
    now: TimestampMillis,
    port: &mut P,
) -> Result<ExpenseDetailFact, Error> {
    actor.validate()?;
    if let Some(purchase) = scope.purchase {
        if !purchase.history {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PURCHASE_REQUIRED",
                "The purchased People Payroll capability is required.",
            )
            .into());
        }
    }
    let work_actor = actor.expense_actor();
    let statement = read_statement(RD_EXPENSE_VISIBLE_ROW)
        .filter(|statement| statement.bind_count == 17)
        .ok_or_else(unavailable)?;
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    let can_account: i32 = if actor.can_account() { 1 } else { 0 };
    let row = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
        .bind(id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(branch)
        .bind(branch)
        .bind(department)
        .bind(department)
        .bind(can_account)
        .bind(&actor.assignment_id)
        .bind(now.get())
        .bind(now.get())
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(expense_not_found());
    };
    let source = map_expense_source(row)?;
    let work = &source.work;

    // Retained current-reader recheck (createCurrentExpenseReader).
    let shortcut = work.workflow_version != 2
        || work.claimant_user_id.as_deref() == Some(actor.user_id.as_str())
        || work.created_by == actor.user_id
        || work.approved_by.as_deref() == Some(actor.user_id.as_str());
    let mut cached_approval: Option<ExpenseApprovalFacts> = None;
    let readable = if shortcut {
        true
    } else {
        let audit = read_statement(RD_EXPENSE_AUDIT_ASSIGNMENT)
            .filter(|statement| statement.bind_count == 6)
            .ok_or_else(unavailable)?;
        let audit_found = sqlx::query(sqlx::AssertSqlSafe(numbered(audit.sql)))
            .bind(&actor.company_id)
            .bind(&actor.assignment_id)
            .bind(now.get())
            .bind(now.get())
            .bind(work.branch_id.as_deref())
            .bind(work.department_id.as_deref())
            .fetch_optional(&mut *connection)
            .await?
            .is_some();
        if audit_found {
            true
        } else {
            let participant = read_statement(RD_EXPENSE_PARTICIPANT)
                .filter(|statement| statement.bind_count == 3)
                .ok_or_else(unavailable)?;
            let participant_found = sqlx::query(sqlx::AssertSqlSafe(numbered(participant.sql)))
                .bind(&work.id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .fetch_optional(&mut *connection)
                .await?
                .is_some();
            if participant_found {
                true
            } else {
                let facts = port
                    .approval(Some(&mut *connection), &work_actor, work)
                    .await?;
                let can_decide = facts.can_decide;
                cached_approval = Some(facts);
                can_decide
            }
        }
    };
    if !readable {
        return Err(expense_not_found());
    }

    // Retained decorate decisions (createExpenseApprovalFields /
    // createExpenseWorkflowFields), narrowed to the flags the
    // detail fact and permitted actions consume.
    let (status, stage, mut can_decide, mut can_post, current_approver_id) =
        if work.workflow_version == 2
            && matches!(work.status.as_str(), "draft" | "rejected")
            && work.cancelled_at.is_none()
        {
            let _missing = port.requirements(Some(&mut *connection), work).await?;
            (work.status.clone(), work.workflow_stage.clone(), 0, 0, None)
        } else if work.workflow_version == 2 && work.cancelled_at.is_some() {
            (
                "cancelled".to_owned(),
                Some("cancelled".to_owned()),
                0,
                0,
                None,
            )
        } else if work.workflow_version == 2 {
            let approval = match cached_approval.take() {
                Some(facts) => facts,
                None => {
                    port.approval(Some(&mut *connection), &work_actor, work)
                        .await?
                }
            };
            let flow = port.flow(Some(&mut *connection), &work_actor, work).await?;
            if work.workflow_stage.as_deref() == Some("payment") {
                let _payers = port
                    .payers(Some(&mut *connection), &work_actor, work, now)
                    .await?;
            }
            let current = if approval.can_decide {
                Some(actor.user_id.clone())
            } else {
                approval.current_approver_id.clone()
            };
            (
                work.status.clone(),
                work.workflow_stage.clone(),
                flag(approval.can_decide && flow.can_act),
                flag(work.workflow_stage.as_deref() == Some("gl_posting") && flow.can_act),
                current,
            )
        } else {
            let approval = match cached_approval.take() {
                Some(facts) => facts,
                None => {
                    port.approval(Some(&mut *connection), &work_actor, work)
                        .await?
                }
            };
            if matches!(work.status.as_str(), "draft" | "rejected") && work.cancelled_at.is_none() {
                let _blocked = port
                    .department_blocked(Some(&mut *connection), &work_actor, work)
                    .await?;
            }
            (
                if work.cancelled_at.is_some() {
                    "cancelled".to_owned()
                } else {
                    work.status.clone()
                },
                work.workflow_stage.clone(),
                flag(approval.can_decide),
                0,
                approval.current_approver_id.clone(),
            )
        };

    // Purchased-read presentation + nativeExpenseDetail filter.
    if let Some(purchase) = scope.purchase {
        if !purchase.settle_existing {
            can_decide = 0;
            can_post = 0;
        }
    }
    let mut permitted = expense_permitted_actions(
        actor,
        work,
        &status,
        current_approver_id.as_deref(),
        can_decide,
        can_post,
    );
    if let Some(purchase) = scope.purchase {
        permitted.retain(|action| {
            if matches!(action.as_str(), "save" | "submit") {
                purchase.new_work
            } else {
                purchase.settle_existing
            }
        });
    }

    let claim = read_statement(if scope.attachments_v2_readable {
        RD_EXPENSE_ATTACHMENTS_CLAIM_CURRENT
    } else {
        RD_EXPENSE_ATTACHMENTS_CLAIM_LEGACY
    })
    .filter(|statement| statement.bind_count == 1)
    .ok_or_else(unavailable)?;
    let attachment_rows = sqlx::query(sqlx::AssertSqlSafe(numbered(claim.sql)))
        .bind(&work.id)
        .fetch_all(&mut *connection)
        .await?;
    let mut attachments = Vec::with_capacity(attachment_rows.len());
    for row in &attachment_rows {
        attachments.push(AttachmentFact {
            id: row.try_get("id")?,
            original_name: row.try_get("original_name")?,
            media_type: row.try_get("media_type")?,
            bytes: row.try_get::<Option<i64>, _>("bytes")?.unwrap_or(0),
            set_id: None,
            preview_available: false,
        });
    }

    let view = approval_view_value(
        connection,
        &actor.user_id,
        &actor.assignment_id,
        &actor.role,
        &actor.company_id,
        &actor.permissions,
        &work.id,
    )
    .await?;

    Ok(ExpenseDetailFact {
        merchant: work.merchant.clone(),
        legal_name: if work.legal_name.is_empty() {
            None
        } else {
            Some(work.legal_name.clone())
        },
        status,
        version: source.version,
        business_purpose: Some(work.business_purpose.clone()),
        description: source.description.clone(),
        currency: work.currency.clone().unwrap_or_else(|| "null".into()),
        amount_minor: work.amount_minor.unwrap_or(0),
        tax_minor: work.tax_minor,
        expense_date: work.expense_date.clone(),
        request_kind: work.request_kind.clone(),
        workflow_stage: stage.unwrap_or_default(),
        attachments,
        approval: Some(approval_fact_from_json(&view)),
        permitted_actions: permitted,
    })
}

/// `expenseDetail(actor, id)` with the owner-local full PG
/// approval port (narrow flow fallback — composition binds the
/// Workflow flow resolver through the same port for exact
/// flow-fact parity; see `expense_approval` module docs).
pub async fn expense_detail(
    connection: &mut PgConnection,
    actor: &DetailActor,
    scope: &DetailScope,
    headers: &HeaderMap,
    id: &str,
    now: TimestampMillis,
) -> Result<ExpenseDetailFact, Error> {
    let mut port = PgExpenseApprovalFull::with_attachments_v2(
        crate::adapters::expense_approval::NarrowExpenseFlow,
        scope.attachments_v2_readable,
    );
    expense_detail_with_port(connection, actor, scope, headers, id, now, &mut port).await
}

/// Files work-evidence sets read, byte-identical to
/// `EVIDENCE_SETS_SQL` in
/// `modules/files/server/src/adapters/native_lane_22/postgres.rs`
/// (`$1` record id, `$2` company id).
pub const SQL_LEAVE_EVIDENCE_SETS: &str = "\
SELECT link.id,link.set_id,set_row.purpose_key,
             COALESCE(source.original_name,intent.original_name,'Pending file') original_name,
             COALESCE(source.bytes,intent.actual_bytes,intent.declared_bytes) bytes,
             COALESCE(source.detected_media_type,source.media_type,intent.detected_media_type,intent.media_type) media_type,
             source.source_state,link.state link_state,
             (source.preview_object_key IS NOT NULL) preview_available,
             link.created_at
           FROM attachment_sets set_row
           JOIN attachment_links link ON link.set_id=set_row.id
           LEFT JOIN attachments source
             ON source.id=link.attachment_id AND source.company_id=set_row.company_id
           LEFT JOIN upload_intents intent
             ON intent.id=link.upload_intent_id AND intent.company_id=set_row.company_id
           WHERE set_row.target_type='leave_request' AND set_row.target_id=$1
             AND set_row.company_id=$2
             AND (link.attachment_id IS NULL OR source.id IS NOT NULL)
             AND (link.upload_intent_id IS NULL OR intent.id IS NOT NULL)
             AND set_row.state IN ('draft','bound')
             AND link.state IN ('draft','bound')
             
           ORDER BY link.created_at DESC,link.id DESC";

/// Rollback bound-only variant, byte-identical to
/// `EVIDENCE_SETS_READ_ONLY_SQL` ibidem.
pub const SQL_LEAVE_EVIDENCE_SETS_READ_ONLY: &str = "\
SELECT link.id,link.set_id,set_row.purpose_key,
             COALESCE(source.original_name,intent.original_name,'Pending file') original_name,
             COALESCE(source.bytes,intent.actual_bytes,intent.declared_bytes) bytes,
             COALESCE(source.detected_media_type,source.media_type,intent.detected_media_type,intent.media_type) media_type,
             source.source_state,link.state link_state,
             (source.preview_object_key IS NOT NULL) preview_available,
             link.created_at
           FROM attachment_sets set_row
           JOIN attachment_links link ON link.set_id=set_row.id
           LEFT JOIN attachments source
             ON source.id=link.attachment_id AND source.company_id=set_row.company_id
           LEFT JOIN upload_intents intent
             ON intent.id=link.upload_intent_id AND intent.company_id=set_row.company_id
           WHERE set_row.target_type='leave_request' AND set_row.target_id=$1
             AND set_row.company_id=$2
             AND (link.attachment_id IS NULL OR source.id IS NOT NULL)
             AND (link.upload_intent_id IS NULL OR intent.id IS NOT NULL)
             AND set_row.state='bound'
             AND link.state='bound'
             AND source.source_state='available'
           ORDER BY link.created_at DESC,link.id DESC";

/// Legacy attachment evidence read, byte-identical to
/// `LEGACY_EVIDENCE_SQL` ibidem.
pub const SQL_LEAVE_EVIDENCE_LEGACY: &str = "\
SELECT id,NULL::text set_id,purpose purpose_key,original_name,bytes,COALESCE(detected_media_type,media_type) media_type,source_state,'bound' link_state,(preview_object_key IS NOT NULL) preview_available,created_at FROM attachments WHERE owner_type='leave_request' AND owner_id=$1 AND company_id=$2 AND revoked_at IS NULL ORDER BY created_at DESC";

/// One visible leave row (detail columns only).
struct LeaveSource {
    id: String,
    number: String,
    created_by: String,
    state: String,
    version: i64,
    handover_note: String,
    leave_type_name: Option<String>,
    start_date: String,
    end_date: Option<String>,
    days: i64,
    calculated_units: Option<f64>,
    cancellation_state: Option<String>,
    updated_at: i64,
}

fn map_leave_source(row: sqlx::postgres::PgRow) -> Result<LeaveSource, Error> {
    Ok(LeaveSource {
        id: row.try_get("id")?,
        number: row.try_get("number")?,
        created_by: row.try_get("created_by")?,
        state: row.try_get("state")?,
        version: row.try_get("version")?,
        handover_note: row
            .try_get::<Option<String>, _>("handover_note")?
            .unwrap_or_default(),
        leave_type_name: row.try_get("leave_type_name")?,
        start_date: row.try_get("start_date")?,
        end_date: row.try_get("end_date")?,
        days: row.try_get("days")?,
        // NUMERIC in the registered row; read through the
        // float8 cast alias the query wrapper adds.
        calculated_units: row.try_get("calculated_units_f8")?,
        cancellation_state: row.try_get("cancellation_state")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// JS `String(number)` for the bounded unit values involved
/// (integral floats render without a fraction, as in JS).
fn js_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// `getLeave(holdingId, id, actor)` core with the owner-local
/// full PG approval port. The holding id is carried by the
/// actor; the retained `prepare(holdingId)` resource resolution
/// is the caller's transaction, and the legacy warm-up is the
/// read-only owner-local form (no initialization writes — see
/// `leave_approval` module docs).
pub async fn leave_detail(
    connection: &mut PgConnection,
    actor: &DetailActor,
    _scope: &DetailScope,
    _headers: &HeaderMap,
    id: &str,
    _now: TimestampMillis,
) -> Result<LeaveDetailFact, Error> {
    actor.validate()?;
    let work_actor = actor.leave_actor();
    let mut port = PgLeaveApprovalFull::new();

    let legacy = read_statement(RD_LEAVE_REQUEST_LEGACY)
        .filter(|statement| statement.bind_count == 2)
        .ok_or_else(unavailable)?;
    let legacy_row = sqlx::query(sqlx::AssertSqlSafe(numbered(legacy.sql)))
        .bind(id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
    if legacy_row.is_some() {
        port.warm_pending(Some(&mut *connection), &work_actor, id)
            .await?;
    }

    let statement = read_statement(RD_LEAVE_REQUEST_ROW)
        .filter(|statement| statement.bind_count == 9)
        .ok_or_else(unavailable)?;
    // The registered row is executed verbatim as a subquery so
    // the NUMERIC `calculated_units` can be read through a
    // float8 cast (the owner reader's own cast form), binds in
    // retained order.
    let row_sql = format!(
        "SELECT r.*, r.calculated_units::float8 AS calculated_units_f8 FROM ({}) r",
        numbered(statement.sql)
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(row_sql))
        .bind(id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(actor.evidence_reader())
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(leave_not_found());
    };
    let source = map_leave_source(row)?;

    let work_row = LeaveWorkSourceRow {
        id: source.id.clone(),
        number: source.number.clone(),
        state: source.state.clone(),
        start_date: source.start_date.clone(),
        days: source.days,
        handover_note: source.handover_note.clone(),
        created_by: source.created_by.clone(),
        updated_at: source.updated_at,
        cancellation_state: source.cancellation_state.clone(),
    };
    let facts = port
        .leave_view(Some(&mut *connection), &work_actor, &work_row)
        .await?;
    let view = leave_approval_view(connection, &work_actor, "leave", &source.id).await?;
    let blocked_reason = if matches!(source.state.as_str(), "draft" | "rejected") {
        facts.blocked_reason.clone()
    } else {
        view.blocked_reason.clone()
    };

    Ok(LeaveDetailFact {
        number: source.number.clone(),
        created_by: source.created_by.clone(),
        state: source.state.clone(),
        version: source.version,
        handover_note: source.handover_note.clone(),
        leave_type_name: source.leave_type_name.clone(),
        start_date: source.start_date.clone(),
        end_date: source.end_date.clone(),
        requested_units: source
            .calculated_units
            .map(js_number)
            .unwrap_or_else(|| source.days.to_string()),
        cancellation_state: source.cancellation_state.clone().unwrap_or_default(),
        approval: Some(ApprovalViewFact {
            steps: view
                .steps
                .iter()
                .map(|step| ApprovalStepFact {
                    stage: step.stage.clone(),
                    authority: step.authority.clone(),
                    approver_name: step.approver_name.clone(),
                    state: step.state.clone(),
                    ordinal: step.ordinal,
                })
                .collect(),
            blocked_reason,
            current_approver_name: view.current_approver_name.clone(),
            current_approver_ordinal: view.current_ordinal,
        }),
        permitted_actions: facts.permitted_actions,
    })
}

/// `getLeaveEvidence(actor, id)` core: the landed leave
/// attachment access decision (`medical_certificate`, read),
/// then the Files work-evidence sets/legacy rows selected by
/// the scope feature verdicts. Refusals propagate unchanged
/// (404 target / 403 forbidden) for the review assembly's
/// protected-evidence mapping.
pub async fn leave_evidence(
    connection: &mut PgConnection,
    actor: &DetailActor,
    scope: &DetailScope,
    _headers: &HeaderMap,
    id: &str,
    now: TimestampMillis,
) -> Result<Vec<AttachmentFact>, Error> {
    actor.validate()?;
    let command_actor = actor.command_actor()?;
    crate::adapters::leave_attachment_read::authorize_leave_attachment_access_pg(
        connection,
        &command_actor,
        id,
        "medical_certificate",
        crate::adapters::leave_attachment_read::LeaveAttachmentOperation::Read,
        now,
    )
    .await?;
    let sql = if scope.attachments_v2_readable {
        if scope.attachments_v2_read_only {
            SQL_LEAVE_EVIDENCE_SETS_READ_ONLY
        } else {
            SQL_LEAVE_EVIDENCE_SETS
        }
    } else {
        SQL_LEAVE_EVIDENCE_LEGACY
    };
    let rows = sqlx::query(sql)
        .bind(id)
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut facts = Vec::with_capacity(rows.len());
    for row in &rows {
        facts.push(AttachmentFact {
            id: row.try_get("id")?,
            original_name: row.try_get("original_name")?,
            media_type: row.try_get("media_type")?,
            bytes: row.try_get::<Option<i64>, _>("bytes")?.unwrap_or(0),
            set_id: row.try_get("set_id")?,
            preview_available: row.try_get("preview_available")?,
        });
    }
    Ok(facts)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(user: &str, permissions: &[&str]) -> DetailActor {
        DetailActor {
            user_id: user.into(),
            holding_id: "holding".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            assignment_id: format!("a-{user}"),
            role: "employee".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            person_user_ids: Vec::new(),
            work_context: "a".repeat(64),
            expires_at: 9_000_000_000_000,
        }
    }

    fn work_source(status: &str, claimant: Option<&str>) -> ExpenseWorkSourceRow {
        ExpenseWorkSourceRow {
            id: "exp-1".into(),
            company_id: "company".into(),
            legal_name: "Owner User".into(),
            merchant: Some("Cafe".into()),
            currency: Some("THB".into()),
            amount_minor: Some(10_000),
            tax_minor: 700,
            outstanding_minor: None,
            status: status.into(),
            workflow_version: 2,
            workflow_stage: Some("department_approval".into()),
            created_by: "owner-user".into(),
            prepared_by: None,
            claimant_user_id: claimant.map(str::to_owned),
            approved_by: None,
            cancelled_at: None,
            updated_at: 100,
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            expense_date: Some("2026-11-01".into()),
            receipt_reference: Some("R-1".into()),
            business_purpose: "Team books".into(),
            category_account_id: Some("acct-1".into()),
            request_kind: "expense".into(),
            accounting_json: "{}".into(),
        }
    }

    #[test]
    fn permitted_actions_match_retained_policy() {
        let owner = actor("owner-user", &[]);
        let draft = work_source("draft", Some("owner-user"));
        assert_eq!(
            expense_permitted_actions(&owner, &draft, "draft", None, 0, 0),
            ["save", "submit", "cancel"]
        );

        let reviewer = actor("reviewer-user", &[]);
        let in_review = work_source("in_review", Some("owner-user"));
        assert_eq!(
            expense_permitted_actions(&reviewer, &in_review, "in_review", None, 1, 0),
            ["approve", "reject"]
        );
        // Self-review is excluded even when decidable; the
        // claimant cancel clause still applies.
        assert_eq!(
            expense_permitted_actions(&owner, &in_review, "in_review", None, 1, 0),
            ["cancel"]
        );
        // Posting adds post+reject after review actions.
        assert_eq!(
            expense_permitted_actions(&reviewer, &in_review, "in_review", None, 1, 1),
            ["approve", "reject", "post", "reject"]
        );
    }

    #[test]
    fn same_person_uses_alias_set() {
        let mut aliased = actor("main-user", &[]);
        aliased.person_user_ids = vec!["alias-user".into()];
        assert!(aliased.same_person(Some("alias-user")));
        assert!(aliased.same_person(Some("main-user")));
        assert!(!aliased.same_person(Some("other")));
        assert!(!aliased.same_person(None));
    }

    #[test]
    fn js_number_and_approval_json_shapes() {
        assert_eq!(js_number(2.0), "2");
        assert_eq!(js_number(1.5), "1.5");
        assert_eq!(js_number(0.0), "0");
        let view = json!({
            "steps": [{"stage": "department_approval", "authority": "department",
                       "approver_name": "Mgr One", "state": "pending", "ordinal": 0}],
            "blockedReason": null,
            "currentApprover": {"approver_name": "Mgr One", "ordinal": 0},
        });
        let fact = approval_fact_from_json(&view);
        assert_eq!(fact.steps.len(), 1);
        assert_eq!(fact.steps[0].stage.as_deref(), Some("department_approval"));
        assert_eq!(fact.current_approver_name.as_deref(), Some("Mgr One"));
        assert_eq!(fact.current_approver_ordinal, Some(0));
        let empty = approval_fact_from_json(&json!({
            "steps": [], "blockedReason": "No route", "currentApprover": null,
        }));
        assert!(empty.steps.is_empty());
        assert_eq!(empty.blocked_reason.as_deref(), Some("No route"));
        assert_eq!(empty.current_approver_ordinal, None);
    }

    #[test]
    fn evidence_sql_keeps_lane22_scopes() {
        assert!(SQL_LEAVE_EVIDENCE_SETS.contains("set_row.target_type='leave_request'"));
        assert!(SQL_LEAVE_EVIDENCE_SETS.contains("set_row.state IN ('draft','bound')"));
        assert!(SQL_LEAVE_EVIDENCE_SETS_READ_ONLY.contains("source.source_state='available'"));
        assert!(!SQL_LEAVE_EVIDENCE_SETS.contains("source.source_state='available'"));
        assert!(SQL_LEAVE_EVIDENCE_LEGACY.contains("owner_type='leave_request'"));
        assert!(SQL_LEAVE_EVIDENCE_LEGACY.contains("revoked_at IS NULL"));
    }

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-1','department','ops','Operations','company','branch-1');\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-owner','owner-user','company','Owner User','TH','active',1,'system',0,0),\
             ('p-appr','approver-user','company','Approver User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-owner','p-owner','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0),\
             ('e-appr','p-appr','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('company','employee','Employee',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('company','employee',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id) VALUES \
             ('company','owner-user','principal-owner','p-owner'),\
             ('company','approver-user','principal-appr','p-appr');\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-owner-user','owner-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-approver-user','approver-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO employees(id,user_id,company_id,branch_id,display_name,status,created_at,department_id,person_id) VALUES \
             ('emp-1','owner-user','company','branch-1','Owner User','active',0,'dept-1','p-owner');\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','system',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES \
             ('account-1','chart-1','company','5000','Office expenses','expense',0,0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,created_by,prepared_by,status,version,created_at,updated_at,claimant_user_id,branch_id,department_id,workflow_version,workflow_stage,accounting_json) VALUES \
             ('exp-1','company','p-owner','e-owner','2026-02-01','Cafe books','THB',10000,700,'account-1','RCPT-1','Team books','owner-user',NULL,'in_review',3,1,1,'owner-user','branch-1','dept-1',2,'department_approval','{}');\
             INSERT INTO leave_requests(id,number,employee_id,company_id,branch_id,department_id,person_id,engagement_id,start_date,days,calculated_units,state,version,created_by,handover_note,created_at,updated_at) VALUES \
             ('lea-1','LV-1','emp-1','company','branch-1','dept-1','p-owner','e-owner','2026-12-01',3,3,'draft',2,'owner-user','Cover my work',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at,branch_id,department_id) VALUES \
             ('inst-exp','company','expense','exp-1','request',1,'owner-user',NULL,'pending',0,NULL,1,1,1,'branch-1','dept-1'),\
             ('inst-lea','company','leave','lea-1','request',1,'owner-user',NULL,'pending',0,NULL,1,1,1,'branch-1','dept-1');\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-exp','inst-exp',0,'approver-user','named','pending',NULL,NULL,NULL,NULL),\
             ('step-lea','inst-lea',0,'approver-user','named','pending',NULL,NULL,NULL,NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn detail_reads_execute_registered_plans() {
        use sqlx::Connection as _;
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let owner = actor("owner-user", &[]);
            let scope = DetailScope::default();
            let headers = HeaderMap::new();

            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let detail = expense_detail(&mut tx, &owner, &scope, &headers, "exp-1", NOW)
                .await
                .unwrap();
            assert_eq!(detail.status, "in_review");
            assert_eq!(detail.version, 3);
            assert_eq!(detail.currency, "THB");
            assert_eq!(detail.amount_minor, 10_000);
            assert_eq!(detail.tax_minor, 700);
            assert_eq!(detail.permitted_actions, ["cancel"]);
            let approval = detail.approval.expect("retained approval view");
            assert_eq!(approval.steps.len(), 1);
            assert_eq!(approval.steps[0].authority, "named");

            let stranger = actor("stranger-user", &[]);
            let denied = expense_detail(&mut tx, &stranger, &scope, &headers, "exp-1", NOW).await;
            assert!(matches!(
                denied,
                Err(Error::Business(ref error)) if error.code == "EXPENSE_NOT_FOUND"
            ));

            let leave = leave_detail(&mut tx, &owner, &scope, &headers, "lea-1", NOW)
                .await
                .unwrap();
            assert_eq!(leave.number, "LV-1");
            assert_eq!(leave.requested_units, "3");
            assert!(
                leave.permitted_actions.iter().any(|a| a == "save"),
                "{leave:?}"
            );
            let approval = leave.approval.expect("retained approval view");
            assert_eq!(approval.steps.len(), 1);

            let evidence = leave_evidence(&mut tx, &owner, &scope, &headers, "lea-1", NOW)
                .await
                .unwrap();
            assert!(evidence.is_empty());

            let forbidden =
                leave_evidence(&mut tx, &stranger, &scope, &headers, "lea-1", NOW).await;
            assert!(matches!(
                forbidden,
                Err(Error::Business(ref error)) if error.code == "LEAVE_EVIDENCE_FORBIDDEN"
            ));
        })
        .await;
    }
}
