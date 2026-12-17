//! Native Finance supplier-batch work-rows port for Work Projection F4.
//!
//! Owner-local Rust port of the retained TypeScript `supplierBatchWork`
//! read (procurement adapter `supplier-payments.ts` `supplierBatchWork`
//! over `application/supplier-payments.ts` `work()` +
//! `domain/supplier-payments.ts` `supplierBatchWorkItems`, with the
//! source-only options read from the finance repository
//! `supplier-payment-repository.ts` `list(forWork)`):
//!
//! 1. deny-to-empty owner gates, in retained outcome order: no
//!    `finance.read`, a branch- or department-scoped context (Company
//!    treasury only), or a resolved aggregate purchase fact with no
//!    `history` axis across `finance.banking` and
//!    `finance.inventory-valuation` returns no rows without touching
//!    the database — exactly the retained adapter/application lines;
//! 2. the retained work-list read executes on the caller's connection
//!    through the crate's registered `finance_rd_supplier_batch_work_list`
//!    plan (binds `[company, source_only]`; the `source_only` bind is
//!    the retained `supplierPaymentSourceOptions` verdict: true when
//!    banking history is absent but valuation history carries the
//!    source, false in disabled mode or with banking history), in
//!    plan order (`updated_at DESC`, uncapped);
//! 3. [`supplier_batch_work_item`] is the byte-exact presentation
//!    mapper of the retained `supplierBatchWorkItems` plus the
//!    retained adapter settle-existing post-map: without
//!    settle-existing every item is rewritten to `canAct=false`,
//!    `actionKind="work"`, queue `waiting` (completed stays
//!    completed), next action `"Review supplier payment history"`,
//!    relationships `["team"]` — leaving every other field at its
//!    base value, exactly like the retained object spread.
//!
//! SQL provenance: the plan text is the crate's registered native
//! read plan (`native_finance_read_sql`), renumbered `?` -> `$n` in
//! bind order; no statement text is retyped here. The pre-existing
//! inline-SQL `list_supplier_batches` workspace helper in
//! `supplier_batch.rs` is a separate command/workspace surface and is
//! not reused by this port.
//!
//! Beta-skip and the production `procurement` module gate are Work
//! Projection job-construction concerns (`work-items.ts` builds the
//! "Supplier payment batches" job only for non-beta actors behind the
//! `procurement` module gate); they are not re-decided here.
use crate::adapters::native_finance_read_sql::{RD_SUPPLIER_BATCH_WORK_LIST, read_statement};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on every row.
pub const SUPPLIER_BATCH_WORK_TYPE: &str = "supplier_batch";

/// The registered work-list plan this port executes (bind count 2:
/// company, source-only flag).
pub const SUPPLIER_BATCH_WORK_LIST_KIND: &str = RD_SUPPLIER_BATCH_WORK_LIST;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// The actor facts both retained owner functions read, projected by
/// the binding from its authorized work context. `person_user_ids`
/// carries the retained `iam.personUserIds` aliases:
/// [`SupplierBatchWorkActor::same_person`] is user-id equality or
/// alias membership, exactly the retained `samePerson` helper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBatchWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub has_finance_read: bool,
    pub has_finance_write: bool,
    pub has_finance_approve: bool,
    pub has_finance_pay: bool,
}

impl SupplierBatchWorkActor {
    /// Retained `samePerson(actor, candidate)`: a missing candidate
    /// is never the same person.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }
}

/// The resolved aggregate purchase axes the retained adapter reads on
/// the work path: `supplierPaymentWorkAccess` over
/// `finance.banking` and `finance.inventory-valuation`, already
/// intersected with the retained current-assignment revalidation
/// (`financeSourceAccess`), aggregated with `some` across the two
/// capabilities. The binding resolves this fact on the same
/// connection (enforcement mode + current-assignment scope +
/// purchased accesses for both capabilities); `None` means
/// enforcement is disabled and leaves the rows untouched. The
/// separate `source_only` read bind is resolved by the binding from
/// the retained `supplierPaymentSourceOptions` verdict (banking
/// history absent ⇒ source-only) and passed to
/// [`read_supplier_batch_work_rows`] directly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SupplierBatchPurchaseAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained history gate: a purchase without history contributes no
/// items at all.
pub fn purchase_visible(purchase: Option<&SupplierBatchPurchaseAccess>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "SUPPLIER_BATCH_WORK_ACTOR_INVALID",
        "Use one bounded supplier payment batch work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLIER_BATCH_WORK_UNAVAILABLE",
        "The supplier payment batch work rows are unavailable.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn bounded_text(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 512 && !value.chars().any(char::is_control)
}

