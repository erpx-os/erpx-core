//! Owner-local expense work-rows port for Work Projection F4.
//!
//! Rust port of the retained TypeScript expense work read
//! (`adapters/expense-read.ts` `listExpenses` over
//! `application/expense-reads.ts` + `application/expense-projections.ts`
//! `createCurrentExpenseReader`/`createExpenseApprovalFields`/
//! `createExpenseWorkflowFields`, composed by WP's
//! `application/domain-work.ts` expense branch):
//!
//! * visibility is the registered [`RD_EXPENSE_VISIBLE_LIST`] plan
//!   executed unchanged with the retained scope binds, then the
//!   retained per-row reader filter: legacy rows and rows the actor
//!   claims/creates/approves always read; v2 rows additionally need
//!   the audit-assignment plan, a participant decision, or a
//!   decidable approval — deny-to-empty at the owner level, exactly
//!   as retained;
//! * approval facts (decide/blocked/current approver), flow facts
//!   (can-act/primary/blocker), treasury payers, the organization
//!   department-route blocked reason and the v2 draft requirements
//!   list come through the injected [`ExpenseApprovalPort`],
//!   mirroring the retained `approvalFields` ports. [`PgExpenseApproval`]
//!   is the owner-local PG fallback proving only the narrow facts
//!   (named-step approval state, approved-people + treasury role
//!   users, staff/level/receipt requirement probes);
//!   `super::expense_approval::PgExpenseApprovalFull` is the
//!   full-parity owner-local approval/department/requirements port
//!   (flow facts delegated to its injected flow port — see that
//!   module's binding docs);
//! * purchase: a resolved `people.expenses` fact whose `history`
//!   axis is false returns no rows (the retained purchased-read gate
//!   throws there and the Work snapshot skips 403 owner refusals,
//!   so the native owner read arrives empty, never an error);
//!   `None` is the enforcement-disabled fact and admits, with every
//!   marker unset. The retained presentation post-map then zeroes
//!   the counts when settle-existing is false;
//! * [`expense_work_item`] output is the WP transport row verbatim
//!   (see `work_snapshot_sources::ExpenseWorkRow`): the binding
//!   copies fields across unchanged and applies its own
//!   `expense_items` authority predicates on top.
//!
//! Beta-skip and the production `people_payroll` module gate are
//! Work Projection job-construction concerns; they are not
//! re-decided here.
use crate::adapters::expense_purchased_read::{
    ExpensePresentationFlags, decorate_expense_work_row,
};
use crate::adapters::expense_route::role_user_ids;
use crate::adapters::native_read_sql::{
    RD_EXPENSE_ACTIVE_LEVEL, RD_EXPENSE_ATTACHMENT_V1, RD_EXPENSE_ATTACHMENT_V2,
    RD_EXPENSE_AUDIT_ASSIGNMENT, RD_EXPENSE_PARTICIPANT, RD_EXPENSE_VISIBLE_LIST,
    RD_EXPENSE_WORKFLOW_APPROVED_PEOPLE, read_statement,
};
use crate::adapters::spending_users::SpendingScope;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{Column as _, PgConnection, Row};
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

/// A caller-connection approval future (Workflow binds).
pub type ExpenseApprovalFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// Contract version of this work-rows port.
pub const CONTRACT_VERSION: &str = "people-payroll.expense-work.v1";

/// The WorkItem `type` the retained mapper stamps on every row.
pub const EXPENSE_WORK_TYPE: &str = "expense";

/// The retained visible-list plan executed for the scoped rows
/// (binds: company, viewer×4, assignment, branch×2, department×2,
/// can-account flag, assignment, now, now, assignment, viewer).
pub const EXPENSE_VISIBLE_LIST_KIND: &str = RD_EXPENSE_VISIBLE_LIST;

/// The actor facts the retained owner reads bind, projected by the
/// binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
}

impl ExpenseWorkActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained `canAccountExpenses`: `expense.read`.
    pub fn can_account(&self) -> bool {
        self.has_permission("expense.read")
    }
}

/// The resolved `people.expenses` purchase axes the retained adapter
/// reads (`readPurchasedAccess` + presentation post-map). The
/// binding resolves this fact on the same connection (enforcement
/// mode + current-assignment revalidation + purchased access);
/// `None` means enforcement is disabled: markers stay unset and the
/// counts keep their decorated values, exactly as retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExpenseWorkPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained history gate: a purchase without history contributes no
/// items at all.
pub fn purchase_visible(purchase: Option<&ExpenseWorkPurchase>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "EXPENSE_WORK_ACTOR_INVALID",
        "Use one bounded expense work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_WORK_UNAVAILABLE",
        "The expense work rows are unavailable.",
    )
}

fn bounded_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn stamp_ok(value: i64) -> bool {
    (0..=MAX_SAFE).contains(&value)
}

/// One raw expense row as projected by the visible-list plan,
/// before per-row decorate/facts application. Only the columns the
/// retained reader/decorate/mapping read are retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseWorkSourceRow {
    pub id: String,
    pub company_id: String,
    pub legal_name: String,
    pub merchant: Option<String>,
    pub currency: Option<String>,
    pub amount_minor: Option<i64>,
    pub tax_minor: i64,
    pub outstanding_minor: Option<i64>,
    pub status: String,
    pub workflow_version: i64,
    pub workflow_stage: Option<String>,
    pub created_by: String,
    pub prepared_by: Option<String>,
    pub claimant_user_id: Option<String>,
    pub approved_by: Option<String>,
    pub cancelled_at: Option<i64>,
    pub updated_at: i64,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub expense_date: Option<String>,
    pub receipt_reference: Option<String>,
    pub business_purpose: String,
    pub category_account_id: Option<String>,
    pub request_kind: String,
    pub accounting_json: String,
}

