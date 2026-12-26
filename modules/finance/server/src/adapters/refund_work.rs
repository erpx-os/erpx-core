//! Native Finance refund work-rows port for Work Projection F4.
//!
//! Owner-local Rust port of the retained TypeScript `refundWork` read
//! (`adapters/refunds.ts` `refundWork` over `application/refunds.ts`
//! `refundWork`/`listRefunds`):
//!
//! 1. deny-to-empty owner gates, in retained outcome order: no
//!    `finance.read` (application `refundWork`), or a resolved aggregate
//!    purchase fact with no `history` axis across `finance.banking`,
//!    `finance.sales-posting` and `finance.inventory-valuation`
//!    (adapter `financeSourceAccess` + `some(history)`) returns no rows
//!    without touching the database;
//! 2. the retained obligation list executes on the caller's connection
//!    with binds `[userId, company, branch, branch, department,
//!    department]` (each scope bind null-or-equal), selecting the
//!    enforced work plan under enforced package mode and the all-rows
//!    plan otherwise — exactly the retained `forWork` list selection.
//!    Both plan texts are the crate's registered native read plans
//!    (`native_finance_read_sql`), renumbered `?` -> `$n` in bind order;
//!    no statement text is retyped here;
//! 3. [`refund_work_item`] is the byte-exact presentation mapper of the
//!    retained application mapper plus the retained adapter per-row
//!    source-purchase post-map: a resolved source fact whose
//!    `settleExisting` axis is false closes actionability
//!    (`canAct=false`, `actionKind="work"`, queue `waiting` unless
//!    already `completed`, next action "Review refund history",
//!    relationships `["team"]`), leaving every other field untouched.
//!
//! Beta-skip and the production `sales` module gate are Work
//! Projection job-construction concerns (`work-items.ts` builds the
//! "Return refunds" job only for non-beta actors behind the `sales`
//! module gate); they are not re-decided here.
use crate::adapters::native_finance_read_sql::{
    FINANCE_RD_REFUND_OBLIGATION_ALL, FINANCE_RD_REFUND_OBLIGATION_WORK, read_statement,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on every row.
pub const REFUND_WORK_TYPE: &str = "refund";

/// The enforced `forWork` obligation plan executed when the resolved
/// purchase fact carries enforced mode (bind count 6).
pub const REFUND_OBLIGATION_WORK_KIND: &str = FINANCE_RD_REFUND_OBLIGATION_WORK;

/// The unfiltered `forWork` obligation plan executed in shadow mode
/// and when enforcement is disabled (bind count 6).
pub const REFUND_OBLIGATION_ALL_KIND: &str = FINANCE_RD_REFUND_OBLIGATION_ALL;

/// The actor facts both retained owner functions read, projected by the
/// binding from its authorized work context. `person_user_ids` carries
/// the retained `iam.personUserIds` aliases: [`RefundWorkActor::same_person`]
/// is user-id equality or alias membership, exactly the retained
/// `samePerson` helper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefundWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub has_finance_read: bool,
    pub has_finance_approve: bool,
    pub has_finance_pay: bool,
}

impl RefundWorkActor {
    /// Retained `samePerson(actor, candidate)`: a non-string persisted
    /// candidate is never the same person.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }
}

/// The resolved aggregate purchase axes the retained adapter reads on
/// the work path: `financeSourceAccess` over `finance.banking`,
/// `finance.sales-posting` and `finance.inventory-valuation`, already
/// intersected with the retained current-assignment revalidation, plus
/// whether package enforcement is enforced (the retained list plan
/// selector). The binding resolves this fact on the same connection
/// (enforcement mode + current-assignment scope + purchased accesses
/// for the three capabilities), exactly as the retained
/// `financeSourceAccess` does; in shadow mode the retained purchased
/// `history` axis is observational, so `any_history` reduces to the
/// current-assignment verdict. `None` means enforcement is disabled:
/// the retained aggregate gate admits, the all-rows plan runs, and
/// every per-row source fact is absent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RefundWorkPurchaseAccess {
    pub any_history: bool,
    pub enforced: bool,
}

