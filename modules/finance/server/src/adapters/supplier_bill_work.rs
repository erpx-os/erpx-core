//! Native Finance supplier-bill work-rows port for Work Projection F4.
//!
//! Owner-local Rust port of the retained TypeScript `supplierBillWork` read
//! (`procurement` adapter `supplier-bills.ts` `supplierBillWork` +
//! `application/supplier-bills.ts` `work()` +
//! `domain/supplier-bills.ts` `billWorkItem`):
//!
//! 1. deny-to-empty owner gates: no `finance.read`, or a resolved purchase
//!    fact whose `history` axis is false, returns no rows without touching
//!    the database — exactly the retained adapter's first lines (the
//!    retained `work()` re-checks `canRead` the same way);
//! 2. the retained supplier-bill workspace read executes on the caller's
//!    connection with Company/branch/department binds in the retained order
//!    (`[company, branch, branch, department, department]`, each scope bind
//!    null-or-equal), then the retained `review|approved|returned` status
//!    filter applies. Per-row owner facts follow the retained `workFacts`:
//!    `review` rows read the eligible-independent-reviewer count, and
//!    `returned` rows read the latest bill for their primary fulfillment;
//! 3. [`supplier_bill_work_item`] is the byte-exact presentation mapper of
//!    the retained `billWorkItem` (title/detail/href/queue/canAct/blocker/
//!    responsible queue/next action/relationships), including the retained
//!    adapter's settle-existing post-map (`canAct=false`, queue `waiting`)
//!    which leaves `actionKind` and `relationships` at their pre-override
//!    values, exactly like the retained object spread.
//!
//! SQL provenance: the Finance crate registers no supplier-bill list plan
//! over `procurement_bill_matches` — its payable reads
//! (`read_supplier_bill`, the policy descriptor, and
//! `finance_rd_invoice_work_rows`) are `finance_invoices` reads bindable by
//! Company only, with no branch/department visibility and none of the
//! workspace row shape (`reference`, `order_number`, `receipt_count`), so
//! none can serve this contract. The statements below are therefore the
//! retained procurement plans `procurement_rd_supplier_bill_workspace`,
//! `procurement_rd_supplier_bill_work_eligible` and
//! `procurement_rd_latest_bill_by_fulfillment`, renumbered `?` -> `$n` in
//! bind order and otherwise unchanged. De-duplicating them into a shared
//! registry is left to the lead's binding slice (see the binding contract
//! on [`read_supplier_bill_work_rows`]).
//!
//! Beta-skip and the production `procurement` module gate are Work
//! Projection job-construction concerns (`work-items.ts` builds the
//! "Supplier invoice reviews" job only for non-beta actors behind the
//! `procurement` module gate); they are not re-decided here.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on every row.
pub const SUPPLIER_BILL_WORK_TYPE: &str = "supplier_bill";

/// Retained procurement read-plan kinds this port executes (see the module
/// SQL provenance note: the Finance registry carries no such kinds).
pub const SUPPLIER_BILL_WORKSPACE_KIND: &str = "procurement_rd_supplier_bill_workspace";
pub const SUPPLIER_BILL_WORK_ELIGIBLE_KIND: &str = "procurement_rd_supplier_bill_work_eligible";
pub const SUPPLIER_BILL_LATEST_KIND: &str = "procurement_rd_latest_bill_by_fulfillment";

const BLOCKER_REVIEWER: &str =
    "No independent Finance reviewer; Company administrator must repair role coverage";
const BLOCKER_INVOICING_OWNER: &str =
    "The purchase order invoicing owner is missing or no longer eligible. Reassign with a reason.";

/// The actor facts both retained owner functions read, projected by the
/// binding from its authorized work context. `person_user_ids` carries the
/// retained `iam.personUserIds` aliases: [`SupplierBillWorkActor::same_person`]
/// is user-id equality or alias membership, exactly the retained
/// `samePerson` helper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBillWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub has_finance_read: bool,
    pub has_finance_write: bool,
    pub has_finance_approve: bool,
    pub has_commerce_read: bool,
}

impl SupplierBillWorkActor {
    /// Retained `samePerson(actor, candidate)`: a non-string persisted
    /// candidate is never the same person.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }
}

/// The resolved `supplierBillPurchaseAccess` axes the retained adapter
/// reads on the work path. `new_work`/`revision` are never read by
/// `supplierBillWork` and are not reproduced here. The binding resolves
/// this fact on the same connection (enforcement mode + current-assignment
/// revalidation + purchased accesses for `supply.purchasing`), exactly as
/// the retained `supplierBillPurchaseAccess` does; `None` means
/// enforcement is disabled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SupplierBillPurchaseAccess {
    pub settle_existing: bool,
    pub history: bool,
}