impl ExpenseWorkSourceRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = bounded_text(&self.id)
            && bounded_text(&self.legal_name)
            && matches!(
                self.status.as_str(),
                "draft"
                    | "rejected"
                    | "in_review"
                    | "approved"
                    | "posted"
                    | "reimbursed"
                    | "cancelled"
            )
            && matches!(self.workflow_version, 1 | 2)
            && stamp_ok(self.updated_at)
            && stamp_ok(self.tax_minor)
            && self
                .amount_minor
                .is_none_or(|value| (-MAX_SAFE..=MAX_SAFE).contains(&value))
            && self
                .outstanding_minor
                .is_none_or(|value| (-MAX_SAFE..=MAX_SAFE).contains(&value));
        if valid { Ok(()) } else { Err(unavailable()) }
    }
}

/// The decorated output row: exactly the WP transport shape
/// (`work_snapshot_sources::ExpenseWorkRow`), field for field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseWorkRow {
    pub id: String,
    pub legal_name: String,
    pub merchant: Option<String>,
    pub currency: Option<String>,
    pub amount_minor: Option<i64>,
    pub tax_minor: i64,
    pub outstanding_minor: Option<i64>,
    pub status: String,
    pub workflow_version: i64,
    pub workflow_stage: Option<String>,
    pub created_by: String,
    pub prepared_by: Option<String>,
    pub claimant_user_id: Option<String>,
    pub approved_by: Option<String>,
    pub cancelled_at: Option<i64>,
    pub current_approver_id: Option<String>,
    pub can_decide: i64,
    pub can_post: i64,
    pub can_pay: i64,
    pub approval_blocked_reason: Option<String>,
    pub expense_purchase_new_work: Option<i64>,
    pub expense_purchase_settle_existing: Option<i64>,
    pub updated_at: i64,
}

/// The narrow approval facts the retained decorate consumes from
/// `approvalView('expense', id, actor)`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExpenseApprovalFacts {
    pub can_decide: bool,
    pub blocked_reason: Option<String>,
    pub current_approver_id: Option<String>,
}

impl ExpenseApprovalFacts {
    pub const NONE: Self = Self {
        can_decide: false,
        blocked_reason: None,
        current_approver_id: None,
    };
}

/// The narrow flow facts the retained workflow-fields projection
/// consumes from the native flow reader.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExpenseFlowFact {
    pub can_act: bool,
    pub primary_name: Option<String>,
    pub blocker: Option<String>,
}

impl ExpenseFlowFact {
    pub const NONE: Self = Self {
        can_act: false,
        primary_name: None,
        blocker: None,
    };
}

/// Approval/flow/payers/requirements port for one expense row on the
/// caller's connection. Composition binds the full retained views
/// (Workflow `approvalView` + native flow reader, organization
/// department route, operations staff read, files attachment
/// feature) for exact retained parity; [`PgExpenseApproval`] is the
/// owner-local narrow fallback and [`NoExpenseApprovalPort`] fails
/// loud so an unbound composition degrades the source instead of
/// mis-presenting rows.
pub trait ExpenseApprovalPort: Send {
    fn approval<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseApprovalFacts>;
    fn flow<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseFlowFact>;
    fn payers<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
        now: TimestampMillis,
    ) -> ExpenseApprovalFuture<'a, Vec<String>>;
    fn department_blocked<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, Option<String>>;
    fn requirements<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, Vec<String>>;
}

/// Fail-loud approval port for unbound compositions.
pub struct NoExpenseApprovalPort;

macro_rules! unavailable_port {
    () => {
        Box::pin(async move {
            Err(Error::from(BusinessError::new(
                FailureKind::Unavailable,
                "EXPENSE_WORK_APPROVAL_PORT_UNAVAILABLE",
                "The expense approval view is unavailable.",
            )))
        })
    };
}

impl ExpenseApprovalPort for NoExpenseApprovalPort {
    fn approval<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a ExpenseWorkActor,
        _row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseApprovalFacts> {
        unavailable_port!()
    }
    fn flow<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a ExpenseWorkActor,
        _row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseFlowFact> {
        unavailable_port!()
    }
    fn payers<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a ExpenseWorkActor,
        _row: &'a ExpenseWorkSourceRow,
        _now: TimestampMillis,
    ) -> ExpenseApprovalFuture<'a, Vec<String>> {
        unavailable_port!()
    }
    fn department_blocked<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a ExpenseWorkActor,
        _row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, Option<String>> {
        unavailable_port!()
    }
    fn requirements<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, Vec<String>> {
        unavailable_port!()
    }
}

const APPROVAL_SQL: &str = "SELECT i.state instance_state,i.phase,i.blocked_reason,s.state step_state,s.approver_user_id approver_id,p.legal_name approver_name,COALESCE(iam_same_person(s.approver_user_id,$3,i.company_id),false) is_approver,COALESCE(iam_same_person(i.requester_user_id,$3,i.company_id),false) is_requester,COALESCE(iam_same_person(i.assignee_user_id,$3,i.company_id),false) is_assignee,EXISTS(SELECT 1 FROM erpx_json_each(COALESCE(s.approver_pool_json,'[]')) pool_member WHERE COALESCE(iam_same_person(pool_member.value,$3,i.company_id),false)) in_pool FROM approval_instances i LEFT JOIN approval_steps s ON s.instance_id=i.id AND s.ordinal=i.current_step LEFT JOIN hr_people p ON p.user_id=s.approver_user_id AND p.company_id=i.company_id AND p.merged_into_id IS NULL WHERE i.record_type='expense' AND i.record_id=$1 AND i.company_id=$2 ORDER BY i.insertion_order DESC LIMIT 1";