fn stamp_ok(value: i64) -> bool {
    (0..=MAX_SAFE).contains(&value)
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let Ok(year) = value[0..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<u32>() else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// One supplier payment batch work row, as projected by the work-list
/// plan (`b.*` plus the pending/failed/unknown instruction counters).
/// Only the columns the retained work mapping reads are retained;
/// branch/department never scope batches (Company treasury only).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBatchWorkRow {
    pub id: String,
    pub planned_date: String,
    pub currency: String,
    pub pending_count: i64,
    pub failed_count: i64,
    pub unknown_count: i64,
    pub status: String,
    pub updated_at: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub exported_by: Option<String>,
}

impl SupplierBatchWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = valid_id(&self.id)
            && valid_date(&self.planned_date)
            && bounded_text(&self.currency)
            && stamp_ok(self.pending_count)
            && stamp_ok(self.failed_count)
            && stamp_ok(self.unknown_count)
            && matches!(
                self.status.as_str(),
                "draft" | "approved" | "exported" | "cancelled"
            )
            && stamp_ok(self.updated_at)
            && bounded_text(&self.created_by)
            && self.approved_by.as_deref().is_none_or(bounded_text)
            && self.exported_by.as_deref().is_none_or(bounded_text);
        if valid { Ok(()) } else { Err(unavailable()) }
    }

    pub fn needs_retry(&self) -> bool {
        self.failed_count > 0
    }

    /// Retained `completed`: cancelled, or exported with no pending
    /// instruction and no failed retry.
    pub fn completed(&self) -> bool {
        self.status == "cancelled"
            || (self.status == "exported" && self.pending_count == 0 && !self.needs_retry())
    }

    /// Retained base `canAct` before any purchase overlay, with the
    /// retained operator precedence: retry preparation by the writer
    /// first, then the draft approver branch, then the payer branch
    /// or the exported-batch approver branch.
    pub fn can_act(&self, actor: &SupplierBatchWorkActor) -> bool {
        if self.completed() {
            return false;
        }
        if self.needs_retry() && actor.has_finance_write {
            return true;
        }
        if self.status == "draft" {
            actor.has_finance_approve && !actor.same_person(Some(self.created_by.as_str()))
        } else {
            (actor.has_finance_pay
                && !actor.same_person(Some(self.created_by.as_str()))
                && !actor.same_person(self.approved_by.as_deref()))
                || (self.status == "exported"
                    && actor.has_finance_approve
                    && !actor.same_person(self.exported_by.as_deref()))
        }
    }

    /// Retained base `actionKind`: `approval` only for an actionable
    /// draft with no retry pending, else `work`.
    pub fn action_kind(&self, actor: &SupplierBatchWorkActor) -> &'static str {
        if self.status == "draft" && !self.needs_retry() && self.can_act(actor) {
            "approval"
        } else {
            "work"
        }
    }
}

/// The exact presentation row of the retained mapper plus the
/// retained settle-existing post-map, consolidated so a Work
/// Projection binding cannot drop a field: `queue`/`can_act`/
/// `action_kind`/`next_action`/`relationships` are the
/// purchase-redacted facts (the drain rewrites all five, leaving
/// title/detail/href/status/updated/responsible at base values).
/// The retained item sets no blocker, due date or flow, so none is
/// invented here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBatchWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub title: &'static str,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub action_kind: &'static str,
    pub responsible_queue: &'static str,
    pub next_action: String,
    pub relationships: Vec<&'static str>,
}