/// The retained `resolveFlow(order)` invoicing-step facts one
/// approved/returned row reads: the step primary assignee and the step
/// blocker. Flow resolution stays with the Workflow owner; the binding
/// supplies one fact per distinct `order_id` (a missing step is the
/// all-`None` fact, exactly as the retained `step?.primary` /
/// `step?.blocker` reads).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SupplierBillFlowFact {
    pub primary_user_id: Option<String>,
    pub primary_name: Option<String>,
    pub blocker: Option<String>,
}

/// One typed supplier-bill workspace row restricted to the retained work
/// statuses, with the retained per-row owner facts and the source-level
/// settle-existing axis flattened onto the row (`None` admits, mirroring
/// `access?.settleExisting !== false`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBillWorkRow {
    pub id: String,
    pub reference: String,
    pub order_id: String,
    pub order_number: String,
    pub receipt_count: i64,
    pub currency: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub status: String,
    pub quantity_matches: bool,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub fulfillment_id: String,
    pub created_by: String,
    pub due_date: String,
    pub updated_at: i64,
    /// Retained eligible-reviewer count; read for `review` rows only.
    pub eligible_reviewers: Option<i64>,
    /// Retained latest-bill-by-fulfillment facts; read for `returned` rows
    /// only. The mapper suppresses a returned row that is not itself the
    /// latest returned bill for its fulfillment.
    pub latest_bill_id: Option<String>,
    pub latest_bill_status: Option<String>,
    pub purchase_settle_existing: Option<bool>,
}

/// The retained queue vocabulary for this source (`todo`/`waiting` only).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SupplierBillWorkQueue {
    Todo,
    Waiting,
}

impl SupplierBillWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
        }
    }
}

/// The exact presentation row of the retained `billWorkItem` mapper plus
/// the retained adapter settle-existing post-map.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SupplierBillWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub action_kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: SupplierBillWorkQueue,
    pub can_act: bool,
    /// `Date.parse(due_date + 'T00:00:00Z')` in epoch milliseconds; an
    /// unparseable due date (never produced by the retained writers) is 0.
    pub due_at: i64,
    pub blocker: Option<String>,
    pub responsible_queue: String,
    pub next_action: &'static str,
    pub relationships: Vec<&'static str>,
}