fn approval_facts_from_row(
    row: Option<&sqlx::postgres::PgRow>,
) -> Result<ExpenseApprovalFacts, Error> {
    let Some(row) = row else {
        return Ok(ExpenseApprovalFacts::NONE);
    };
    let instance_state: String = row.try_get("instance_state")?;
    let blocked_reason: Option<String> = row.try_get("blocked_reason")?;
    let pending = instance_state == "pending";
    let can_decide = pending
        && blocked_reason.is_none()
        && row.try_get::<Option<String>, _>("step_state")?.as_deref() == Some("pending")
        && (row.try_get::<bool, _>("is_approver")? || row.try_get::<bool, _>("in_pool")?)
        && !row.try_get::<bool, _>("is_assignee")?
        && (row.try_get::<String, _>("phase")? == "completion"
            || !row.try_get::<bool, _>("is_requester")?);
    Ok(ExpenseApprovalFacts {
        can_decide,
        blocked_reason,
        current_approver_id: if pending {
            row.try_get("approver_id")?
        } else {
            None
        },
    })
}

/// Owner-local PG impl of the narrow approval/flow/payer facts.
///
/// `can_decide` proves only the named-step facts (pending instance
/// and step, no blocked reason, actor is the approver or in its
/// pool, not the assignee, not the requester outside the completion
/// phase) — the same narrowing the overtime PG port documents. The
/// retained view additionally requires assignment-scope eligibility,
/// route-snapshot/policy steps and step-block rules; those stay with
/// a composition-supplied [`ExpenseApprovalPort`]. The flow fact
/// reuses the same narrow step read (`can_act` = narrow decide,
/// primary = step approver name, blocker = instance blocked
/// reason). Department-route blocking returns `None` here: the
/// composition binds the organization department route for exact
/// parity. Requirements use the narrow staff/level/receipt probes
/// documented on [`expense_requirements_missing`].
pub struct PgExpenseApproval;

impl ExpenseApprovalPort for PgExpenseApproval {
    fn approval<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseApprovalFacts> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            let found = sqlx::query(APPROVAL_SQL)
                .bind(&row.id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .fetch_optional(&mut *connection)
                .await?;
            approval_facts_from_row(found.as_ref())
        })
    }

    fn flow<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseFlowFact> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            let found = sqlx::query(APPROVAL_SQL)
                .bind(&row.id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .fetch_optional(&mut *connection)
                .await?;
            let Some(found) = found else {
                return Ok(ExpenseFlowFact::NONE);
            };
            let instance_state: String = found.try_get("instance_state")?;
            let blocked_reason: Option<String> = found.try_get("blocked_reason")?;
            let pending = instance_state == "pending";
            let can_act = approval_facts_from_row(Some(&found))?.can_decide;
            Ok(ExpenseFlowFact {
                can_act,
                primary_name: if pending {
                    found.try_get("approver_name")?
                } else {
                    None
                },
                blocker: blocked_reason,
            })
        })
    }

    fn payers<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
        now: TimestampMillis,
    ) -> ExpenseApprovalFuture<'a, Vec<String>> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            let approved = {
                let statement = read_statement(RD_EXPENSE_WORKFLOW_APPROVED_PEOPLE)
                    .ok_or_else(|| Error::from(unavailable()))?;
                if statement.bind_count != 3 {
                    return Err(unavailable().into());
                }
                let rows = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
                    .bind(&row.id)
                    .bind(&actor.company_id)
                    .bind(&row.id)
                    .fetch_all(&mut *connection)
                    .await?;
                let mut ids = Vec::with_capacity(rows.len());
                for found in rows {
                    ids.push(found.try_get::<String, _>("approver_user_id")?);
                }
                ids
            };
            let scope = SpendingScope {
                company_id: actor.company_id.clone(),
                branch_id: row.branch_id.clone(),
                department_id: row.department_id.clone(),
            };
            let treasury = role_user_ids(&mut *connection, &scope, Some("treasury"), now).await?;
            Ok(expense_payers(row, &approved, &treasury))
        })
    }

    fn department_blocked<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a ExpenseWorkActor,
        _row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, Option<String>> {
        Box::pin(async move { Ok(None) })
    }

    fn requirements<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, Vec<String>> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            pg_expense_requirements(connection, row).await
        })
    }
}

/// Retained `createExpensePayers` pure logic: treasury role users
/// minus claimant/creator/preparer/accounting preparer/approvers.
pub fn expense_payers(
    row: &ExpenseWorkSourceRow,
    approved_people: &[String],
    treasury_users: &[String],
) -> Vec<String> {
    let mut forbidden: HashSet<&str> = HashSet::new();
    if let Some(claimant) = row.claimant_user_id.as_deref() {
        forbidden.insert(claimant);
    }
    forbidden.insert(row.created_by.as_str());
    if let Some(prepared) = row.prepared_by.as_deref() {
        forbidden.insert(prepared);
    }
    let accounting_preparer = serde_json::from_str::<serde_json::Value>(&row.accounting_json)
        .ok()
        .and_then(|value| {
            value
                .get("preparedBy")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        });
    // Leak-free containment via owned strings in a second set.
    let accounting_owned = accounting_preparer;
    treasury_users
        .iter()
        .filter(|user| {
            !forbidden.contains(user.as_str())
                && accounting_owned.as_deref() != Some(user.as_str())
                && !approved_people.iter().any(|id| id == *user)
        })
        .cloned()
        .collect()
}