/// Byte-exact Rust port of the retained `supplierBatchWorkItems`
/// mapper plus the adapter settle-existing post-map.
pub fn supplier_batch_work_item(
    row: &SupplierBatchWorkRow,
    actor: &SupplierBatchWorkActor,
    purchase: Option<&SupplierBatchPurchaseAccess>,
) -> SupplierBatchWorkItem {
    let completed = row.completed();
    let can_act = row.can_act(actor);
    let detail = format!(
        "{} · {} · {} pending · {} failed with an unpaid source{}",
        row.planned_date,
        row.currency,
        row.pending_count,
        row.failed_count,
        if row.unknown_count > 0 {
            " · Bank result uncertain"
        } else {
            ""
        }
    );
    let base = SupplierBatchWorkItem {
        id: row.id.clone(),
        kind: SUPPLIER_BATCH_WORK_TYPE,
        title: "Supplier payment batch",
        detail,
        href: format!("/finance/supplier-batches/{}", row.id),
        status: if completed {
            "completed".to_owned()
        } else {
            row.status.clone()
        },
        updated_at: row.updated_at,
        queue: if completed {
            "completed"
        } else if can_act {
            "todo"
        } else {
            "waiting"
        },
        can_act,
        action_kind: row.action_kind(actor),
        responsible_queue: if row.needs_retry() {
            "Company Finance preparer"
        } else if row.status == "draft" {
            "Independent Finance approver"
        } else {
            "Company Treasury / Finance review"
        },
        next_action: if row.needs_retry() {
            "Review failed instructions and prepare payment for the remaining source balance"
                .to_owned()
        } else if row.status == "draft" {
            "Review invoices, amounts and beneficiary details".to_owned()
        } else {
            "Review export and each bank result".to_owned()
        },
        relationships: vec![if can_act { "approval" } else { "team" }],
    };
    match purchase {
        Some(purchase) if !purchase.settle_existing => SupplierBatchWorkItem {
            queue: if completed { "completed" } else { "waiting" },
            can_act: false,
            action_kind: "work",
            next_action: "Review supplier payment history".to_owned(),
            relationships: vec!["team"],
            ..base
        },
        _ => base,
    }
}

/// Map scoped rows to work items, applying the retained purchase
/// stages in order: a purchase without history contributes no items
/// at all; otherwise the settle-existing drain rewrites per
/// [`supplier_batch_work_item`]. Row order is preserved exactly as
/// the owner read returned it (`updated_at DESC`).
pub fn supplier_batch_work_items(
    rows: &[SupplierBatchWorkRow],
    actor: &SupplierBatchWorkActor,
    purchase: Option<&SupplierBatchPurchaseAccess>,
) -> Vec<SupplierBatchWorkItem> {
    if !purchase_visible(purchase) {
        return Vec::new();
    }
    rows.iter()
        .map(|row| supplier_batch_work_item(row, actor, purchase))
        .collect()
}

/// Owner-side deny-to-empty gate, in retained order: `finance.read`
/// denial, branch/department scope (Company treasury only), and the
/// purchase history gate all return no rows before any SQL.
fn denied(actor: &SupplierBatchWorkActor, purchase: Option<&SupplierBatchPurchaseAccess>) -> bool {
    !actor.has_finance_read
        || actor.branch_id.is_some()
        || actor.department_id.is_some()
        || !purchase_visible(purchase)
}