/// Owner-side deny-to-empty gate, in retained order: the adapter returned
/// `[]` for a missing `finance.read` before any purchase fact was read,
/// and `[]` again when the resolved purchase fact carried no `history`.
fn denied(actor: &SupplierBillWorkActor, access: Option<&SupplierBillPurchaseAccess>) -> bool {
    !actor.has_finance_read || access.is_some_and(|access| !access.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_SUPPLIER_BILL_WORK_ACTOR_INVALID",
        "Use one bounded Finance supplier-bill work context.",
    )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |from: usize, to: usize| -> Option<u32> {
        let part = value.get(from..to)?;
        if part.chars().count() != to - from || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse::<u32>().ok()
    };
    let (Some(year), Some(month), Some(day)) = (digits(0, 4), digits(5, 7), digits(8, 10)) else {
        return false;
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    day <= max_day
}

/// Epoch milliseconds for `Date.parse(due + 'T00:00:00Z')`.
pub fn due_at_millis(due: &str) -> i64 {
    if !valid_date(due) {
        return 0;
    }
    let parse = |range: std::ops::Range<usize>| due[range].parse::<i64>().unwrap_or(0);
    let year = parse(0..4);
    let month = parse(5..7);
    let day = parse(8..10);
    // Days-from-civil (Howard Hinnant), epoch 1970-01-01.
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = if shifted_year >= 0 {
        shifted_year
    } else {
        shifted_year - 399
    } / 400;
    let year_of_era = shifted_year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    (era * 146_097 + day_of_era - 719_468) * 86_400_000
}

/// Retained `minorToDecimal(value)` at the default scale of 2.
pub fn minor_to_decimal(minor: i128) -> String {
    let negative = minor < 0;
    let absolute = minor.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

/// Byte-exact Rust port of the retained `billWorkItem` domain mapper,
/// including the retained adapter settle-existing post-map. `flow` is the
/// retained invoicing-step fact for approved/returned rows and is ignored
/// for review rows. Returns `None` exactly where the retained mapper
/// suppresses a returned row superseded by a newer bill.
pub fn supplier_bill_work_item(
    row: &SupplierBillWorkRow,
    actor: &SupplierBillWorkActor,
    flow: Option<&SupplierBillFlowFact>,
) -> Option<SupplierBillWorkItem> {
    let correction = row.status == "returned";
    if correction
        && (row.latest_bill_id.as_deref() != Some(row.id.as_str())
            || row.latest_bill_status.as_deref() != Some("returned"))
    {
        return None;
    }
    let review = row.status == "review";
    let (mut can_act, blocker, responsible_queue, next_action) = if review {
        let can_act = actor.has_finance_write
            && actor.has_finance_approve
            && !actor.same_person(Some(row.created_by.as_str()));
        let blocker = if row.eligible_reviewers.unwrap_or(0) > 0 {
            None
        } else {
            Some(BLOCKER_REVIEWER.to_owned())
        };
        (
            can_act,
            blocker,
            "Independent Finance reviewer".to_owned(),
            if row.quantity_matches {
                "Review invoice and purchase price variance"
            } else {
                "Return invoice with quantity discrepancy"
            },
        )
    } else {
        let primary_user_id = flow.and_then(|fact| fact.primary_user_id.as_deref());
        let blocker = if correction {
            if primary_user_id.is_some() {
                None
            } else {
                Some(BLOCKER_INVOICING_OWNER.to_owned())
            }
        } else {
            flow.and_then(|fact| fact.blocker.clone())
        };
        let can_act = actor.has_finance_write
            && (!correction || actor.has_commerce_read)
            && blocker.is_none()
            && primary_user_id == Some(actor.user_id.as_str());
        let responsible = flow
            .and_then(|fact| fact.primary_name.clone())
            .unwrap_or_else(|| "Assigned purchase order invoicing owner".to_owned());
        (
            can_act,
            blocker,
            responsible,
            if correction {
                "Obtain corrected supplier invoice and resubmit from the receipt"
            } else {
                "Prepare matched AP invoice"
            },
        )
    };
    let action_kind = if review && can_act {
        "approval"
    } else {
        "work"
    };
    let relationships = vec![if can_act { "assigned" } else { "team" }];
    // Retained adapter post-map: a drained settle-existing axis closes
    // actionability without rewriting actionKind or relationships.
    if row.purchase_settle_existing == Some(false) {
        can_act = false;
    }
    Some(SupplierBillWorkItem {
        id: row.id.clone(),
        kind: SUPPLIER_BILL_WORK_TYPE,
        action_kind,
        title: format!("Supplier invoice · {}", row.reference),
        detail: format!(
            "{} · {} receipt(s) · {} {}",
            row.order_number,
            row.receipt_count,
            row.currency,
            minor_to_decimal(row.subtotal_minor as i128 + row.tax_minor as i128)
        ),
        href: if correction {
            format!("/commerce/orders/{}", row.order_id)
        } else {
            format!("/supplier-bills/{}", row.id)
        },
        status: row.status.clone(),
        updated_at: row.updated_at,
        queue: if can_act {
            SupplierBillWorkQueue::Todo
        } else {
            SupplierBillWorkQueue::Waiting
        },
        can_act,
        due_at: due_at_millis(&row.due_date),
        blocker,
        responsible_queue,
        next_action,
        relationships,
    })
}

/// Retained workspace statement (`procurement_rd_supplier_bill_workspace`),
/// renumbered to `$1..$5` in the retained bind order; see module provenance.
const WORKSPACE_SQL: &str = r#"SELECT m.*,p.name supplier_name,o.number order_number,
 COALESCE((SELECT json_agg(br.fulfillment_id ORDER BY f.fulfillment_date,f.id)::text FROM procurement_bill_match_receipts br JOIN commerce_fulfillments f ON f.id=br.fulfillment_id WHERE br.match_id=m.id),'[]') receipt_ids_json,
 (SELECT count(*) FROM procurement_bill_match_receipts br WHERE br.match_id=m.id) receipt_count
 FROM procurement_bill_matches m
 JOIN finance_parties p ON p.id=m.supplier_id
 JOIN commerce_orders o ON o.id=m.order_id
 WHERE m.company_id=$1 AND ($2::text IS NULL OR m.branch_id=$3) AND ($4::text IS NULL OR m.department_id=$5)
 AND EXISTS(SELECT 1 FROM commerce_fulfillments primary_receipt JOIN commerce_orders primary_order ON primary_order.id=primary_receipt.order_id WHERE primary_receipt.id=m.fulfillment_id AND primary_receipt.order_id=m.order_id AND primary_order.company_id=m.company_id AND primary_order.kind='purchase' AND primary_order.party_id=m.supplier_id AND primary_order.currency=m.currency)
 AND EXISTS(SELECT 1 FROM procurement_bill_match_receipts br WHERE br.match_id=m.id AND br.fulfillment_id=m.fulfillment_id)
 AND NOT EXISTS(SELECT 1 FROM procurement_bill_match_receipts br LEFT JOIN commerce_fulfillments f ON f.id=br.fulfillment_id LEFT JOIN commerce_orders o ON o.id=f.order_id WHERE br.match_id=m.id AND (o.id IS NULL OR o.kind<>'purchase' OR o.company_id<>m.company_id OR o.party_id<>m.supplier_id OR o.currency<>m.currency))
 ORDER BY m.updated_at DESC"#;

/// Retained eligible-reviewer statement
/// (`procurement_rd_supplier_bill_work_eligible`), renumbered to `$1..$5`.
const ELIGIBLE_SQL: &str = "SELECT count(DISTINCT c.user_id) n FROM assignments c WHERE c.company_id=$1 AND iam_assignment_active(c.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(c.role,c.company_id,'finance.write') AND iam_role_allows(c.role,c.company_id,'finance.approve') AND (c.scope_kind='holding' OR (c.scope_kind='branch' AND c.scope_node_id=$2) OR (c.scope_kind='department' AND c.scope_node_id=$3)) AND c.user_id<>$4 AND NOT EXISTS(SELECT 1 FROM iam_members cm JOIN iam_members creator ON creator.company_id=cm.company_id AND creator.person_id=cm.person_id WHERE cm.company_id=c.company_id AND cm.user_id=c.user_id AND creator.user_id=$5)";

/// Retained latest-bill statement (`procurement_rd_latest_bill_by_fulfillment`).
const LATEST_SQL: &str = "SELECT id,status FROM procurement_bill_matches WHERE fulfillment_id=$1 ORDER BY (status<>'returned') DESC,created_at DESC,id DESC LIMIT 1";

fn work_status(status: &str) -> bool {
    matches!(status, "review" | "approved" | "returned")
}

fn map_row(
    row: sqlx::postgres::PgRow,
    access: Option<&SupplierBillPurchaseAccess>,
) -> Result<SupplierBillWorkRow, Error> {
    Ok(SupplierBillWorkRow {
        id: row.try_get("id")?,
        reference: row.try_get("reference")?,
        order_id: row.try_get("order_id")?,
        order_number: row.try_get("order_number")?,
        receipt_count: row.try_get("receipt_count")?,
        currency: row.try_get("currency")?,
        subtotal_minor: row.try_get("subtotal_minor")?,
        tax_minor: row.try_get("tax_minor")?,
        status: row.try_get("status")?,
        quantity_matches: row.try_get("quantity_matches")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        fulfillment_id: row.try_get("fulfillment_id")?,
        created_by: row.try_get("created_by")?,
        due_date: row.try_get("due_date")?,
        updated_at: row.try_get("updated_at")?,
        eligible_reviewers: None,
        latest_bill_id: None,
        latest_bill_status: None,
        purchase_settle_existing: access.map(|fact| fact.settle_existing),
    })
}

/// Read the typed supplier-bill work rows for one actor on the caller's
/// connection (the caller owns the Holding transaction; no transaction is
/// opened, locked or committed here).
///
/// Binding contract for Work Projection: resolve `access` on this same
/// connection before calling — `None` only when package enforcement is
/// disabled, otherwise the `supplierBillPurchaseAccess` axes
/// (`supply.purchasing` settle-existing/history) with the retained
/// current-assignment revalidation for `finance.read`. A denied actor
/// (no `finance.read`, or `history == false`) returns an empty vec, never
/// an error; an unavailable owner read returns `Unavailable` so the
/// snapshot degrades this source by its label. For each returned
/// approved/returned row the binding resolves the Workflow order flow's
/// invoicing step into a [`SupplierBillFlowFact`] keyed by `order_id` and
/// passes it to [`supplier_bill_work_item`]; review rows need no flow
/// fact. Beta/module applicability is decided by the caller before
/// invoking this port. The lead's binding slice should also de-duplicate
/// the three statement texts above into the shared plan registry.
pub async fn read_supplier_bill_work_rows(
    connection: &mut PgConnection,
    actor: &SupplierBillWorkActor,
    access: Option<&SupplierBillPurchaseAccess>,
) -> Result<Vec<SupplierBillWorkRow>, Error> {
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
    let rows = sqlx::query(sqlx::AssertSqlSafe(WORKSPACE_SQL))
        .bind(&actor.company_id)
        .bind(branch)
        .bind(branch)
        .bind(department)
        .bind(department)
        .fetch_all(&mut *connection)
        .await?;
    let mut work = Vec::new();
    for row in rows {
        let mut row = map_row(row, access)?;
        if !work_status(&row.status) {
            continue;
        }
        if row.status == "review" {
            let eligible: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(ELIGIBLE_SQL))
                .bind(&actor.company_id)
                .bind(&row.branch_id)
                .bind(row.department_id.as_deref())
                .bind(&row.created_by)
                .bind(&row.created_by)
                .fetch_optional(&mut *connection)
                .await?;
            row.eligible_reviewers = Some(eligible.unwrap_or(0));
        } else if row.status == "returned" {
            let latest: Option<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(LATEST_SQL))
                .bind(&row.fulfillment_id)
                .fetch_optional(&mut *connection)
                .await?;
            if let Some((id, status)) = latest {
                row.latest_bill_id = Some(id);
                row.latest_bill_status = Some(status);
            }
        }
        work.push(row);
    }
    Ok(work)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> SupplierBillWorkActor {
        SupplierBillWorkActor {
            user_id: "reviewer-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
            has_finance_read: true,
            has_finance_write: true,
            has_finance_approve: true,
            has_commerce_read: true,
        }
    }

    fn row(status: &str) -> SupplierBillWorkRow {
        SupplierBillWorkRow {
            id: "bill-1".into(),
            reference: "INV-1".into(),
            order_id: "order-a".into(),
            order_number: "PO-A".into(),
            receipt_count: 2,
            currency: "THB".into(),
            subtotal_minor: 10_000,
            tax_minor: 700,
            status: status.into(),
            quantity_matches: true,
            branch_id: "branch-1".into(),
            department_id: Some("dept-1".into()),
            fulfillment_id: "ful-a".into(),
            created_by: "creator-a".into(),
            due_date: "2026-11-10".into(),
            updated_at: 42,
            eligible_reviewers: Some(1),
            latest_bill_id: None,
            latest_bill_status: None,
            purchase_settle_existing: None,
        }
    }

    fn flow(primary: Option<&str>) -> SupplierBillFlowFact {
        SupplierBillFlowFact {
            primary_user_id: primary.map(str::to_owned),
            primary_name: primary.map(|id| format!("Name {id}")),
            blocker: None,
        }
    }

    #[test]
    fn review_presentation_is_exact_for_an_independent_reviewer() {
        let item = supplier_bill_work_item(&row("review"), &actor(), None).unwrap();
        assert_eq!(item.id, "bill-1");
        assert_eq!(item.kind, "supplier_bill");
        assert_eq!(item.action_kind, "approval");
        assert_eq!(item.title, "Supplier invoice · INV-1");
        assert_eq!(item.detail, "PO-A · 2 receipt(s) · THB 107.00");
        assert_eq!(item.href, "/supplier-bills/bill-1");
        assert_eq!(item.status, "review");
        assert_eq!(item.updated_at, 42);
        assert_eq!(item.queue.as_str(), "todo");
        assert!(item.can_act);
        assert_eq!(item.due_at, 1_794_268_800_000);
        assert_eq!(item.blocker, None);
        assert_eq!(item.responsible_queue, "Independent Finance reviewer");
        assert_eq!(
            item.next_action,
            "Review invoice and purchase price variance"
        );
        assert_eq!(item.relationships, ["assigned"]);
    }

    #[test]
    fn review_next_action_and_blocker_follow_quantity_and_eligibility() {
        let mut variance = row("review");
        variance.quantity_matches = false;
        let item = supplier_bill_work_item(&variance, &actor(), None).unwrap();
        assert_eq!(item.next_action, "Return invoice with quantity discrepancy");

        let mut drained = row("review");
        drained.eligible_reviewers = Some(0);
        let item = supplier_bill_work_item(&drained, &actor(), None).unwrap();
        assert!(item.can_act);
        assert_eq!(item.blocker.as_deref(), Some(BLOCKER_REVIEWER));

        // The retained helper treats a missing count as zero reviewers.
        let mut missing = row("review");
        missing.eligible_reviewers = None;
        assert_eq!(
            supplier_bill_work_item(&missing, &actor(), None)
                .unwrap()
                .blocker
                .as_deref(),
            Some(BLOCKER_REVIEWER)
        );
    }

    #[test]
    fn review_requires_write_approve_and_an_independent_person() {
        let review = row("review");

        let mut creator_actor = actor();
        creator_actor.user_id = "creator-a".into();
        let own = supplier_bill_work_item(&review, &creator_actor, None).unwrap();
        assert!(!own.can_act);
        assert_eq!(own.action_kind, "work");
        assert_eq!(own.queue.as_str(), "waiting");
        assert_eq!(own.relationships, ["team"]);

        // Alias membership is the retained same-person rule.
        let mut aliased = actor();
        aliased.person_user_ids = vec!["creator-a".into()];
        assert!(
            !supplier_bill_work_item(&review, &aliased, None)
                .unwrap()
                .can_act
        );

        let mut preparer = actor();
        preparer.has_finance_approve = false;
        assert!(
            !supplier_bill_work_item(&review, &preparer, None)
                .unwrap()
                .can_act
        );

        let mut readonly = actor();
        readonly.has_finance_write = false;
        assert!(
            !supplier_bill_work_item(&review, &readonly, None)
                .unwrap()
                .can_act
        );
    }

    #[test]
    fn approved_rows_follow_the_invoicing_flow_primary_and_blocker() {
        let approved = row("approved");
        let owner = flow(Some("reviewer-a"));
        let item = supplier_bill_work_item(&approved, &actor(), Some(&owner)).unwrap();
        assert!(item.can_act);
        assert_eq!(item.href, "/supplier-bills/bill-1");
        assert_eq!(item.next_action, "Prepare matched AP invoice");
        assert_eq!(item.responsible_queue, "Name reviewer-a");
        assert_eq!(item.action_kind, "work");

        let other = flow(Some("someone-else"));
        let item = supplier_bill_work_item(&approved, &actor(), Some(&other)).unwrap();
        assert!(!item.can_act);
        assert_eq!(item.blocker, None);
        assert_eq!(item.responsible_queue, "Name someone-else");

        let blocked = SupplierBillFlowFact {
            primary_user_id: Some("reviewer-a".into()),
            primary_name: Some("Name reviewer-a".into()),
            blocker: Some("Period closed".into()),
        };
        let item = supplier_bill_work_item(&approved, &actor(), Some(&blocked)).unwrap();
        assert!(!item.can_act);
        assert_eq!(item.blocker.as_deref(), Some("Period closed"));

        // A missing invoicing step reads as no primary and no blocker.
        let item = supplier_bill_work_item(&approved, &actor(), None).unwrap();
        assert!(!item.can_act);
        assert_eq!(item.blocker, None);
        assert_eq!(
            item.responsible_queue,
            "Assigned purchase order invoicing owner"
        );
    }

    #[test]
    fn returned_rows_suppress_superseded_bills_and_route_to_the_order() {
        let mut returned = row("returned");
        returned.latest_bill_id = Some("bill-1".into());
        returned.latest_bill_status = Some("returned".into());
        let owner = flow(Some("reviewer-a"));
        let item = supplier_bill_work_item(&returned, &actor(), Some(&owner)).unwrap();
        assert!(item.can_act);
        assert_eq!(item.href, "/commerce/orders/order-a");
        assert_eq!(
            item.next_action,
            "Obtain corrected supplier invoice and resubmit from the receipt"
        );
        assert_eq!(item.blocker, None);

        // Correction also requires commerce.read for actionability.
        let mut no_commerce = actor();
        no_commerce.has_commerce_read = false;
        let item = supplier_bill_work_item(&returned, &no_commerce, Some(&owner)).unwrap();
        assert!(!item.can_act);
        assert_eq!(item.blocker, None);

        // No eligible invoicing primary surfaces the retained blocker.
        let item = supplier_bill_work_item(&returned, &actor(), Some(&flow(None))).unwrap();
        assert!(!item.can_act);
        assert_eq!(item.blocker.as_deref(), Some(BLOCKER_INVOICING_OWNER));

        // Any newer bill for the fulfillment suppresses the returned row.
        let mut superseded = returned.clone();
        superseded.latest_bill_id = Some("bill-2".into());
        assert!(supplier_bill_work_item(&superseded, &actor(), Some(&owner)).is_none());
        let mut recaptured = returned.clone();
        recaptured.latest_bill_status = Some("review".into());
        assert!(supplier_bill_work_item(&recaptured, &actor(), Some(&owner)).is_none());
        let mut unfetched = returned.clone();
        unfetched.latest_bill_id = None;
        unfetched.latest_bill_status = None;
        assert!(supplier_bill_work_item(&unfetched, &actor(), Some(&owner)).is_none());
    }

    #[test]
    fn settle_existing_drain_closes_action_without_rewriting_kind_or_relationships() {
        let mut review = row("review");
        review.purchase_settle_existing = Some(false);
        let item = supplier_bill_work_item(&review, &actor(), None).unwrap();
        assert!(!item.can_act);
        assert_eq!(item.queue.as_str(), "waiting");
        assert_eq!(item.action_kind, "approval");
        assert_eq!(item.relationships, ["assigned"]);

        let mut admitted = row("review");
        admitted.purchase_settle_existing = Some(true);
        assert!(
            supplier_bill_work_item(&admitted, &actor(), None)
                .unwrap()
                .can_act
        );
    }

    #[test]
    fn deny_to_empty_covers_read_and_history_gates() {
        let admitted = SupplierBillPurchaseAccess {
            settle_existing: true,
            history: true,
        };
        assert!(!denied(&actor(), None));
        assert!(!denied(&actor(), Some(&admitted)));

        let mut unreadable = actor();
        unreadable.has_finance_read = false;
        assert!(denied(&unreadable, None));
        assert!(denied(&unreadable, Some(&admitted)));

        let historyless = SupplierBillPurchaseAccess {
            history: false,
            ..admitted
        };
        assert!(denied(&actor(), Some(&historyless)));
    }

    #[test]
    fn money_and_due_date_formatting_match_the_retained_helpers() {
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(10700), "107.00");
        assert_eq!(minor_to_decimal(-250), "-2.50");
        assert_eq!(due_at_millis("1970-01-01"), 0);
        assert_eq!(due_at_millis("2026-11-10"), 1_794_268_800_000);
        assert_eq!(due_at_millis("2026-13-40"), 0);
        assert_eq!(due_at_millis("2026-02-30"), 0);
        assert_eq!(due_at_millis(""), 0);
    }

    #[test]
    fn work_status_filter_is_the_retained_triple() {
        assert!(work_status("review"));
        assert!(work_status("approved"));
        assert!(work_status("returned"));
        assert!(!work_status("invoiced"));
        assert!(!work_status("posted"));
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use erpx_platform_shared_server::public::FailureKind;
    use sqlx::Connection;

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = erpx_platform_runtime_server::public::postgres::load_migrations(
            &root,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
        )
        .await
        .unwrap();
        erpx_platform_runtime_server::public::postgres::migrate_database(
            pool,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
            &files,
        )
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','one','Branch One','company','branch-1'),\
             ('branch-2','branch','two','Branch Two','company','branch-2'),\
             ('dept-1','department','dept-one','Dept One','company','branch-1'),\
             ('dept-2','department','dept-two','Dept Two','company','branch-2');\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,version,created_at,updated_at) VALUES \
             ('supplier-1','company','supplier','SUP-1','Supplier One','THB',1,0,0);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('wh-1','company','branch-1','WH-1','Main warehouse','active',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) VALUES \
             ('order-a','company','branch-1','dept-1','purchase','PO-A','supplier-1','wh-1','THB','2026-10-01','2026-11-01','','confirmed',10000,700,NULL,1,'creator-a','creator-a',0,0),\
             ('order-b','company','branch-2','dept-2','purchase','PO-B','supplier-1','wh-1','THB','2026-10-01','2026-11-01','','confirmed',8000,0,NULL,1,'creator-b','creator-b',0,0),\
             ('order-c','company','branch-1','dept-1','purchase','PO-C','supplier-1','wh-1','THB','2026-10-01','2026-11-01','','confirmed',6000,0,NULL,1,'creator-c','creator-c',0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,journal_id,invoice_id,version) VALUES \
             ('ful-a','order-a','GR-A','2026-10-05','creator-a',0,NULL,NULL,1),\
             ('ful-a2','order-a','GR-A2','2026-10-06','creator-a',0,NULL,NULL,1),\
             ('ful-a3','order-a','GR-A3','2026-10-07','creator-a',0,NULL,NULL,1),\
             ('ful-b','order-b','GR-B','2026-10-05','creator-b',0,NULL,NULL,1),\
             ('ful-c','order-c','GR-C','2026-10-05','creator-c',0,NULL,NULL,1),\
             ('ful-c2','order-c','GR-C2','2026-10-06','creator-c',0,NULL,NULL,1);\
             INSERT INTO procurement_bill_matches(id,company_id,branch_id,department_id,order_id,fulfillment_id,supplier_id,currency,chart_id,clearing_account_id,payable_account_id,tax_account_id,reference,invoice_date,due_date,evidence,expected_subtotal_minor,subtotal_minor,tax_minor,quantity_matches,variance_account_id,reviewed_by,review_reason,invoice_id,status,version,created_by,created_at,updated_at) VALUES \
             ('bill-review','company','branch-1','dept-1','order-a','ful-a','supplier-1','THB','chart','clearing','payable','tax','INV-1','2026-10-10','2026-11-10','Invoice evidence',10000,10000,700,TRUE,NULL,NULL,NULL,NULL,'review',1,'creator-a',100,3000),\
             ('bill-approved','company','branch-1','dept-1','order-a','ful-a2','supplier-1','THB','chart','clearing','payable','tax','INV-2','2026-10-10','2026-11-11','Invoice evidence',5000,5000,350,TRUE,NULL,NULL,NULL,NULL,'approved',2,'creator-b',100,2000),\
             ('bill-invoiced','company','branch-1','dept-1','order-a','ful-a3','supplier-1','THB','chart','clearing','payable','tax','INV-3','2026-10-10','2026-11-12','Invoice evidence',4000,4000,0,TRUE,NULL,NULL,NULL,NULL,'invoiced',2,'creator-b',100,2500),\
             ('bill-returned','company','branch-1','dept-1','order-c','ful-c','supplier-1','THB','chart','clearing','payable','tax','INV-4','2026-10-10','2026-11-13','Invoice evidence',6000,6000,0,TRUE,NULL,NULL,NULL,NULL,'returned',2,'creator-c',100,1500),\
             ('bill-recaptured','company','branch-1','dept-1','order-c','ful-c','supplier-1','THB','chart','clearing','payable','tax','INV-5','2026-10-12','2026-11-14','Corrected invoice evidence',6000,6000,0,TRUE,NULL,NULL,NULL,NULL,'review',1,'creator-d',200,1200),\
             ('bill-branch2','company','branch-2','dept-2','order-b','ful-b','supplier-1','THB','chart','clearing','payable','tax','INV-6','2026-10-10','2026-11-10','Invoice evidence',8000,8000,0,FALSE,NULL,NULL,NULL,NULL,'review',1,'creator-b',100,4000);\
             INSERT INTO procurement_bill_match_receipts(id,match_id,fulfillment_id,captured_version,active) VALUES \
             ('bill-review-receipt-0','bill-review','ful-a',1,TRUE),\
             ('bill-review-receipt-1','bill-review','ful-a3',1,TRUE),\
             ('bill-approved-receipt-0','bill-approved','ful-a2',1,TRUE),\
             ('bill-invoiced-receipt-0','bill-invoiced','ful-a3',1,FALSE),\
             ('bill-returned-receipt-0','bill-returned','ful-c',1,FALSE),\
             ('bill-recaptured-receipt-0','bill-recaptured','ful-c',1,TRUE),\
             ('bill-branch2-receipt-0','bill-branch2','ful-b',1,TRUE);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id) VALUES \
             ('assignment-reviewer','reviewer-a','finance_approver','[]','company','branch-1',0,4102444800000,NULL,1,'holding',NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn supplier_bill_work_rows_scope_deny_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let holding = actor();

            // Holding scope, enforcement disabled: retained updated-at order
            // minus the invoiced row the retained status filter drops.
            // bill-review links ful-a3 as a second receipt, but ful-a3 is
            // also bill-invoiced's primary fulfillment, so the foreign
            // receipt witness keeps bill-review foreign-clean only when
            // every linked receipt is a same-supplier purchase receipt.
            let rows = read_supplier_bill_work_rows(&mut transaction, &holding, None)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(
                ids,
                [
                    "bill-branch2",
                    "bill-review",
                    "bill-approved",
                    "bill-returned",
                    "bill-recaptured"
                ]
            );
            let review = rows.iter().find(|row| row.id == "bill-review").unwrap();
            assert_eq!(review.receipt_count, 2);
            assert_eq!(review.order_number, "PO-A");
            assert_eq!(review.eligible_reviewers, Some(1));
            assert_eq!(review.purchase_settle_existing, None);
            let review_item = supplier_bill_work_item(review, &holding, None).unwrap();
            assert_eq!(review_item.title, "Supplier invoice · INV-1");
            assert_eq!(review_item.detail, "PO-A · 2 receipt(s) · THB 107.00");
            assert!(review_item.can_act);
            assert_eq!(review_item.action_kind, "approval");
            assert_eq!(review_item.blocker, None);

            let branch2 = rows.iter().find(|row| row.id == "bill-branch2").unwrap();
            assert_eq!(branch2.eligible_reviewers, Some(1));
            let branch2_item = supplier_bill_work_item(branch2, &holding, None).unwrap();
            assert_eq!(
                branch2_item.next_action,
                "Return invoice with quantity discrepancy"
            );

            // The returned bill is superseded by the recaptured review for
            // the same fulfillment, so the mapper suppresses it.
            let returned = rows.iter().find(|row| row.id == "bill-returned").unwrap();
            assert_eq!(returned.latest_bill_id.as_deref(), Some("bill-recaptured"));
            assert_eq!(returned.latest_bill_status.as_deref(), Some("review"));
            assert!(supplier_bill_work_item(returned, &holding, None).is_none());

            // Branch and department scope come from the retained binds.
            let mut branch_one = holding.clone();
            branch_one.branch_id = Some("branch-1".into());
            let rows = read_supplier_bill_work_rows(&mut transaction, &branch_one, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 4);
            assert!(rows.iter().all(|row| row.id != "bill-branch2"));

            let mut dept_one = holding.clone();
            dept_one.department_id = Some("dept-1".into());
            let rows = read_supplier_bill_work_rows(&mut transaction, &dept_one, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 4);
            assert!(rows.iter().all(|row| row.id != "bill-branch2"));

            let mut dept_two = holding.clone();
            dept_two.department_id = Some("dept-2".into());
            let rows = read_supplier_bill_work_rows(&mut transaction, &dept_two, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, "bill-branch2");

            // Company isolation.
            let mut foreign = holding.clone();
            foreign.company_id = "another-company".into();
            assert!(
                read_supplier_bill_work_rows(&mut transaction, &foreign, None)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Deny-to-empty owner gates: no rows and no error.
            let mut unreadable = holding.clone();
            unreadable.has_finance_read = false;
            assert!(
                read_supplier_bill_work_rows(&mut transaction, &unreadable, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let historyless = SupplierBillPurchaseAccess {
                settle_existing: true,
                history: false,
            };
            assert!(
                read_supplier_bill_work_rows(&mut transaction, &holding, Some(&historyless))
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Draining purchase: history retains the rows and the
            // settle-existing axis closes actionability at presentation.
            let draining = SupplierBillPurchaseAccess {
                settle_existing: false,
                history: true,
            };
            let rows = read_supplier_bill_work_rows(&mut transaction, &holding, Some(&draining))
                .await
                .unwrap();
            assert_eq!(rows.len(), 5);
            let drained = rows.iter().find(|row| row.id == "bill-review").unwrap();
            assert_eq!(drained.purchase_settle_existing, Some(false));
            let drained_item = supplier_bill_work_item(drained, &holding, None).unwrap();
            assert!(!drained_item.can_act);
            assert_eq!(drained_item.queue.as_str(), "waiting");
            assert_eq!(drained_item.relationships, ["assigned"]);

            // A malformed company fails closed instead of reaching SQL.
            let mut malformed = holding.clone();
            malformed.company_id = "bad company".into();
            match read_supplier_bill_work_rows(&mut transaction, &malformed, None)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "FINANCE_SUPPLIER_BILL_WORK_ACTOR_INVALID");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