/// The resolved per-obligation `refundSourcePurchase` fact for one
/// work row: the actual source capability selected from the retained
/// document-history probes and that capability's purchased axes. The
/// retained adapter post-map reads only `settle_existing` (and the
/// fact's presence); `history`/`revision` are never read there, and
/// the revision is not reproduced here. The binding resolves one fact
/// per obligation id on the same connection (enforcement mode +
/// retained document-history capability selection + purchased access
/// for the selected capability; `None` exactly when enforcement is
/// disabled) and passes it to [`refund_work_item`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefundSourcePurchaseFact {
    pub capability: String,
    pub settle_existing: bool,
    pub history: bool,
}

/// One typed refund-obligation work row: every field the retained
/// mapper reads, from the retained `forWork` obligation plans.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefundWorkRow {
    pub id: String,
    pub status: String,
    pub currency: String,
    pub outstanding_minor: i64,
    pub updated_at: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
    /// `COALESCE(r.requested_by, c.prepared_by)` from the plan.
    pub return_requested_by: Option<String>,
    /// `COALESCE(r.number, c.number)` from the plan.
    pub return_number: Option<String>,
    pub party_name: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// Retained unknown-instruction count (`uncertain_count`).
    pub uncertain_count: i64,
    /// Retained reviewable-exception count (`reviewable_exceptions`):
    /// exported/unknown instructions prepared by another person.
    pub reviewable_exceptions: i64,
}

/// The retained queue vocabulary for this source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefundWorkQueue {
    Todo,
    Waiting,
    Completed,
}

impl RefundWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
        }
    }
}

/// The retained `actionKind` vocabulary for this source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RefundWorkActionKind {
    Approval,
    Work,
}

impl RefundWorkActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Work => "work",
        }
    }
}

/// The exact presentation row of the retained mapper plus the retained
/// adapter source-purchase post-map. There is no blocker and no due
/// time: the retained object sets neither.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefundWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub action_kind: RefundWorkActionKind,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: RefundWorkQueue,
    pub can_act: bool,
    pub responsible_queue: &'static str,
    pub next_action: &'static str,
    pub relationships: Vec<&'static str>,
}

/// Owner-side deny-to-empty gate, in retained outcome order: the
/// application returned `[]` for a missing `finance.read`, and the
/// adapter returned `[]` again when no resolved capability carried
/// `history`.
fn denied(actor: &RefundWorkActor, access: Option<&RefundWorkPurchaseAccess>) -> bool {
    !actor.has_finance_read || access.is_some_and(|access| !access.any_history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_REFUND_WORK_ACTOR_INVALID",
        "Use one bounded Finance refund work context.",
    )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

/// The retained `forWork` list plan for a resolved access fact: the
/// purchase-filtered work plan under enforced mode, the all-rows plan
/// in shadow mode and when enforcement is disabled (`None`).
pub fn refund_work_plan_kind(access: Option<&RefundWorkPurchaseAccess>) -> &'static str {
    match access {
        Some(access) if access.enforced => REFUND_OBLIGATION_WORK_KIND,
        _ => REFUND_OBLIGATION_ALL_KIND,
    }
}