fn plan_sql(kind: &str) -> String {
    let statement = read_statement(kind).expect("supplier batch work plan must be registered");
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

fn map_row(row: sqlx::postgres::PgRow) -> Result<SupplierBatchWorkRow, Error> {
    let mapped = (|| -> Result<SupplierBatchWorkRow, sqlx::Error> {
        Ok(SupplierBatchWorkRow {
            id: row.try_get("id")?,
            planned_date: row.try_get("planned_date")?,
            currency: row.try_get("currency")?,
            pending_count: row.try_get("pending_count")?,
            failed_count: row.try_get("failed_count")?,
            unknown_count: row.try_get("unknown_count")?,
            status: row.try_get("status")?,
            updated_at: row.try_get("updated_at")?,
            created_by: row.try_get("created_by")?,
            approved_by: row.try_get("approved_by")?,
            exported_by: row.try_get("exported_by")?,
        })
    })();
    let row = mapped.map_err(Error::from)?;
    row.validate_source().map_err(Error::from)?;
    Ok(row)
}

/// Read the typed supplier-batch work rows for one actor on the
/// caller's connection (the caller owns the Holding transaction; no
/// transaction is opened, locked or committed here).
///
/// Binding contract for Work Projection: project the authorized work
/// context onto [`SupplierBatchWorkActor`] (Company treasury scope:
/// branch and department both `None`, `finance.read`/`finance.write`/
/// `finance.approve`/`finance.pay` facts, `iam.personUserIds`
/// aliases), resolve the aggregate `supply.purchasing` purchase fact
/// and the `source_only` verdict on this same connection (retained
/// `supplierPaymentWorkAccess` + `supplierPaymentSourceOptions`
/// equivalents: enforcement mode, current-scope revalidation, and
/// `finance.banking`/`finance.inventory-valuation` axes; `purchase`
/// `None` = enforcement disabled, `source_only` false then), and map
/// the rows through [`supplier_batch_work_items`]. A denied actor
/// (no `finance.read`, branch/department scope, or history-less
/// purchase) returns an empty vec, never an error; an unavailable
/// owner read returns `Unavailable`/persistence so the snapshot
/// degrades this source by its label. Beta/module applicability is
/// decided by the caller before invoking this port.
pub async fn read_supplier_batch_work_rows(
    connection: &mut PgConnection,
    actor: &SupplierBatchWorkActor,
    purchase: Option<&SupplierBatchPurchaseAccess>,
    source_only: bool,
) -> Result<Vec<SupplierBatchWorkRow>, Error> {
    if denied(actor, purchase) {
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
        || actor.user_id.is_empty()
    {
        return Err(invalid_actor().into());
    }
    let statement =
        read_statement(SUPPLIER_BATCH_WORK_LIST_KIND).ok_or_else(|| Error::from(unavailable()))?;
    if statement.bind_count != 2 {
        return Err(unavailable().into());
    }
    let rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(SUPPLIER_BATCH_WORK_LIST_KIND)))
        .bind(&actor.company_id)
        .bind(source_only)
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

    fn actor() -> SupplierBatchWorkActor {
        SupplierBatchWorkActor {
            user_id: "payer-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
            has_finance_read: true,
            has_finance_write: true,
            has_finance_approve: true,
            has_finance_pay: true,
        }
    }

    fn row(status: &str, pending: i64, failed: i64, unknown: i64) -> SupplierBatchWorkRow {
        SupplierBatchWorkRow {
            id: "batch-1".into(),
            planned_date: "2026-11-09".into(),
            currency: "THB".into(),
            pending_count: pending,
            failed_count: failed,
            unknown_count: unknown,
            status: status.into(),
            updated_at: 100,
            created_by: "creator-a".into(),
            approved_by: Some("approver-a".into()),
            exported_by: Some("exporter-a".into()),
        }
    }

    #[test]
    fn base_presentation_matches_supplier_batch_work_items() {
        let shown = supplier_batch_work_item(&row("draft", 2, 0, 0), &actor(), None);
        assert_eq!(shown.id, "batch-1");
        assert_eq!(shown.kind, "supplier_batch");
        assert_eq!(shown.title, "Supplier payment batch");
        assert_eq!(
            shown.detail,
            "2026-11-09 · THB · 2 pending · 0 failed with an unpaid source"
        );
        assert_eq!(shown.href, "/finance/supplier-batches/batch-1");
        assert_eq!(shown.status, "draft");
        assert_eq!(shown.updated_at, 100);
        assert_eq!(shown.queue, "todo");
        assert!(shown.can_act);
        assert_eq!(shown.action_kind, "approval");
        assert_eq!(shown.responsible_queue, "Independent Finance approver");
        assert_eq!(
            shown.next_action,
            "Review invoices, amounts and beneficiary details"
        );
        assert_eq!(shown.relationships, ["approval"]);

        let approved = supplier_batch_work_item(&row("approved", 1, 0, 3), &actor(), None);
        assert_eq!(approved.action_kind, "work");
        assert_eq!(
            approved.responsible_queue,
            "Company Treasury / Finance review"
        );
        assert_eq!(approved.next_action, "Review export and each bank result");
        assert_eq!(
            approved.detail,
            "2026-11-09 · THB · 1 pending · 0 failed with an unpaid source · Bank result uncertain"
        );

        let exported_open = supplier_batch_work_item(&row("exported", 1, 0, 0), &actor(), None);
        assert_eq!(exported_open.status, "exported");
        assert_eq!(exported_open.queue, "todo");

        let done = supplier_batch_work_item(&row("exported", 0, 0, 0), &actor(), None);
        assert_eq!(done.status, "completed");
        assert_eq!(done.queue, "completed");
        assert!(!done.can_act);

        let cancelled = supplier_batch_work_item(&row("cancelled", 5, 0, 0), &actor(), None);
        assert_eq!(cancelled.status, "completed");
        assert_eq!(cancelled.queue, "completed");
    }

    #[test]
    fn can_act_branches_follow_the_retained_precedence() {
        // Draft: independent approver only.
        let draft = row("draft", 1, 0, 0);
        assert!(supplier_batch_work_item(&draft, &actor(), None).can_act);
        let mut creator = actor();
        creator.user_id = "creator-a".into();
        assert!(!supplier_batch_work_item(&draft, &creator, None).can_act);
        let mut aliased = actor();
        aliased.person_user_ids = vec!["creator-a".into()];
        assert!(!supplier_batch_work_item(&draft, &aliased, None).can_act);
        let mut no_approve = actor();
        no_approve.has_finance_approve = false;
        assert!(!supplier_batch_work_item(&draft, &no_approve, None).can_act);

        // Approved: payer independent of creator and approver.
        let approved = row("approved", 1, 0, 0);
        assert!(supplier_batch_work_item(&approved, &actor(), None).can_act);
        let mut approver_actor = actor();
        approver_actor.user_id = "approver-a".into();
        assert!(!supplier_batch_work_item(&approved, &approver_actor, None).can_act);

        // Exported with pending instructions: approver independent of
        // the exporter (the payer branch also remains available).
        let exported = row("exported", 2, 0, 0);
        let mut exporter = actor();
        exporter.user_id = "exporter-a".into();
        exporter.has_finance_pay = false;
        assert!(!supplier_batch_work_item(&exported, &exporter, None).can_act);

        // Retry: the writer acts regardless of status/approver facts;
        // approver-only actors wait on a retrying draft (approval
        // action kind also requires no retry).
        let retrying = row("draft", 1, 2, 0);
        let retry = supplier_batch_work_item(&retrying, &actor(), None);
        assert!(retry.can_act);
        assert_eq!(retry.action_kind, "work");
        assert_eq!(retry.responsible_queue, "Company Finance preparer");
        assert_eq!(
            retry.next_action,
            "Review failed instructions and prepare payment for the remaining source balance"
        );
        // The draft branch still applies under retry: an independent
        // approver without write/pay acts, with work (not approval)
        // action kind because a retry is pending.
        let mut approver_only = actor();
        approver_only.has_finance_write = false;
        approver_only.has_finance_pay = false;
        let approver_retry = supplier_batch_work_item(&retrying, &approver_only, None);
        assert!(approver_retry.can_act);
        assert_eq!(approver_retry.action_kind, "work");
        assert_eq!(approver_retry.responsible_queue, "Company Finance preparer");

        let mut viewer = actor();
        viewer.has_finance_write = false;
        viewer.has_finance_pay = false;
        viewer.has_finance_approve = false;
        let blocked = supplier_batch_work_item(&retrying, &viewer, None);
        assert!(!blocked.can_act);
        assert_eq!(blocked.queue, "waiting");
        assert_eq!(blocked.responsible_queue, "Company Finance preparer");
    }

    #[test]
    fn drain_and_history_match_the_retained_adapter_overlay() {
        let draining = SupplierBatchPurchaseAccess {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        let rows = vec![row("draft", 1, 0, 0), row("exported", 0, 0, 0)];
        let drained = supplier_batch_work_items(&rows, &actor(), Some(&draining));
        assert_eq!(drained.len(), 2);
        assert!(!drained[0].can_act);
        assert_eq!(drained[0].action_kind, "work");
        assert_eq!(drained[0].queue, "waiting");
        assert_eq!(drained[0].next_action, "Review supplier payment history");
        assert_eq!(drained[0].relationships, ["team"]);
        // Completed rows keep the completed queue under the drain.
        assert_eq!(drained[1].queue, "completed");
        assert_eq!(drained[1].status, "completed");
        assert_eq!(drained[1].action_kind, "work");
        assert_eq!(drained[1].relationships, ["team"]);

        // new_work=false alone never drains (settle gate only).
        let no_new = SupplierBatchPurchaseAccess {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        assert!(
            supplier_batch_work_items(&rows, &actor(), Some(&no_new))
                .iter()
                .all(|item| item.can_act == (item.queue != "completed"))
        );

        let historyless = SupplierBatchPurchaseAccess {
            history: false,
            ..draining
        };
        assert!(supplier_batch_work_items(&rows, &actor(), Some(&historyless)).is_empty());
        assert!(purchase_visible(None));
        assert!(purchase_visible(Some(&draining)));
    }

    #[test]
    fn deny_gates_cover_read_branch_department_and_history() {
        let purchase = SupplierBatchPurchaseAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        };
        assert!(!denied(&actor(), Some(&purchase)));
        assert!(!denied(&actor(), None));

        let mut no_read = actor();
        no_read.has_finance_read = false;
        assert!(denied(&no_read, None));

        let mut branched = actor();
        branched.branch_id = Some("branch-1".into());
        assert!(denied(&branched, None));

        let mut departmented = actor();
        departmented.department_id = Some("dept-1".into());
        assert!(denied(&departmented, None));

        let historyless = SupplierBatchPurchaseAccess {
            history: false,
            ..purchase
        };
        assert!(denied(&actor(), Some(&historyless)));
    }

    #[test]
    fn work_list_plan_is_reused_verbatim_with_two_binds() {
        let statement =
            read_statement(SUPPLIER_BATCH_WORK_LIST_KIND).expect("registered work list plan");
        assert_eq!(statement.kind, RD_SUPPLIER_BATCH_WORK_LIST);
        assert_eq!(statement.bind_count, 2);
        assert_eq!(statement.sql.matches('?').count(), 2);
        assert!(statement.sql.contains("pending_count"));
        assert!(statement.sql.contains("failed_count"));
        assert!(statement.sql.contains("unknown_count"));
        assert!(statement.sql.contains("ORDER BY b.updated_at DESC"));
        assert!(!plan_sql(SUPPLIER_BATCH_WORK_LIST_KIND).contains('?'));
    }

    #[test]
    fn source_validation_rejects_terminal_or_malformed_rows() {
        assert!(row("draft", 0, 0, 0).validate_source().is_ok());
        for bad in [
            row("paid", 0, 0, 0),
            row("draft", -1, 0, 0),
            SupplierBatchWorkRow {
                planned_date: "2026-02-30".into(),
                ..row("draft", 0, 0, 0)
            },
            SupplierBatchWorkRow {
                id: String::new(),
                ..row("draft", 0, 0, 0)
            },
        ] {
            assert_eq!(bad.validate_source(), Err(unavailable()), "{bad:?}");
        }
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
             ('branch-1','branch','one','Branch One','company','company','branch-1','active',1);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','supplier','SUP-1','Supplier One','THB',0,0);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','maker',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES \
             ('acct-bank','chart-1','company','1000','Bank','asset','THB',0,0),\
             ('acct-payable','chart-1','company','2100','Payables','liability','THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,created_by,created_at,updated_at) VALUES \
             ('inv-sourced','company','party-1','payable','PINV-1','2026-11-01','2026-11-10','THB',10000,700,10700,10700,'acct-bank','acct-payable','maker',1,1),\
             ('inv-sourced-2','company','party-1','payable','PINV-2','2026-11-01','2026-11-10','THB',8000,0,8000,500,'acct-bank','acct-payable','maker',1,1),\
             ('inv-standalone','company','party-1','payable','PINV-3','2026-11-01','2026-11-10','THB',9000,0,9000,9000,'acct-bank','acct-payable','maker',1,1);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('wh-1','company','branch-1','WH-1','Main warehouse','active',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
             ('po-1','company','branch-1',NULL,'purchase','PO-1','party-1','wh-1','THB','2026-11-01','2026-11-10',10000,700,'maker',1,1),\
             ('po-2','company','branch-1',NULL,'purchase','PO-2','party-1','wh-1','THB','2026-11-01','2026-11-10',8000,0,'maker',1,1);\
             INSERT INTO commerce_fulfillments(id,order_id,invoice_id,number,fulfillment_date,created_by,created_at) VALUES \
             ('ful-1','po-1','inv-sourced','F-1','2026-11-02','maker',1),\
             ('ful-2','po-2','inv-sourced-2','F-2','2026-11-02','maker',1);\
             INSERT INTO finance_supplier_batches(id,company_id,currency,bank_account_id,planned_date,status,created_by,approved_by,approval_reason,exported_by,export_hash,version,created_at,updated_at) VALUES \
             ('batch-draft','company','THB','acct-bank','2026-11-09','draft','creator-a',NULL,NULL,NULL,NULL,1,1,100),\
             ('batch-approved','company','THB','acct-bank','2026-11-10','approved','creator-a','approver-a','Reviewed',NULL,NULL,2,1,200),\
             ('batch-retry','company','THB','acct-bank','2026-11-11','exported','creator-a','approver-a','Reviewed','exporter-a','hash-retry',3,1,300),\
             ('batch-done','company','THB','acct-bank','2026-11-12','exported','creator-a','approver-a','Reviewed','exporter-a','hash-done',3,1,400),\
             ('batch-standalone','company','THB','acct-bank','2026-11-13','draft','creator-a',NULL,NULL,NULL,NULL,1,1,500);\
             INSERT INTO finance_supplier_instructions(id,batch_id,invoice_id,invoice_version,amount_minor,beneficiary_name,beneficiary_account,status,version,created_at,updated_at) VALUES \
             ('ins-draft','batch-draft','inv-sourced',1,1000,'Supplier One','acct-1','reserved',1,1,1),\
             ('ins-approved','batch-approved','inv-sourced-2',1,8000,'Supplier One','acct-1','reserved',1,1,1),\
             ('ins-retry-failed','batch-retry','inv-sourced-2',1,500,'Supplier One','acct-1','failed',1,1,1),\
             ('ins-retry-exported','batch-retry','inv-sourced',1,1000,'Supplier One','acct-1','exported',1,1,1),\
             ('ins-standalone','batch-standalone','inv-standalone',1,9000,'Supplier One','acct-1','reserved',1,1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn supplier_batch_work_rows_scope_deny_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let holding = actor();

            // Company actor, source-only off: the work list in
            // updated_at DESC order with exact mapper facts.
            let rows = read_supplier_batch_work_rows(&mut transaction, &holding, None, false)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(
                ids,
                [
                    "batch-standalone",
                    "batch-done",
                    "batch-retry",
                    "batch-approved",
                    "batch-draft"
                ]
            );
            let items = supplier_batch_work_items(&rows, &holding, None);
            let retry = items.iter().find(|item| item.id == "batch-retry").unwrap();
            assert_eq!(
                retry.detail,
                "2026-11-11 · THB · 1 pending · 1 failed with an unpaid source"
            );
            assert_eq!(retry.queue, "todo");
            assert!(retry.can_act);
            assert_eq!(retry.action_kind, "work");
            assert_eq!(retry.responsible_queue, "Company Finance preparer");
            let done = items.iter().find(|item| item.id == "batch-done").unwrap();
            assert_eq!(done.status, "completed");
            assert_eq!(done.queue, "completed");
            assert!(!done.can_act);

            // Source-only on: the standalone-invoice batch and the
            // instruction-less completed batch drop out; sourced
            // batches remain.
            let rows = read_supplier_batch_work_rows(&mut transaction, &holding, None, true)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["batch-retry", "batch-approved", "batch-draft"]);

            // Deny gates: branch scope, department scope, no
            // finance.read, and a history-less purchase all return
            // empty without an error.
            let mut branched = actor();
            branched.branch_id = Some("branch-1".into());
            assert!(
                read_supplier_batch_work_rows(&mut transaction, &branched, None, false)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut departmented = actor();
            departmented.department_id = Some("dept-1".into());
            assert!(
                read_supplier_batch_work_rows(&mut transaction, &departmented, None, false)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut no_read = actor();
            no_read.has_finance_read = false;
            assert!(
                read_supplier_batch_work_rows(&mut transaction, &no_read, None, false)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let historyless = SupplierBatchPurchaseAccess {
                new_work: true,
                settle_existing: true,
                history: false,
            };
            assert!(
                read_supplier_batch_work_rows(
                    &mut transaction,
                    &holding,
                    Some(&historyless),
                    false
                )
                .await
                .unwrap()
                .is_empty()
            );

            // Drain over DB rows: completed stays completed, the rest wait.
            let rows = read_supplier_batch_work_rows(&mut transaction, &holding, None, false)
                .await
                .unwrap();
            let drained = supplier_batch_work_items(
                &rows,
                &holding,
                Some(&SupplierBatchPurchaseAccess {
                    new_work: false,
                    settle_existing: false,
                    history: true,
                }),
            );
            let done = drained.iter().find(|item| item.id == "batch-done").unwrap();
            assert_eq!(done.queue, "completed");
            assert_eq!(done.next_action, "Review supplier payment history");
            let draft = drained
                .iter()
                .find(|item| item.id == "batch-draft")
                .unwrap();
            assert_eq!(draft.queue, "waiting");
            assert_eq!(draft.action_kind, "work");
            assert_eq!(draft.relationships, ["team"]);

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