/// Retained `createExpenseRequirements` missing list, in retained
/// order. `employment` is `Err(message)` for the unavailable staff
/// read (the message becomes the first missing entry, exactly as
/// retained) or the claimant's active engagement facts.
pub fn expense_requirements_missing(
    row: &ExpenseWorkSourceRow,
    employment: Result<(String, Option<String>, bool), String>,
    has_receipt: bool,
) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    match employment {
        Err(message) => missing.push(message),
        Ok((start_date, end_date, has_active_level)) => {
            if !has_active_level {
                missing.push(
                    "Ask an administrator to set your active staff level in People.".to_owned(),
                );
            }
            if let Some(expense_date) = row.expense_date.as_deref() {
                let before_start = expense_date < start_date.as_str();
                let after_end = end_date.as_deref().is_some_and(|end| expense_date > end);
                if before_start || after_end {
                    missing.push(
                        "The expense date must fall within your engagement dates.".to_owned(),
                    );
                }
            }
        }
    }
    if row.expense_date.is_none() {
        missing.push("Add the expense date.".to_owned());
    }
    if row
        .merchant
        .as_deref()
        .unwrap_or_default()
        .encode_utf16()
        .count()
        < 2
    {
        missing.push("Add the merchant.".to_owned());
    }
    if row
        .receipt_reference
        .as_deref()
        .unwrap_or_default()
        .encode_utf16()
        .count()
        < 2
    {
        missing.push("Add the receipt number.".to_owned());
    }
    if row.business_purpose.encode_utf16().count() < 5 {
        missing.push("Explain the business purpose.".to_owned());
    }
    if row.amount_minor.is_none_or(|amount| amount == 0) || row.currency.is_none() {
        missing.push("Add a positive amount and currency.".to_owned());
    }
    if row.category_account_id.is_none() {
        missing.push("Choose an expense category.".to_owned());
    }
    if !has_receipt {
        missing.push(
            if row.request_kind == "payment" {
                "Attach the payment request\u{2019}s supporting document before submitting."
            } else {
                "Attach the receipt before submitting."
            }
            .to_owned(),
        );
    }
    missing
}

async fn pg_expense_requirements(
    connection: &mut PgConnection,
    row: &ExpenseWorkSourceRow,
) -> Result<Vec<String>, Error> {
    pg_expense_requirements_v2(connection, row, false).await
}

/// Retained `nativeExpenseRequirements` read with the attachment
/// feature selection: `attachments_v2_readable` picks the v2
/// attachment plan, otherwise the v1 plan (the narrow fallback's
/// behavior). Composition binds the files feature verdict.
pub(crate) async fn pg_expense_requirements_v2(
    connection: &mut PgConnection,
    row: &ExpenseWorkSourceRow,
    attachments_v2_readable: bool,
) -> Result<Vec<String>, Error> {
    let employment: Result<(String, Option<String>, bool), String> = match row
        .claimant_user_id
        .as_deref()
    {
        None => Err(
            "An active employee or contractor engagement and account are required in this company."
                .to_owned(),
        ),
        Some(claimant) => {
            let found = sqlx::query(
                "SELECT e.start_date, e.end_date, e.level_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.company_id=$1 AND p.user_id=$2 AND e.status='active' AND p.status='active' AND p.merged_into_id IS NULL",
            )
            .bind(&row.company_id)
            .bind(claimant)
            .fetch_all(&mut *connection)
            .await;
            match found {
                Ok(rows) if rows.len() == 1 => {
                    let first = &rows[0];
                    let start_date: String = first.try_get("start_date").map_err(Error::from)?;
                    let end_date: Option<String> = first.try_get("end_date").map_err(Error::from)?;
                    let level_id: Option<String> = first.try_get("level_id").map_err(Error::from)?;
                    let has_level = match level_id.as_deref() {
                        None => false,
                        Some(level) => {
                            let statement = read_statement(RD_EXPENSE_ACTIVE_LEVEL)
                                .ok_or_else(|| Error::from(unavailable()))?;
                            if statement.bind_count != 2 {
                                return Err(unavailable().into());
                            }
                            let found = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
                                .bind(level)
                                .bind(&row.company_id)
                                .fetch_optional(&mut *connection)
                                .await?;
                            found.is_some()
                        }
                    };
                    Ok((start_date, end_date, has_level))
                }
                Ok(rows) if rows.len() > 1 => Err(
                    "Multiple active engagements need correction before this action.".to_owned(),
                ),
                Ok(_) => Err(
                    "An active employee or contractor engagement and account are required in this company."
                        .to_owned(),
                ),
                Err(error) => return Err(Error::from(error)),
            }
        }
    };
    let has_receipt = {
        let statement = read_statement(if attachments_v2_readable {
            RD_EXPENSE_ATTACHMENT_V2
        } else {
            RD_EXPENSE_ATTACHMENT_V1
        })
        .ok_or_else(|| Error::from(unavailable()))?;
        if statement.bind_count != 1 {
            return Err(unavailable().into());
        }
        let found = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
            .bind(&row.id)
            .fetch_optional(&mut *connection)
            .await?;
        found.is_some()
    };
    let _ = connection;
    Ok(expense_requirements_missing(row, employment, has_receipt))
}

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

struct Decisions {
    status: String,
    workflow_stage: Option<String>,
    can_decide: i64,
    can_post: i64,
    can_pay: i64,
    current_approver_id: Option<String>,
    blocked: Option<String>,
}

fn base_output(row: &ExpenseWorkSourceRow, decisions: Decisions) -> ExpenseWorkRow {
    let Decisions {
        status,
        workflow_stage,
        can_decide,
        can_post,
        can_pay,
        current_approver_id,
        blocked: approval_blocked_reason,
    } = decisions;
    ExpenseWorkRow {
        id: row.id.clone(),
        legal_name: row.legal_name.clone(),
        merchant: row.merchant.clone(),
        currency: row.currency.clone(),
        amount_minor: row.amount_minor,
        tax_minor: row.tax_minor,
        outstanding_minor: row.outstanding_minor,
        status,
        workflow_version: row.workflow_version,
        workflow_stage,
        created_by: row.created_by.clone(),
        prepared_by: row.prepared_by.clone(),
        claimant_user_id: row.claimant_user_id.clone(),
        approved_by: row.approved_by.clone(),
        cancelled_at: row.cancelled_at,
        current_approver_id,
        can_decide,
        can_post,
        can_pay,
        approval_blocked_reason,
        expense_purchase_new_work: None,
        expense_purchase_settle_existing: None,
        updated_at: row.updated_at,
    }
}