/// Retained `minorToDecimal(value)` at the default scale of 2.
pub fn minor_to_decimal(minor: i64) -> String {
    let negative = minor < 0;
    let absolute = minor.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

/// Byte-exact Rust port of the retained `refundWork` application
/// mapper plus the retained adapter source-purchase post-map.
/// `source` is the retained `refundSourcePurchase` fact for this row
/// (`None` exactly when enforcement is disabled, admitting the row
/// unchanged); a fact whose `settle_existing` is false applies the
/// retained downgrade.
pub fn refund_work_item(
    row: &RefundWorkRow,
    actor: &RefundWorkActor,
    source: Option<&RefundSourcePurchaseFact>,
) -> RefundWorkItem {
    let approve = row.status == "pending"
        && actor.has_finance_approve
        && !actor.same_person(Some(row.created_by.as_str()))
        && !actor.same_person(row.return_requested_by.as_deref());
    let pay = row.status == "approved"
        && actor.has_finance_pay
        && actor.branch_id.is_none()
        && actor.department_id.is_none()
        && !actor.same_person(row.approved_by.as_deref())
        && !actor.same_person(Some(row.created_by.as_str()));
    let review_exception = row.reviewable_exceptions > 0 && actor.has_finance_approve;
    let mut can_act = approve || pay || review_exception;
    let mut action_kind = if approve || review_exception {
        RefundWorkActionKind::Approval
    } else {
        RefundWorkActionKind::Work
    };
    let mut queue = if row.status == "settled" {
        RefundWorkQueue::Completed
    } else if can_act {
        RefundWorkQueue::Todo
    } else {
        RefundWorkQueue::Waiting
    };
    let responsible_queue = if row.status == "pending" || review_exception {
        "Independent Finance approver"
    } else {
        "Company Treasury"
    };
    let mut next_action = if row.status == "pending" {
        "Review source, amount and beneficiary"
    } else if review_exception {
        "Review bank result before releasing a failed instruction"
    } else {
        "Review export and bank confirmation"
    };
    let mut relationships = vec![if can_act { "approval" } else { "team" }];
    // Retained adapter post-map: a drained source capability closes
    // actionability and rewrites kind/queue/next-action/relationships,
    // leaving responsible queue and every other field untouched.
    if source.is_some_and(|fact| !fact.settle_existing) {
        can_act = false;
        action_kind = RefundWorkActionKind::Work;
        queue = if queue == RefundWorkQueue::Completed {
            RefundWorkQueue::Completed
        } else {
            RefundWorkQueue::Waiting
        };
        next_action = "Review refund history";
        relationships = vec!["team"];
    }
    RefundWorkItem {
        id: row.id.clone(),
        kind: REFUND_WORK_TYPE,
        action_kind,
        // Retained template interpolation renders a missing return
        // number as `null`.
        title: format!(
            "Refund · {}",
            row.return_number.as_deref().unwrap_or("null")
        ),
        detail: format!(
            "{} · {} {} remaining{}",
            row.party_name,
            row.currency,
            minor_to_decimal(row.outstanding_minor),
            if row.uncertain_count > 0 {
                " · Bank result uncertain"
            } else {
                ""
            }
        ),
        href: format!("/finance/refunds/{}", row.id),
        status: row.status.clone(),
        updated_at: row.updated_at,
        queue,
        can_act,
        responsible_queue,
        next_action,
        relationships,
    }
}

fn plan_sql(kind: &str) -> String {
    let statement = read_statement(kind).expect("refund work read statement must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    let mut out = String::with_capacity(statement.sql.len() + 8);
    let mut index = 0_usize;
    for ch in statement.sql.chars() {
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

fn map_row(row: sqlx::postgres::PgRow) -> Result<RefundWorkRow, Error> {
    Ok(RefundWorkRow {
        id: row.try_get("id")?,
        status: row.try_get("status")?,
        currency: row.try_get("currency")?,
        outstanding_minor: row.try_get("outstanding_minor")?,
        updated_at: row.try_get("updated_at")?,
        created_by: row.try_get("created_by")?,
        approved_by: row.try_get("approved_by")?,
        return_requested_by: row.try_get("return_requested_by")?,
        return_number: row.try_get("return_number")?,
        party_name: row.try_get("party_name")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        uncertain_count: row.try_get("uncertain_count")?,
        reviewable_exceptions: row.try_get("reviewable_exceptions")?,
    })
}

/// Read the typed refund work rows for one actor on the caller's
/// connection (the caller owns the Holding transaction; no transaction
/// is opened, locked or committed here).
///
/// Binding contract for Work Projection: resolve `access` on this same
/// connection before calling — `None` only when package enforcement is
/// disabled, otherwise `any_history` (any of `finance.banking`,
/// `finance.sales-posting`, `finance.inventory-valuation` with the
/// retained current-assignment revalidation) and `enforced` from the
/// enforcement mode. A denied actor (no `finance.read`, or
/// `any_history == false`) returns an empty vec, never an error. For
/// each returned row the binding resolves the retained
/// `refundSourcePurchase` fact for that obligation id (document-history
/// capability selection plus that capability's purchased
/// settle-existing axis; `None` only when enforcement is disabled) and
/// passes it to [`refund_work_item`]; a binding-side refusal while
/// resolving a fact (the retained 403/404 purchase or authority
/// failures) stays the caller's error path, never a silent admit.
/// Beta/module applicability is decided by the caller before invoking
/// this port.
pub async fn read_refund_work_rows(
    connection: &mut PgConnection,
    actor: &RefundWorkActor,
    access: Option<&RefundWorkPurchaseAccess>,
) -> Result<Vec<RefundWorkRow>, Error> {
    if denied(actor, access) {
        return Ok(Vec::new());
    }
    if !valid_id(&actor.company_id)
        || actor
            .branch_id
            .as_deref()
            .is_some_and(|branch| !valid_id(branch))
        || actor
            .department_id
            .as_deref()
            .is_some_and(|department| !valid_id(department))
    {
        return Err(invalid_actor().into());
    }
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    let rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(refund_work_plan_kind(access))))
        .bind(&actor.user_id)
        .bind(&actor.company_id)
        .bind(branch)
        .bind(branch)
        .bind(department)
        .bind(department)
        .fetch_all(&mut *connection)
        .await?;
    let mut work = Vec::with_capacity(rows.len());
    for row in rows {
        work.push(map_row(row)?);
    }
    Ok(work)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> RefundWorkActor {
        RefundWorkActor {
            user_id: "payer-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
            has_finance_read: true,
            has_finance_approve: true,
            has_finance_pay: true,
        }
    }

    fn row(status: &str) -> RefundWorkRow {
        RefundWorkRow {
            id: "refund-1".into(),
            status: status.into(),
            currency: "THB".into(),
            outstanding_minor: 10_000,
            updated_at: 42,
            created_by: "creator-a".into(),
            approved_by: Some("approver-a".into()),
            return_requested_by: Some("requester-a".into()),
            return_number: Some("R-1".into()),
            party_name: "Party One".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            uncertain_count: 0,
            reviewable_exceptions: 0,
        }
    }

    fn source(settle_existing: bool) -> RefundSourcePurchaseFact {
        RefundSourcePurchaseFact {
            capability: "finance.banking".into(),
            settle_existing,
            history: true,
        }
    }

    #[test]
    fn pending_independent_approver_presentation_is_exact() {
        let item = refund_work_item(&row("pending"), &actor(), None);
        assert_eq!(item.id, "refund-1");
        assert_eq!(item.kind, "refund");
        assert_eq!(item.action_kind, RefundWorkActionKind::Approval);
        assert_eq!(item.title, "Refund · R-1");
        assert_eq!(item.detail, "Party One · THB 100.00 remaining");
        assert_eq!(item.href, "/finance/refunds/refund-1");
        assert_eq!(item.status, "pending");
        assert_eq!(item.updated_at, 42);
        assert_eq!(item.queue, RefundWorkQueue::Todo);
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Independent Finance approver");
        assert_eq!(item.next_action, "Review source, amount and beneficiary");
        assert_eq!(item.relationships, ["approval"]);
    }

    #[test]
    fn pending_requires_approve_and_an_independent_person() {
        // Creator, return requester, and alias membership all block.
        let mut creator_actor = actor();
        creator_actor.user_id = "creator-a".into();
        let own = refund_work_item(&row("pending"), &creator_actor, None);
        assert!(!own.can_act);
        assert_eq!(own.action_kind, RefundWorkActionKind::Work);
        assert_eq!(own.queue, RefundWorkQueue::Waiting);
        assert_eq!(own.relationships, ["team"]);
        assert_eq!(own.responsible_queue, "Independent Finance approver");

        let mut requester_actor = actor();
        requester_actor.user_id = "requester-a".into();
        assert!(!refund_work_item(&row("pending"), &requester_actor, None).can_act);

        let mut aliased = actor();
        aliased.person_user_ids = vec!["creator-a".into()];
        assert!(!refund_work_item(&row("pending"), &aliased, None).can_act);

        let mut no_approve = actor();
        no_approve.has_finance_approve = false;
        let item = refund_work_item(&row("pending"), &no_approve, None);
        assert!(!item.can_act);
        assert_eq!(item.action_kind, RefundWorkActionKind::Work);
        assert_eq!(item.next_action, "Review source, amount and beneficiary");
    }

    #[test]
    fn approved_treasury_pay_presentation_is_exact() {
        let item = refund_work_item(&row("approved"), &actor(), None);
        assert!(item.can_act);
        assert_eq!(item.queue, RefundWorkQueue::Todo);
        // Retained quirk: a payable row is an approval relationship
        // without an approval action kind.
        assert_eq!(item.action_kind, RefundWorkActionKind::Work);
        assert_eq!(item.relationships, ["approval"]);
        assert_eq!(item.responsible_queue, "Company Treasury");
        assert_eq!(item.next_action, "Review export and bank confirmation");
    }

    #[test]
    fn approved_pay_requires_treasury_scope_and_independence() {
        let mut branched = actor();
        branched.branch_id = Some("branch-1".into());
        let item = refund_work_item(&row("approved"), &branched, None);
        assert!(!item.can_act);
        assert_eq!(item.queue, RefundWorkQueue::Waiting);
        assert_eq!(item.relationships, ["team"]);

        let mut departmental = actor();
        departmental.department_id = Some("dept-1".into());
        assert!(!refund_work_item(&row("approved"), &departmental, None).can_act);

        let mut approver_actor = actor();
        approver_actor.user_id = "approver-a".into();
        assert!(!refund_work_item(&row("approved"), &approver_actor, None).can_act);

        let mut no_pay = actor();
        no_pay.has_finance_pay = false;
        assert!(!refund_work_item(&row("approved"), &no_pay, None).can_act);
    }

    #[test]
    fn reviewable_exceptions_route_to_the_independent_approver() {
        let mut approved = row("approved");
        approved.reviewable_exceptions = 2;
        let item = refund_work_item(&approved, &actor(), None);
        assert!(item.can_act);
        assert_eq!(item.action_kind, RefundWorkActionKind::Approval);
        assert_eq!(item.queue, RefundWorkQueue::Todo);
        assert_eq!(item.responsible_queue, "Independent Finance approver");
        assert_eq!(
            item.next_action,
            "Review bank result before releasing a failed instruction"
        );
        assert_eq!(item.relationships, ["approval"]);

        // Without finance.approve the exception is not actionable, but
        // the retained responsible-queue/next-action wording still
        // follows reviewException only when the permission holds.
        let mut no_approve = actor();
        no_approve.has_finance_approve = false;
        let item = refund_work_item(&approved, &no_approve, None);
        assert!(item.can_act);
        assert_eq!(item.action_kind, RefundWorkActionKind::Work);
        assert_eq!(item.responsible_queue, "Company Treasury");
        assert_eq!(item.next_action, "Review export and bank confirmation");
    }

    #[test]
    fn settled_rows_stay_completed_through_every_branch() {
        let mut settled = row("settled");
        settled.outstanding_minor = 0;
        let item = refund_work_item(&settled, &actor(), None);
        assert!(!item.can_act);
        assert_eq!(item.queue, RefundWorkQueue::Completed);
        assert_eq!(item.action_kind, RefundWorkActionKind::Work);
        assert_eq!(item.responsible_queue, "Company Treasury");
        assert_eq!(item.next_action, "Review export and bank confirmation");
        assert_eq!(item.relationships, ["team"]);
        assert_eq!(item.detail, "Party One · THB 0.00 remaining");

        // Retained quirk: a settled row with a reviewable exception is
        // actionable and approval-kinded, yet stays completed.
        settled.reviewable_exceptions = 1;
        let item = refund_work_item(&settled, &actor(), None);
        assert!(item.can_act);
        assert_eq!(item.queue, RefundWorkQueue::Completed);
        assert_eq!(item.action_kind, RefundWorkActionKind::Approval);
        assert_eq!(item.responsible_queue, "Independent Finance approver");
        assert_eq!(
            item.next_action,
            "Review bank result before releasing a failed instruction"
        );
        assert_eq!(item.relationships, ["approval"]);
    }

    #[test]
    fn uncertain_instructions_add_the_detail_suffix() {
        let mut uncertain = row("pending");
        uncertain.uncertain_count = 1;
        let item = refund_work_item(&uncertain, &actor(), None);
        assert_eq!(
            item.detail,
            "Party One · THB 100.00 remaining · Bank result uncertain"
        );
    }

    #[test]
    fn drained_source_capability_downgrades_exactly_the_retained_fields() {
        let drained = source(false);
        let item = refund_work_item(&row("pending"), &actor(), Some(&drained));
        assert!(!item.can_act);
        assert_eq!(item.action_kind, RefundWorkActionKind::Work);
        assert_eq!(item.queue, RefundWorkQueue::Waiting);
        assert_eq!(item.next_action, "Review refund history");
        assert_eq!(item.relationships, ["team"]);
        assert_eq!(item.responsible_queue, "Independent Finance approver");
        assert_eq!(item.title, "Refund · R-1");

        let mut settled = row("settled");
        settled.outstanding_minor = 0;
        settled.reviewable_exceptions = 1;
        let item = refund_work_item(&settled, &actor(), Some(&drained));
        assert!(!item.can_act);
        assert_eq!(item.queue, RefundWorkQueue::Completed);
        assert_eq!(item.action_kind, RefundWorkActionKind::Work);
        assert_eq!(item.next_action, "Review refund history");
        assert_eq!(item.relationships, ["team"]);
        assert_eq!(item.responsible_queue, "Independent Finance approver");

        // A settle-existing fact and an absent (disabled) fact admit.
        let admitted = source(true);
        assert!(refund_work_item(&row("pending"), &actor(), Some(&admitted)).can_act);
        assert!(refund_work_item(&row("pending"), &actor(), None).can_act);
    }

    #[test]
    fn pending_wording_wins_over_the_exception_wording() {
        let mut pending = row("pending");
        pending.reviewable_exceptions = 3;
        let item = refund_work_item(&pending, &actor(), None);
        assert_eq!(item.next_action, "Review source, amount and beneficiary");
        assert_eq!(item.responsible_queue, "Independent Finance approver");
    }

    #[test]
    fn deny_to_empty_covers_read_and_any_history_gates() {
        let admitted = RefundWorkPurchaseAccess {
            any_history: true,
            enforced: true,
        };
        assert!(!denied(&actor(), None));
        assert!(!denied(&actor(), Some(&admitted)));

        let mut unreadable = actor();
        unreadable.has_finance_read = false;
        assert!(denied(&unreadable, None));
        assert!(denied(&unreadable, Some(&admitted)));

        let historyless = RefundWorkPurchaseAccess {
            any_history: false,
            ..admitted
        };
        assert!(denied(&actor(), Some(&historyless)));
    }

    #[test]
    fn plan_selection_is_enforced_work_else_all() {
        let enforced = RefundWorkPurchaseAccess {
            any_history: true,
            enforced: true,
        };
        let shadow = RefundWorkPurchaseAccess {
            enforced: false,
            ..enforced
        };
        assert_eq!(
            refund_work_plan_kind(Some(&enforced)),
            REFUND_OBLIGATION_WORK_KIND
        );
        assert_eq!(
            refund_work_plan_kind(Some(&shadow)),
            REFUND_OBLIGATION_ALL_KIND
        );
        assert_eq!(refund_work_plan_kind(None), REFUND_OBLIGATION_ALL_KIND);
        for kind in [REFUND_OBLIGATION_WORK_KIND, REFUND_OBLIGATION_ALL_KIND] {
            let statement = read_statement(kind).expect("registered refund work plan");
            assert_eq!(statement.bind_count, 6, "{kind} bind count");
            let sql = plan_sql(kind);
            assert!(!sql.contains('?'), "{kind} renumbered");
            for index in 1..=6 {
                assert!(sql.contains(&format!("${index}")), "{kind} ${index}");
            }
        }
    }

    #[test]
    fn same_person_and_money_match_the_retained_helpers() {
        let base = actor();
        assert!(!base.same_person(None));
        assert!(base.same_person(Some("payer-a")));
        assert!(!base.same_person(Some("someone-else")));
        let mut aliased = actor();
        aliased.person_user_ids = vec!["creator-a".into()];
        assert!(aliased.same_person(Some("creator-a")));

        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(10_700), "107.00");
        assert_eq!(minor_to_decimal(-250), "-2.50");
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use erpx_platform_runtime_server::public::postgres::{
        MigrationTrack, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use sqlx::Connection;

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch-1','branch','one','Branch One','company','company','branch-1','active',1),\
             ('branch-2','branch','two','Branch Two','company','company','branch-2','active',1);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','C-1','Party One','THB',0,0);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','maker',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES \
             ('acct-cash','chart-1','company','1000','Cash','asset','THB',0,0),\
             ('acct-balance','chart-1','company','2100','Refund balance','liability','THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue','THB',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-12-31',0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,created_by,created_at,updated_at) VALUES \
             ('inv-1','company','party-1','receivable','INV-1','2026-11-01','2026-11-10','THB',10000,700,10700,10700,'acct-balance','acct-rev','maker',1,1);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('wh-1','company','branch-1','WH-1','Main warehouse','active',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
             ('order-1','company','branch-1',NULL,'sales','S-1','party-1','wh-1','THB','2026-11-01','2026-11-10',10000,700,'maker',1,1),\
             ('order-2','company','branch-2',NULL,'sales','S-2','party-1','wh-1','THB','2026-11-01','2026-11-10',8000,0,'maker',1,1);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at) VALUES \
             ('ful-1','order-1','F-1','2026-11-02','maker',1),\
             ('ful-2','order-2','F-2','2026-11-02','maker',1),\
             ('ful-3','order-1','F-3','2026-11-02','maker',1),\
             ('ful-4','order-1','F-4','2026-11-02','maker',1);\
             INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,subtotal_minor,tax_minor,total_minor,requested_by,created_at,updated_at) VALUES \
             ('ret-1','company','branch-1','order-1','ful-1','inv-1','customer_return','R-1','2026-11-03','Defect',10000,700,10700,'maker-a',1,1),\
             ('ret-2','company','branch-2','order-2','ful-2','inv-1','customer_return','R-2','2026-11-03','Defect',8000,0,8000,'maker-b',1,1),\
             ('ret-3','company','branch-1','order-1','ful-3','inv-1','customer_return','R-3','2026-11-03','Defect',5000,0,5000,'maker-c',1,1),\
             ('ret-4','company','branch-1','order-1','ful-4','inv-1','customer_return','R-4','2026-11-03','Defect',7000,0,7000,'maker-a',1,1);\
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,base_amount_minor,base_outstanding_minor,status,approval_reason,approved_by,created_by,created_at,updated_at) VALUES \
             ('ref-branch2','company','branch-2','dept-2','ret-2','inv-1','party-1','outgoing','THB','chart-1','acct-balance',8000,8000,8000,8000,'pending',NULL,NULL,'creator-b',100,4000),\
             ('ref-pending','company','branch-1','dept-1','ret-1','inv-1','party-1','outgoing','THB','chart-1','acct-balance',10000,10000,10000,10000,'pending',NULL,NULL,'creator-a',100,3000),\
             ('ref-approved','company','branch-1','dept-1','ret-3','inv-1','party-1','outgoing','THB','chart-1','acct-balance',5000,5000,5000,5000,'approved','Reviewed source','approver-a','creator-b',100,2000),\
             ('ref-settled','company','branch-1',NULL,'ret-4','inv-1','party-1','outgoing','THB','chart-1','acct-balance',7000,0,7000,0,'settled','Reviewed source','approver-a','creator-a',100,1000);\
             INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,status,export_hash,prepared_by,created_at,updated_at) VALUES \
             ('ins-pending-prepared','ref-pending','company',1000,'2026-11-05','acct-cash','acct-cash','prepared',NULL,'payer-a',1,1),\
             ('ins-pending-unknown','ref-pending','company',2000,'2026-11-05','acct-cash','acct-cash','unknown','hash-unknown','other-preparer',1,1),\
             ('ins-approved-exported','ref-approved','company',1000,'2026-11-05','acct-cash','acct-cash','exported','hash-exported','other-preparer',1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn refund_work_rows_scope_deny_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let holding = actor();
            let shadow = RefundWorkPurchaseAccess {
                any_history: true,
                enforced: false,
            };
            let enforced = RefundWorkPurchaseAccess {
                enforced: true,
                ..shadow
            };

            // Enforcement disabled: the all-rows plan in retained
            // updated-at order, with joined return/party facts and the
            // retained instruction counters for this actor.
            let rows = read_refund_work_rows(&mut transaction, &holding, None)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(
                ids,
                ["ref-branch2", "ref-pending", "ref-approved", "ref-settled"]
            );
            let pending = rows.iter().find(|row| row.id == "ref-pending").unwrap();
            assert_eq!(pending.return_number.as_deref(), Some("R-1"));
            assert_eq!(pending.party_name, "Party One");
            assert_eq!(pending.return_requested_by.as_deref(), Some("maker-a"));
            assert_eq!(pending.uncertain_count, 1);
            assert_eq!(pending.reviewable_exceptions, 1);
            let pending_item = refund_work_item(pending, &holding, None);
            assert_eq!(pending_item.title, "Refund · R-1");
            assert_eq!(
                pending_item.detail,
                "Party One · THB 100.00 remaining · Bank result uncertain"
            );
            assert!(pending_item.can_act);
            assert_eq!(pending_item.queue, RefundWorkQueue::Todo);
            assert_eq!(pending_item.next_action, "Review source, amount and beneficiary");

            let approved = rows.iter().find(|row| row.id == "ref-approved").unwrap();
            assert_eq!(approved.reviewable_exceptions, 1);
            assert_eq!(approved.uncertain_count, 0);
            let approved_item = refund_work_item(approved, &holding, None);
            assert!(approved_item.can_act);
            assert_eq!(approved_item.action_kind, RefundWorkActionKind::Approval);
            assert_eq!(
                approved_item.next_action,
                "Review bank result before releasing a failed instruction"
            );

            let settled = rows.iter().find(|row| row.id == "ref-settled").unwrap();
            let settled_item = refund_work_item(settled, &holding, None);
            assert_eq!(settled_item.queue, RefundWorkQueue::Completed);
            assert!(!settled_item.can_act);

            // Shadow mode runs the same all-rows plan.
            let shadow_rows = read_refund_work_rows(&mut transaction, &holding, Some(&shadow))
                .await
                .unwrap();
            assert_eq!(shadow_rows.len(), 4);

            // Enforced mode without a finance/sales/supply grant: the
            // work plan's purchase filter admits no row.
            assert!(
                read_refund_work_rows(&mut transaction, &holding, Some(&enforced))
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Branch and department scope come from the retained binds.
            let mut branch_one = holding.clone();
            branch_one.branch_id = Some("branch-1".into());
            let rows = read_refund_work_rows(&mut transaction, &branch_one, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 3);
            assert!(rows.iter().all(|row| row.id != "ref-branch2"));

            let mut dept_one = holding.clone();
            dept_one.department_id = Some("dept-1".into());
            let rows = read_refund_work_rows(&mut transaction, &dept_one, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 2);
            assert!(rows.iter().all(|row| row.id == "ref-pending" || row.id == "ref-approved"));

            // Company isolation.
            let mut foreign = holding.clone();
            foreign.company_id = "another-company".into();
            assert!(
                read_refund_work_rows(&mut transaction, &foreign, None)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Deny-to-empty owner gates: no rows and no error.
            let mut unreadable = holding.clone();
            unreadable.has_finance_read = false;
            assert!(
                read_refund_work_rows(&mut transaction, &unreadable, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let historyless = RefundWorkPurchaseAccess {
                any_history: false,
                enforced: false,
            };
            assert!(
                read_refund_work_rows(&mut transaction, &holding, Some(&historyless))
                    .await
                    .unwrap()
                    .is_empty()
            );

            // A malformed company fails closed instead of reaching SQL.
            let mut malformed = holding.clone();
            malformed.company_id = "bad company".into();
            match read_refund_work_rows(&mut transaction, &malformed, None)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "FINANCE_REFUND_WORK_ACTOR_INVALID");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            transaction.rollback().await.unwrap();

            // Grant the finance package (grant + matching event in one
            // transaction, as the deferred audit trigger requires),
            // then the enforced work plan admits the same rows.
            {
                let mut grant = connection.begin().await.unwrap();
                sqlx::query(
                    "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES \
                     ('company','finance',1,'active',0,NULL,1,'fixture','test:finance-history',0)",
                )
                .execute(&mut *grant)
                .await
                .unwrap();
                sqlx::query(
                    r#"INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES ('evt-1','company','finance','fixture','test',NULL,'{"companyId":"company","packageId":"finance","packageVersion":1,"state":"active","startsAt":0,"endsAt":null,"version":1,"reason":"fixture","evidence":"test:finance-history"}',0)"#,
                )
                .execute(&mut *grant)
                .await
                .unwrap();
                grant.commit().await.unwrap();
            }
            let mut transaction = connection.begin().await.unwrap();
            let rows = read_refund_work_rows(&mut transaction, &holding, Some(&enforced))
                .await
                .unwrap();
            assert_eq!(rows.len(), 4);

            // A drained per-row source fact downgrades at presentation.
            let drained = RefundSourcePurchaseFact {
                capability: "finance.banking".into(),
                settle_existing: false,
                history: true,
            };
            let pending = rows.iter().find(|row| row.id == "ref-pending").unwrap();
            let item = refund_work_item(pending, &holding, Some(&drained));
            assert!(!item.can_act);
            assert_eq!(item.action_kind, RefundWorkActionKind::Work);
            assert_eq!(item.queue, RefundWorkQueue::Waiting);
            assert_eq!(item.next_action, "Review refund history");
            assert_eq!(item.relationships, ["team"]);

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