/// Retained `createExpenseApprovalFields` + `createExpenseWorkflowFields`
/// decorate for one readable row. `cached_approval` carries the fact
/// already fetched by the reader filter so the port is called once.
async fn decorate_row<P: ExpenseApprovalPort>(
    mut unit: Option<&mut PgConnection>,
    actor: &ExpenseWorkActor,
    row: &ExpenseWorkSourceRow,
    port: &mut P,
    now: TimestampMillis,
    cached_approval: Option<ExpenseApprovalFacts>,
) -> Result<ExpenseWorkRow, Error> {
    // v2 draft/rejected: requirements gate only.
    if row.workflow_version == 2
        && matches!(row.status.as_str(), "draft" | "rejected")
        && row.cancelled_at.is_none()
    {
        let missing = port
            .requirements(unit.map(|connection| &mut *connection), row)
            .await?;
        return Ok(base_output(
            row,
            Decisions {
                status: row.status.clone(),
                workflow_stage: row.workflow_stage.clone(),
                can_decide: 0,
                can_post: 0,
                can_pay: 0,
                current_approver_id: None,
                blocked: missing.into_iter().next(),
            },
        ));
    }
    if row.workflow_version == 2 {
        // Cancelled rows short-circuit in the retained workflow fields.
        if row.cancelled_at.is_some() {
            return Ok(base_output(
                row,
                Decisions {
                    status: "cancelled".to_owned(),
                    workflow_stage: Some("cancelled".to_owned()),
                    can_decide: 0,
                    can_post: 0,
                    can_pay: 0,
                    current_approver_id: None,
                    blocked: None,
                },
            ));
        }
        let approval = match cached_approval {
            Some(facts) => facts,
            None => port.approval(unit.as_deref_mut(), actor, row).await?,
        };
        let flow = port.flow(unit.as_deref_mut(), actor, row).await?;
        let payers = if row.workflow_stage.as_deref() == Some("payment") {
            port.payers(unit.as_deref_mut(), actor, row, now).await?
        } else {
            Vec::new()
        };
        let blocked = flow
            .blocker
            .clone()
            .or_else(|| approval.blocked_reason.clone())
            .or_else(|| {
                (row.workflow_stage.as_deref() == Some("payment") && payers.is_empty()).then(|| {
                    "An independent Treasury operator is required to record payment.".to_owned()
                })
            });
        return Ok(base_output(
            row,
            Decisions {
                status: row.status.clone(),
                workflow_stage: row.workflow_stage.clone(),
                can_decide: flag(approval.can_decide && flow.can_act),
                can_post: flag(row.workflow_stage.as_deref() == Some("gl_posting") && flow.can_act),
                can_pay: flag(payers.iter().any(|user| user == &actor.user_id) && flow.can_act),
                current_approver_id: if approval.can_decide {
                    Some(actor.user_id.clone())
                } else {
                    approval.current_approver_id.clone()
                },
                blocked,
            },
        ));
    }
    // Legacy rows: approval view, with the department route supplying
    // the blocked reason for draft/rejected rows.
    let approval = match cached_approval {
        Some(facts) => facts,
        None => port.approval(unit.as_deref_mut(), actor, row).await?,
    };
    let blocked =
        if matches!(row.status.as_str(), "draft" | "rejected") && row.cancelled_at.is_none() {
            port.department_blocked(unit, actor, row).await?
        } else {
            approval.blocked_reason.clone()
        };
    Ok(base_output(
        row,
        Decisions {
            status: if row.cancelled_at.is_some() {
                "cancelled".to_owned()
            } else {
                row.status.clone()
            },
            workflow_stage: row.workflow_stage.clone(),
            can_decide: flag(approval.can_decide),
            can_post: 0,
            can_pay: 0,
            current_approver_id: approval.current_approver_id.clone(),
            blocked,
        },
    ))
}

fn claimant_last_index(row: &sqlx::postgres::PgRow) -> Option<usize> {
    row.columns()
        .iter()
        .rposition(|column| column.name() == "claimant_user_id")
}

fn map_source_row(row: sqlx::postgres::PgRow) -> Result<ExpenseWorkSourceRow, Error> {
    let claimant = match claimant_last_index(&row) {
        Some(index) => row.try_get::<Option<String>, _>(index)?,
        None => row.try_get::<Option<String>, _>("claimant_user_id")?,
    };
    let mapped = ExpenseWorkSourceRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        legal_name: row.try_get("legal_name")?,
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
        accounting_json: row.try_get("accounting_json")?,
    };
    mapped.validate_source()?;
    Ok(mapped)
}

/// Read the decorated expense work rows for the actor on the
/// caller's connection: the visible-list plan, the retained
/// per-row reader filter, the approval decorate, and the retained
/// purchase presentation post-map.
///
/// Binding contract for Work Projection: project the authorized
/// context onto [`ExpenseWorkActor`] (assignment triplet + scope +
/// permissions incl. `expense.read`), resolve the `people.expenses`
/// purchase fact on this same connection (enforcement mode +
/// current-assignment authority + purchased access; `None` =
/// disabled), bind [`ExpenseApprovalPort`] to the full Workflow
/// approval/flow views (or [`PgExpenseApproval`] for the narrow
/// owner-local fallback), and call this on the Holding transaction.
/// History-less purchases and unreadable rows arrive empty;
/// unavailable failures propagate for snapshot degradation.
pub async fn read_expense_work_rows<P: ExpenseApprovalPort>(
    connection: &mut PgConnection,
    actor: &ExpenseWorkActor,
    purchase: Option<&ExpenseWorkPurchase>,
    port: &mut P,
    now: TimestampMillis,
) -> Result<Vec<ExpenseWorkRow>, Error> {
    if !purchase_visible(purchase) {
        return Ok(Vec::new());
    }
    // Retained scope binds validate the actor identities.
    {
        use erpx_platform_shared_server::public::AssignmentId;
        let _ = erpx_platform_shared_server::public::CompanyId::new(actor.company_id.clone())
            .map_err(Error::from)?;
        let _ = erpx_platform_shared_server::public::UserId::new(actor.user_id.clone())
            .map_err(Error::from)?;
        let _ = AssignmentId::new(actor.assignment_id.clone())
            .map_err(|_| Error::from(invalid_actor()))?;
    }
    let statement =
        read_statement(RD_EXPENSE_VISIBLE_LIST).ok_or_else(|| Error::from(unavailable()))?;
    if statement.bind_count != 16 {
        return Err(unavailable().into());
    }
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    let can_account: i64 = flag(actor.can_account());
    let rows = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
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
        .fetch_all(&mut *connection)
        .await?;
    let mut source_rows = Vec::with_capacity(rows.len());
    for row in rows {
        source_rows.push(map_source_row(row)?);
    }

    let mut out = Vec::new();
    for row in &source_rows {
        // Retained current-reader filter.
        let mut cached_approval: Option<ExpenseApprovalFacts> = None;
        let readable = if row.workflow_version != 2
            || row.claimant_user_id.as_deref() == Some(actor.user_id.as_str())
            || row.created_by == actor.user_id
            || row.approved_by.as_deref() == Some(actor.user_id.as_str())
        {
            true
        } else {
            let audit_found = {
                let audit = read_statement(RD_EXPENSE_AUDIT_ASSIGNMENT)
                    .ok_or_else(|| Error::from(unavailable()))?;
                if audit.bind_count != 6 {
                    return Err(unavailable().into());
                }
                sqlx::query(sqlx::AssertSqlSafe(numbered(audit.sql)))
                    .bind(&actor.company_id)
                    .bind(&actor.assignment_id)
                    .bind(now.get())
                    .bind(now.get())
                    .bind(row.branch_id.as_deref())
                    .bind(row.department_id.as_deref())
                    .fetch_optional(&mut *connection)
                    .await?
                    .is_some()
            };
            let participant_found = if audit_found {
                true
            } else {
                let participant = read_statement(RD_EXPENSE_PARTICIPANT)
                    .ok_or_else(|| Error::from(unavailable()))?;
                if participant.bind_count != 3 {
                    return Err(unavailable().into());
                }
                sqlx::query(sqlx::AssertSqlSafe(numbered(participant.sql)))
                    .bind(&row.id)
                    .bind(&actor.company_id)
                    .bind(&actor.user_id)
                    .fetch_optional(&mut *connection)
                    .await?
                    .is_some()
            };
            if audit_found || participant_found {
                true
            } else {
                let facts = port.approval(Some(&mut *connection), actor, row).await?;
                cached_approval = Some(facts.clone());
                facts.can_decide
            }
        };
        if !readable {
            continue;
        }
        let mut decorated = decorate_row(
            Some(&mut *connection),
            actor,
            row,
            port,
            now,
            cached_approval.clone(),
        )
        .await?;
        // Retained presentation post-map, shared with the generic
        // purchased-read decoration: flag derivation stays local
        // (WP pre-resolves `Option<ExpenseWorkPurchase>` on this
        // connection; `None` is enforcement-disabled, markers unset),
        // stamping/zeroing is the shared helper's.
        decorate_expense_work_row(
            &mut decorated,
            purchase.map(|access| ExpensePresentationFlags {
                purchase_new_work: access.new_work,
                purchase_settle_existing: access.settle_existing,
                zero_decide_post_pay: !access.settle_existing,
            }),
        );
        out.push(decorated);
    }
    Ok(out)
}

/// Convenience entry binding the narrow owner-local PG approval port.
pub async fn read_expense_work_rows_pg(
    connection: &mut PgConnection,
    actor: &ExpenseWorkActor,
    purchase: Option<&ExpenseWorkPurchase>,
    now: TimestampMillis,
) -> Result<Vec<ExpenseWorkRow>, Error> {
    read_expense_work_rows(connection, actor, purchase, &mut PgExpenseApproval, now).await
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor() -> ExpenseWorkActor {
        ExpenseWorkActor {
            user_id: "approver".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-approver".into(),
            role: "people_manager".into(),
            permissions: vec!["expense.read".into()],
        }
    }

    fn source(status: &str, version: i64) -> ExpenseWorkSourceRow {
        ExpenseWorkSourceRow {
            id: "exp-1".into(),
            company_id: "company".into(),
            legal_name: "Anong Customer".into(),
            merchant: Some("Cafe".into()),
            currency: Some("THB".into()),
            amount_minor: Some(10_000),
            tax_minor: 700,
            outstanding_minor: Some(10_700),
            status: status.into(),
            workflow_version: version,
            workflow_stage: Some("payment".into()),
            created_by: "claimant".into(),
            prepared_by: None,
            claimant_user_id: Some("claimant".into()),
            approved_by: Some("approver".into()),
            cancelled_at: None,
            updated_at: 100,
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            expense_date: Some("2026-11-01".into()),
            receipt_reference: Some("R-1".into()),
            business_purpose: "Team lunch".into(),
            category_account_id: Some("acct-1".into()),
            request_kind: "expense".into(),
            accounting_json: "{\"preparedBy\":\"preparer-a\"}".into(),
        }
    }

    struct FakeApproval {
        approval: ExpenseApprovalFacts,
        flow: ExpenseFlowFact,
        payers: Vec<String>,
        department: Option<String>,
        missing: Vec<String>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl FakeApproval {
        fn new() -> Self {
            Self {
                approval: ExpenseApprovalFacts {
                    can_decide: true,
                    blocked_reason: None,
                    current_approver_id: Some("approver".into()),
                },
                flow: ExpenseFlowFact {
                    can_act: true,
                    primary_name: Some("Olga Owner".into()),
                    blocker: None,
                },
                payers: vec!["approver".into()],
                department: Some("No eligible department head".into()),
                missing: vec!["Add the merchant.".to_owned()],
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl ExpenseApprovalPort for FakeApproval {
        fn approval<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a ExpenseWorkActor,
            _row: &'a ExpenseWorkSourceRow,
        ) -> ExpenseApprovalFuture<'a, ExpenseApprovalFacts> {
            self.calls.lock().unwrap().push("approval");
            let facts = self.approval.clone();
            Box::pin(async move { Ok(facts) })
        }
        fn flow<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a ExpenseWorkActor,
            _row: &'a ExpenseWorkSourceRow,
        ) -> ExpenseApprovalFuture<'a, ExpenseFlowFact> {
            self.calls.lock().unwrap().push("flow");
            let fact = self.flow.clone();
            Box::pin(async move { Ok(fact) })
        }
        fn payers<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a ExpenseWorkActor,
            _row: &'a ExpenseWorkSourceRow,
            _now: TimestampMillis,
        ) -> ExpenseApprovalFuture<'a, Vec<String>> {
            self.calls.lock().unwrap().push("payers");
            let payers = self.payers.clone();
            Box::pin(async move { Ok(payers) })
        }
        fn department_blocked<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a ExpenseWorkActor,
            _row: &'a ExpenseWorkSourceRow,
        ) -> ExpenseApprovalFuture<'a, Option<String>> {
            self.calls.lock().unwrap().push("department");
            let blocked = self.department.clone();
            Box::pin(async move { Ok(blocked) })
        }
        fn requirements<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _row: &'a ExpenseWorkSourceRow,
        ) -> ExpenseApprovalFuture<'a, Vec<String>> {
            self.calls.lock().unwrap().push("requirements");
            let missing = self.missing.clone();
            Box::pin(async move { Ok(missing) })
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn decorate_v2_workflow_fields_match_the_retained_projection() {
        let mut fake = FakeApproval::new();
        let shown = block_on(decorate_row(
            None,
            &actor(),
            &source("posted", 2),
            &mut fake,
            NOW,
            None,
        ))
        .unwrap();
        assert_eq!(shown.can_pay, 1);
        assert_eq!(shown.can_decide, 1);
        assert_eq!(shown.can_post, 0);
        assert_eq!(shown.current_approver_id.as_deref(), Some("approver"));
        assert_eq!(shown.approval_blocked_reason, None);
        assert_eq!(shown.expense_purchase_new_work, None);

        // gl_posting stage posts; payment stage without payers blocks.
        let mut gl = source("posted", 2);
        gl.workflow_stage = Some("gl_posting".into());
        let shown = block_on(decorate_row(None, &actor(), &gl, &mut fake, NOW, None)).unwrap();
        assert_eq!(shown.can_post, 1);
        assert_eq!(shown.can_pay, 0);

        let mut blocked_fake = FakeApproval::new();
        blocked_fake.payers = Vec::new();
        let shown = block_on(decorate_row(
            None,
            &actor(),
            &source("posted", 2),
            &mut blocked_fake,
            NOW,
            None,
        ))
        .unwrap();
        assert_eq!(shown.can_pay, 0);
        assert_eq!(
            shown.approval_blocked_reason.as_deref(),
            Some("An independent Treasury operator is required to record payment.")
        );
    }

    #[test]
    fn decorate_branches_match_requirements_cancelled_and_legacy() {
        let mut fake = FakeApproval::new();
        // v2 draft: requirements gate, no approval/flow calls.
        let shown = block_on(decorate_row(
            None,
            &actor(),
            &source("draft", 2),
            &mut fake,
            NOW,
            None,
        ))
        .unwrap();
        assert_eq!(
            shown.approval_blocked_reason.as_deref(),
            Some("Add the merchant.")
        );
        assert_eq!(shown.can_decide, 0);
        assert_eq!(fake.calls.lock().unwrap().as_slice(), &["requirements"]);

        // v2 cancelled_at short-circuits to cancelled stage.
        let mut cancelled = source("in_review", 2);
        cancelled.cancelled_at = Some(42);
        let shown = block_on(decorate_row(
            None,
            &actor(),
            &cancelled,
            &mut fake,
            NOW,
            None,
        ))
        .unwrap();
        assert_eq!(shown.status, "cancelled");
        assert_eq!(shown.workflow_stage.as_deref(), Some("cancelled"));
        assert_eq!(shown.can_decide, 0);

        // Legacy draft: department route supplies the blocked reason.
        let shown = block_on(decorate_row(
            None,
            &actor(),
            &source("draft", 1),
            &mut fake,
            NOW,
            None,
        ))
        .unwrap();
        assert_eq!(
            shown.approval_blocked_reason.as_deref(),
            Some("No eligible department head")
        );
        assert_eq!(shown.can_decide, 1);
        assert_eq!(shown.current_approver_id.as_deref(), Some("approver"));
    }

    #[test]
    fn requirements_missing_list_matches_the_retained_order() {
        let mut bare = source("draft", 2);
        bare.expense_date = None;
        bare.merchant = None;
        bare.receipt_reference = None;
        bare.business_purpose = String::new();
        bare.amount_minor = None;
        bare.currency = None;
        bare.category_account_id = None;
        let missing =
            expense_requirements_missing(&bare, Err("staff unavailable".to_owned()), false);
        assert_eq!(
            missing,
            [
                "staff unavailable",
                "Add the expense date.",
                "Add the merchant.",
                "Add the receipt number.",
                "Explain the business purpose.",
                "Add a positive amount and currency.",
                "Choose an expense category.",
                "Attach the receipt before submitting.",
            ]
        );
        let mut payment = bare.clone();
        payment.request_kind = "payment".into();
        let missing =
            expense_requirements_missing(&payment, Err("staff unavailable".to_owned()), false);
        assert_eq!(
            missing.last().map(String::as_str),
            Some("Attach the payment request\u{2019}s supporting document before submitting.")
        );
    }

    #[test]
    fn payers_exclude_claimant_creator_preparer_and_approvers() {
        let mut one = source("posted", 2);
        one.prepared_by = Some("preparer-a".into());
        let payers = expense_payers(
            &one,
            &["historical-approver".into()],
            &[
                "claimant".into(),
                "preparer-a".into(),
                "historical-approver".into(),
                "treasury-a".into(),
            ],
        );
        // accounting_json preparedBy also excludes preparer-a (already out).
        assert_eq!(payers, ["treasury-a".to_owned()]);
        one.accounting_json = "{\"preparedBy\":\"treasury-a\"}".to_owned();
        assert!(expense_payers(&one, &[], &["treasury-a".to_owned()]).is_empty());
    }

    #[test]
    fn visible_list_plan_is_reused_verbatim_with_sixteen_binds() {
        let statement = read_statement(RD_EXPENSE_VISIBLE_LIST).expect("registered visible list");
        assert_eq!(statement.bind_count, 16);
        assert_eq!(statement.sql.matches('?').count(), 16);
        assert!(statement.sql.contains("legal_name"));
        assert!(!numbered(statement.sql).contains('?'));
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','one','Branch One','company','company','branch','active',1),\
             ('dept','department','two','Dept Two','branch','company','branch','active',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-claimant','claimant','company','Claimant Person','TH','active',1,'fixture',0,0),\
             ('person-approver','approver','company','Approver Person','TH','active',1,'fixture',0,0);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','work_role','Expense work role',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','work_role',1,'[\"workflow.people_manager\",\"expense.review.read\",\"expense.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES \
             ('company','approver','local:approver','active','local',1),\
             ('company','claimant','local:claimant','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES \
             ('assignment-approver','approver','work_role','[]','company','branch',0,9007199254740991,1,'holding',NULL),\
             ('assignment-claimant','claimant','work_role','[]','company','branch',0,9007199254740991,1,'branch','branch');\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('level-1','company','L1','Level 1',1,1,1,0,0,1);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('eng-claimant','person-claimant','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('eng-approver','person-approver','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','maker',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES \
             ('acct-exp','chart-1','company','6000','Meals','expense','THB',0,0),\
             ('acct-pay','chart-1','company','2100','Payables','liability','THB',0,0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,status,workflow_version,workflow_stage,version,created_by,approved_by,created_at,updated_at,accounting_json) VALUES \
             ('exp-draft','company','person-claimant','eng-claimant','branch','dept','claimant','Claimant Person','2026-11-01','Cafe','THB',10000,700,'acct-exp','R-1','Team lunch',NULL,'draft',1,'draft',1,'claimant',NULL,1,100,'{}'),\
             ('exp-review','company','person-claimant','eng-claimant','branch','dept','claimant','Claimant Person','2026-11-01','Cafe','THB',10000,700,'acct-exp','R-2','Team lunch',NULL,'in_review',2,'department_approval',1,'claimant',NULL,1,200,'{}'),\
             ('exp-posted','company','person-claimant','eng-claimant','branch','dept','claimant','Claimant Person','2026-11-01','Cafe','THB',10000,700,'acct-exp','R-3','Team lunch',NULL,'posted',2,'payment',1,'claimant','approver',1,300,'{}');\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-review','company','branch','dept','expense','exp-review','request',1,'claimant','manager','pending',0,NULL,1,1,1),\
             ('inst-posted','company','branch','dept','expense','exp-posted','request',1,'claimant','manager','pending',0,NULL,1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-review','inst-review',0,'approver','named','pending','[]',NULL,'payment','{}'),\
             ('step-posted','inst-posted',0,'approver','named','pending','[]',NULL,'payment','{}')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn db_actor(user: &str) -> ExpenseWorkActor {
        ExpenseWorkActor {
            user_id: user.into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: format!("assignment-{user}"),
            role: "people_manager".into(),
            permissions: vec!["expense.read".into()],
        }
    }

    #[tokio::test]
    async fn expense_work_rows_scope_deny_and_decorate_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Claimant sees own draft (legacy decorate, no approval
            // instance) with markers unset in disabled mode.
            let claimant = db_actor("claimant");
            let rows = read_expense_work_rows_pg(&mut transaction, &claimant, None, NOW)
                .await
                .unwrap();
            let draft = rows.iter().find(|row| row.id == "exp-draft").unwrap();
            assert_eq!(draft.legal_name, "Claimant Person");
            assert_eq!(draft.can_decide, 0);
            assert_eq!(draft.expense_purchase_new_work, None);

            // Approver sees the v2 review row via the participant
            // clause and decides it through the narrow PG approval.
            let approver = db_actor("approver");
            let rows = read_expense_work_rows_pg(&mut transaction, &approver, None, NOW)
                .await
                .unwrap();
            let review = rows.iter().find(|row| row.id == "exp-review").unwrap();
            assert_eq!(review.can_decide, 1);
            assert_eq!(review.current_approver_id.as_deref(), Some("approver"));
            assert_eq!(
                review.workflow_stage.as_deref(),
                Some("department_approval")
            );

            // History-less purchase empties before reading.
            let historyless = ExpenseWorkPurchase {
                new_work: true,
                settle_existing: true,
                history: false,
            };
            assert!(
                read_expense_work_rows_pg(&mut transaction, &approver, Some(&historyless), NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Draining purchase zeroes counts and sets markers.
            let draining = ExpenseWorkPurchase {
                new_work: false,
                settle_existing: false,
                history: true,
            };
            let rows = read_expense_work_rows_pg(&mut transaction, &approver, Some(&draining), NOW)
                .await
                .unwrap();
            let review = rows.iter().find(|row| row.id == "exp-review").unwrap();
            assert_eq!(review.can_decide, 0);
            assert_eq!(review.expense_purchase_settle_existing, Some(0));
            assert_eq!(review.expense_purchase_new_work, Some(0));

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
