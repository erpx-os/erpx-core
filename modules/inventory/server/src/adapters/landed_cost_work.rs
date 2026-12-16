//! Native Inventory landed-cost work-rows port for Work Projection F4.
//!
//! Owner-local Rust port of the retained TypeScript `landedCostWork` read
//! (`adapters/inventory-landed-costs.ts`):
//!
//! 1. deny-to-empty owner gates: no `finance.read`, or a department-scoped
//!    actor, returns no rows without touching the database — exactly the
//!    retained adapter's first line;
//! 2. purchase admission: a resolved `landedCostSourceAccess` fact whose
//!    `history` axis is false also returns no rows (the retained adapter
//!    carries the same `access && !access.history` guard; its
//!    `requireLandedCostPurchasedRead` helper throws `PACKAGE_REQUIRED`
//!    first, which Work Projection treats as a skipped source, so the
//!    empty vec is the snapshot-equivalent outcome — see the binding
//!    contract on [`read_landed_cost_work_rows`]); `None` is the
//!    enforcement-disabled fact and admits. The retained presentation
//!    never reads the fact's `new_work`/`settle_existing` axes, so they
//!    cannot gate `canAct` here either;
//! 3. the retained lane-17 work-rows plan
//!    ([`LaneReadKind::LandedCostWorkRows`]) executes unchanged on the
//!    caller's connection — Company/branch binds in the retained order,
//!    the status allow-list and the purchase-source `EXISTS` witness stay
//!    inside the plan, so a cost whose receipt witness no longer matches
//!    never surfaces;
//! 4. [`landed_cost_work_item`] is the byte-exact presentation mapper of
//!    the retained inline mapper (title/detail/href/queue/action kind/
//!    canAct/responsible queue/next action/relationships, including the
//!    `Date.parse(cost_date + 'T23:59:59Z')` due time and the two-decimal
//!    money rendering). The retained row carries no blocker.
//!
//! Beta-skip and the production `inventory` module gate are Work
//! Projection job-construction concerns (`work-items.ts` builds the
//! "Inventory landed costs" job only for non-beta actors behind the
//! module gate); they are not re-decided here.
use crate::adapters::native_lane_17::domain::{LaneReadKind, valid_id};
use crate::adapters::native_lane_17::postgres::numbered_owner_sql;
use crate::adapters::transit_work::due_at_millis as midnight_millis;
use crate::domain::landed_costs::valid_date;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on every row.
pub const LANDED_COST_WORK_TYPE: &str = "landed_cost";

/// The retained lane-17 read plan this port executes (bind count 3:
/// Company, branch, branch).
pub const LANDED_COST_WORK_ROWS_KIND: &str = "landed_cost_work_rows";

/// The actor facts the retained owner function reads, projected by the
/// binding from its authorized work context. `person_user_ids` carries
/// the retained `iam.personUserIds` aliases: [`same_person`] is user-id
/// equality or alias membership, exactly the retained `samePerson`
/// helper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedCostWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub has_finance_read: bool,
    pub has_finance_approve: bool,
}

impl LandedCostWorkActor {
    /// Retained `samePerson(actor, candidate)`: a null persisted
    /// candidate is never the same person.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }
}

/// The resolved `landedCostSourceAccess` axes: the conjunction over
/// `supply.advanced-inventory`, `supply.receiving` and `supply.stock`
/// of each purpose. The opaque `revision` the TS fact also carries is
/// never read by `landedCostWork` and is not reproduced here. The
/// binding resolves this fact on the same connection (enforcement mode
/// plus the retained current-assignment revalidation), exactly as the
/// retained `landedCostSourceAccess` does; `None` means enforcement is
/// disabled. Only `history` gates rows: the retained presentation
/// ignores `new_work` and `settle_existing` entirely.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LandedCostSourceAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// One typed lane-17 work row: every field the retained mapper reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedCostWorkRow {
    pub id: String,
    pub number: String,
    pub order_number: String,
    pub fulfillment_number: String,
    pub currency: String,
    pub amount_minor: i64,
    pub status: String,
    pub cost_date: String,
    pub created_by: String,
    pub updated_at: i64,
}

/// The retained queue vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LandedCostWorkQueue {
    Todo,
    Waiting,
    Completed,
}

impl LandedCostWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
        }
    }
}

/// The retained `actionKind` vocabulary: only a submitted row the actor
/// may review is an approval action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LandedCostWorkActionKind {
    Approval,
    Work,
}

impl LandedCostWorkActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Work => "work",
        }
    }
}

/// The exact presentation row of the retained inline mapper. There is
/// no blocker: the retained object sets none.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LandedCostWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: LandedCostWorkQueue,
    pub can_act: bool,
    pub action_kind: LandedCostWorkActionKind,
    /// `Date.parse(cost_date + 'T23:59:59Z')` in epoch milliseconds; an
    /// unparseable cost date (never produced by the retained writers)
    /// is 0.
    pub due_at: i64,
    pub responsible_queue: &'static str,
    pub next_action: &'static str,
    pub relationships: Vec<&'static str>,
}

/// Owner-side deny-to-empty gate, in retained order: the adapter
/// returned `[]` for a department scope or a missing `finance.read`
/// before the purchase fact was read, and `[]` again when the resolved
/// purchase fact carried no `history`.
fn denied(actor: &LandedCostWorkActor, access: Option<&LandedCostSourceAccess>) -> bool {
    !actor.has_finance_read
        || actor.department_id.is_some()
        || access.is_some_and(|access| !access.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_LANDED_COST_WORK_ACTOR_INVALID",
        "Use one bounded Inventory landed-cost work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_LANDED_COST_WORK_UNAVAILABLE",
        "The Inventory landed-cost work rows are unavailable.",
    )
}

/// Retained `minorToDecimal(amount_minor)` at the default scale of 2.
pub fn minor_to_decimal(amount_minor: i64) -> String {
    let absolute = amount_minor.unsigned_abs();
    let sign = if amount_minor < 0 { "-" } else { "" };
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

/// Epoch milliseconds for `Date.parse(cost_date + 'T23:59:59Z')`.
pub fn due_at_millis(cost_date: &str) -> i64 {
    if !valid_date(cost_date) {
        return 0;
    }
    midnight_millis(cost_date) + 86_399_000
}

/// Byte-exact Rust port of the retained inline `landedCostWork`
/// mapper, including its precedence: only `submitted`/`approved` rows
/// are open, only a Company-scoped (`branch_id` unset) independent
/// Finance approver may act, and only an actionable submitted row is
/// an approval action.
pub fn landed_cost_work_item(
    row: &LandedCostWorkRow,
    actor: &LandedCostWorkActor,
) -> LandedCostWorkItem {
    let same_person = actor.same_person(Some(row.created_by.as_str()));
    let open = matches!(row.status.as_str(), "submitted" | "approved");
    let can_review = actor.branch_id.is_none() && actor.has_finance_approve && !same_person;
    let can_act = open && can_review;
    let mut relationships = Vec::new();
    if same_person {
        relationships.push("requested");
    }
    if can_act {
        relationships.push("approval");
    }
    if !same_person {
        relationships.push("team");
    }
    LandedCostWorkItem {
        id: row.id.clone(),
        kind: LANDED_COST_WORK_TYPE,
        title: format!("Landed cost · {}", row.number),
        detail: format!(
            "{} · {} · {} {}",
            row.order_number,
            row.fulfillment_number,
            row.currency,
            minor_to_decimal(row.amount_minor)
        ),
        href: format!("/landed-costs/{}", row.id),
        status: row.status.clone(),
        updated_at: row.updated_at,
        queue: if open {
            if can_act {
                LandedCostWorkQueue::Todo
            } else {
                LandedCostWorkQueue::Waiting
            }
        } else {
            LandedCostWorkQueue::Completed
        },
        can_act,
        action_kind: if row.status == "submitted" && can_act {
            LandedCostWorkActionKind::Approval
        } else {
            LandedCostWorkActionKind::Work
        },
        due_at: due_at_millis(&row.cost_date),
        responsible_queue: if open {
            "Independent Company Finance approver"
        } else {
            "Finance"
        },
        next_action: if row.status == "submitted" {
            "Review allocation evidence and approve or reject"
        } else if row.status == "approved" {
            "Post the approved value adjustment and journal"
        } else {
            "Review retained accounting evidence"
        },
        relationships,
    }
}

fn map_row(row: sqlx::postgres::PgRow) -> Result<LandedCostWorkRow, Error> {
    Ok(LandedCostWorkRow {
        id: row.try_get("id")?,
        number: row.try_get("number")?,
        order_number: row.try_get("order_number")?,
        fulfillment_number: row.try_get("fulfillment_number")?,
        currency: row.try_get("currency")?,
        amount_minor: row.try_get("amount_minor")?,
        status: row.try_get("status")?,
        cost_date: row.try_get("cost_date")?,
        created_by: row.try_get("created_by")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// Read the typed landed-cost work rows for one actor on the caller's
/// connection (the caller owns the Holding transaction; no transaction
/// is opened, locked or committed here).
///
/// Binding contract for Work Projection: resolve `access` on this same
/// connection before calling — `None` only when package enforcement is
/// disabled, otherwise the `landedCostSourceAccess` axes (the
/// `supply.advanced-inventory`/`supply.receiving`/`supply.stock`
/// conjunction) with the retained current-assignment revalidation,
/// exactly as the retained `landedCostSourceAccess` does inside
/// `requireLandedCostPurchasedRead`. A denied actor (no
/// `finance.read`, department scope, or `history == false`) returns an
/// empty vec, never an error; an unavailable owner read returns
/// `Unavailable` so the snapshot degrades this source by its label.
/// Beta/module applicability is decided by the caller before invoking
/// this port.
pub async fn read_landed_cost_work_rows(
    connection: &mut PgConnection,
    actor: &LandedCostWorkActor,
    access: Option<&LandedCostSourceAccess>,
) -> Result<Vec<LandedCostWorkRow>, Error> {
    if denied(actor, access) {
        return Ok(Vec::new());
    }
    if !valid_id(&actor.company_id)
        || actor
            .branch_id
            .as_deref()
            .is_some_and(|branch| !valid_id(branch))
    {
        return Err(invalid_actor().into());
    }
    if LaneReadKind::LandedCostWorkRows.value_count() != 3 {
        return Err(unavailable().into());
    }
    let sql = numbered_owner_sql(LaneReadKind::LandedCostWorkRows);
    let branch = actor.branch_id.as_deref();
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(branch)
        .bind(branch)
        .fetch_all(&mut *connection)
        .await?;
    rows.into_iter().map(map_row).collect()
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> LandedCostWorkActor {
        LandedCostWorkActor {
            user_id: "approver-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
            has_finance_read: true,
            has_finance_approve: true,
        }
    }

    fn row(status: &str) -> LandedCostWorkRow {
        LandedCostWorkRow {
            id: "cost-1".into(),
            number: "LC-1".into(),
            order_number: "P-1".into(),
            fulfillment_number: "F-1".into(),
            currency: "THB".into(),
            amount_minor: 12_345,
            status: status.into(),
            cost_date: "2026-11-10".into(),
            created_by: "creator-a".into(),
            updated_at: 42,
        }
    }

    #[test]
    fn presentation_is_exact_for_an_actionable_submitted_review() {
        let item = landed_cost_work_item(&row("submitted"), &actor());
        assert_eq!(item.id, "cost-1");
        assert_eq!(item.kind, "landed_cost");
        assert_eq!(item.title, "Landed cost · LC-1");
        assert_eq!(item.detail, "P-1 · F-1 · THB 123.45");
        assert_eq!(item.href, "/landed-costs/cost-1");
        assert_eq!(item.status, "submitted");
        assert_eq!(item.updated_at, 42);
        assert_eq!(item.queue.as_str(), "todo");
        assert!(item.can_act);
        assert_eq!(item.action_kind.as_str(), "approval");
        assert_eq!(item.due_at, 1_794_355_199_000);
        assert_eq!(
            item.responsible_queue,
            "Independent Company Finance approver"
        );
        assert_eq!(
            item.next_action,
            "Review allocation evidence and approve or reject"
        );
        assert_eq!(item.relationships, ["approval", "team"]);
    }

    #[test]
    fn approved_rows_are_actionable_work_but_never_approval_actions() {
        let item = landed_cost_work_item(&row("approved"), &actor());
        assert!(item.can_act);
        assert_eq!(item.queue.as_str(), "todo");
        assert_eq!(item.action_kind.as_str(), "work");
        assert_eq!(
            item.next_action,
            "Post the approved value adjustment and journal"
        );
        assert_eq!(item.relationships, ["approval", "team"]);
    }

    #[test]
    fn review_requires_company_scope_finance_approve_and_independence() {
        // Branch-scoped approvers only ever wait: review is Company-only.
        let mut branch_scoped = actor();
        branch_scoped.branch_id = Some("branch-1".into());
        let item = landed_cost_work_item(&row("submitted"), &branch_scoped);
        assert!(!item.can_act);
        assert_eq!(item.queue.as_str(), "waiting");
        assert_eq!(item.action_kind.as_str(), "work");
        assert_eq!(item.relationships, ["team"]);

        let mut without_approve = actor();
        without_approve.has_finance_approve = false;
        let item = landed_cost_work_item(&row("submitted"), &without_approve);
        assert!(!item.can_act);
        assert_eq!(item.queue.as_str(), "waiting");
        assert_eq!(item.relationships, ["team"]);

        // The creator never reviews their own cost, by id or by alias.
        let mut creator = actor();
        creator.user_id = "creator-a".into();
        let item = landed_cost_work_item(&row("submitted"), &creator);
        assert!(!item.can_act);
        assert_eq!(item.relationships, ["requested"]);

        let mut aliased = actor();
        aliased.person_user_ids = vec!["creator-a".into()];
        let item = landed_cost_work_item(&row("approved"), &aliased);
        assert!(!item.can_act);
        assert_eq!(item.queue.as_str(), "waiting");
        assert_eq!(item.relationships, ["requested"]);
    }

    #[test]
    fn terminal_rows_are_completed_finance_retained_evidence() {
        for status in ["posted", "rejected", "cancelled"] {
            let item = landed_cost_work_item(&row(status), &actor());
            assert_eq!(item.queue.as_str(), "completed", "{status}");
            assert!(!item.can_act, "{status}");
            assert_eq!(item.action_kind.as_str(), "work", "{status}");
            assert_eq!(item.responsible_queue, "Finance", "{status}");
            assert_eq!(
                item.next_action, "Review retained accounting evidence",
                "{status}"
            );
            assert_eq!(item.relationships, ["team"], "{status}");
        }
    }

    #[test]
    fn deny_to_empty_covers_read_department_and_history_gates() {
        let admitted = LandedCostSourceAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        };
        assert!(!denied(&actor(), None));
        assert!(!denied(&actor(), Some(&admitted)));

        // Draining purchase axes never gate rows: history alone decides.
        let draining = LandedCostSourceAccess {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        assert!(!denied(&actor(), Some(&draining)));

        let mut unreadable = actor();
        unreadable.has_finance_read = false;
        assert!(denied(&unreadable, None));

        let mut department = actor();
        department.department_id = Some("dept-1".into());
        assert!(denied(&department, Some(&admitted)));

        let historyless = LandedCostSourceAccess {
            history: false,
            ..admitted
        };
        assert!(denied(&actor(), Some(&historyless)));
    }

    #[test]
    fn money_and_due_render_like_the_retained_helpers() {
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(50), "0.50");
        assert_eq!(minor_to_decimal(100), "1.00");
        assert_eq!(minor_to_decimal(12_345), "123.45");
        assert_eq!(minor_to_decimal(-250), "-2.50");
        assert_eq!(minor_to_decimal(-5), "-0.05");
        assert_eq!(due_at_millis("1970-01-01"), 86_399_000);
        assert_eq!(due_at_millis("2026-11-10"), 1_794_355_199_000);
        assert_eq!(due_at_millis("2026-13-40"), 0);
        assert_eq!(due_at_millis(""), 0);
    }

    #[test]
    fn statement_reuses_the_registered_lane17_work_rows_plan() {
        assert_eq!(
            LANDED_COST_WORK_ROWS_KIND,
            LaneReadKind::LandedCostWorkRows.as_str()
        );
        assert_eq!(LaneReadKind::LandedCostWorkRows.value_count(), 3);
        let sql = numbered_owner_sql(LaneReadKind::LandedCostWorkRows);
        assert!(sql.starts_with("SELECT c.*,f.number fulfillment_number"));
        assert!(sql.contains("c.company_id=$1"));
        assert!(sql.contains("($2::text IS NULL OR c.branch_id=$3)"));
        assert!(
            sql.contains("c.status IN ('submitted','approved','rejected','cancelled','posted')")
        );
        assert!(sql.contains("actual_cost.id=c.id"));
        assert!(sql.contains("ORDER BY c.updated_at DESC"));
        assert!(!sql.contains('?'));
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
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
             ('branch-3','branch','three','Branch Three','company','branch-3');\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('ch-1','company','Chart','THB','maker',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES \
             ('acc-1','ch-1','company','100','Cash','asset',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('sup-1','company','supplier','SUP','Supplier','THB',0,0);\
             INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES \
             ('company','ch-1','THB','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('wh-1','company','branch-1','WH-1','Warehouse One','active',1),\
             ('wh-2','company','branch-2','WH-2','Warehouse Two','active',1),\
             ('wh-3','company','branch-3','WH-3','Warehouse Three','active',1);\
             INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES \
             ('prod-1','company','P-1','Widget','pcs',100,0,'active',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
             ('ord-1','company','branch-1',NULL,'purchase','PO-1','sup-1','wh-1','THB','2026-11-01','2026-11-10',100,0,'maker',1,1),\
             ('ord-2','company','branch-2',NULL,'purchase','PO-2','sup-1','wh-2','THB','2026-11-01','2026-11-10',100,0,'maker',1,1),\
             ('ord-3','company','branch-3',NULL,'purchase','PO-3','sup-1','wh-3','THB','2026-11-01','2026-11-10',100,0,'maker',1,1);\
             INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES \
             ('ol-1','ord-1','prod-1','Widget',1000,0,100,0,100,0,0),\
             ('ol-2','ord-2','prod-1','Widget',1000,0,100,0,100,0,0),\
             ('ol-3','ord-3','prod-1','Widget',1000,0,100,0,100,0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at) VALUES \
             ('ful-1','ord-1','F-1','2026-11-02','maker',1),\
             ('ful-2','ord-2','F-2','2026-11-02','maker',1),\
             ('ful-3','ord-3','F-3','2026-11-02','maker',1),\
             ('ful-x','ord-1','F-X','2026-11-03','maker',1);\
             INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) VALUES \
             ('fl-1','ful-1','ol-1',1000,100,100,0),\
             ('fl-2','ful-2','ol-2',1000,100,100,0),\
             ('fl-3','ful-3','ol-3',1000,100,100,0);\
             INSERT INTO inventory_landed_costs(id,company_id,branch_id,fulfillment_id,number,cost_date,description,allocation_method,amount_minor,currency,credit_account_id,status,version,created_by,created_at,updated_at) VALUES \
             ('cost-a','company','branch-1','ful-1','LC-A','2026-11-10','Freight','quantity',12345,'THB','acc-1','submitted',1,'creator-a',1,3000),\
             ('cost-b','company','branch-1','ful-1','LC-B','2026-11-09','Duty','quantity',100,'THB','acc-1','approved',2,'creator-b',1,2000),\
             ('cost-c','company','branch-2','ful-2','LC-C','2026-11-08','Freight','quantity',999,'THB','acc-1','posted',3,'creator-c',1,1000),\
             ('cost-d','company','branch-3','ful-3','LC-D','2026-11-07','Freight','quantity',50,'THB','acc-1','rejected',2,'creator-d',1,4000),\
             ('cost-x','company','branch-1','ful-x','LC-X','2026-11-10','Freight','quantity',700,'THB','acc-1','submitted',1,'creator-a',1,5000);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn landed_cost_work_rows_scope_deny_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let holding = actor();

            // Holding scope, enforcement disabled: retained updated-desc
            // order. `cost-x` sits on a fulfillment without lines, so the
            // plan's purchase-source witness excludes it.
            let rows = read_landed_cost_work_rows(&mut transaction, &holding, None)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["cost-d", "cost-a", "cost-b", "cost-c"]);
            let submitted = rows.iter().find(|row| row.id == "cost-a").unwrap();
            assert_eq!(submitted.amount_minor, 12_345);
            assert_eq!(submitted.order_number, "PO-1");
            assert_eq!(submitted.fulfillment_number, "F-1");
            let submitted_item = landed_cost_work_item(submitted, &holding);
            assert_eq!(submitted_item.title, "Landed cost · LC-A");
            assert_eq!(submitted_item.detail, "PO-1 · F-1 · THB 123.45");
            assert!(submitted_item.can_act);
            assert_eq!(submitted_item.action_kind.as_str(), "approval");
            assert_eq!(submitted_item.due_at, due_at_millis("2026-11-10"));

            let approved = rows.iter().find(|row| row.id == "cost-b").unwrap();
            let approved_item = landed_cost_work_item(approved, &holding);
            assert!(approved_item.can_act);
            assert_eq!(approved_item.action_kind.as_str(), "work");
            assert_eq!(
                approved_item.next_action,
                "Post the approved value adjustment and journal"
            );

            let done = rows.iter().find(|row| row.id == "cost-c").unwrap();
            let done_item = landed_cost_work_item(done, &holding);
            assert_eq!(done_item.queue.as_str(), "completed");
            assert!(!done_item.can_act);
            assert_eq!(done_item.responsible_queue, "Finance");

            // Branch scope comes from the retained plan's binds, and a
            // branch-scoped approver may only wait.
            let mut branch_one = holding.clone();
            branch_one.branch_id = Some("branch-1".into());
            let rows = read_landed_cost_work_rows(&mut transaction, &branch_one, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 2);
            let item = landed_cost_work_item(&rows[0], &branch_one);
            assert!(!item.can_act);
            assert_eq!(item.queue.as_str(), "waiting");
            assert_eq!(item.relationships, ["team"]);

            let mut branch_three = holding.clone();
            branch_three.branch_id = Some("branch-3".into());
            let rows = read_landed_cost_work_rows(&mut transaction, &branch_three, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, "cost-d");

            // Company isolation.
            let mut foreign = holding.clone();
            foreign.company_id = "another-company".into();
            assert!(
                read_landed_cost_work_rows(&mut transaction, &foreign, None)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Deny-to-empty owner gates: no SQL and no error.
            let mut department = holding.clone();
            department.department_id = Some("dept-1".into());
            assert!(
                read_landed_cost_work_rows(&mut transaction, &department, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut unreadable = holding.clone();
            unreadable.has_finance_read = false;
            assert!(
                read_landed_cost_work_rows(&mut transaction, &unreadable, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let historyless = LandedCostSourceAccess {
                new_work: true,
                settle_existing: true,
                history: false,
            };
            assert!(
                read_landed_cost_work_rows(&mut transaction, &holding, Some(&historyless))
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Draining purchase (history retained) keeps every row and
            // the submitted row stays actionable: the retained
            // presentation never reads the other axes.
            let draining = LandedCostSourceAccess {
                new_work: false,
                settle_existing: false,
                history: true,
            };
            let rows = read_landed_cost_work_rows(&mut transaction, &holding, Some(&draining))
                .await
                .unwrap();
            assert_eq!(rows.len(), 4);
            let submitted = rows.iter().find(|row| row.id == "cost-a").unwrap();
            assert!(landed_cost_work_item(submitted, &holding).can_act);

            // A malformed company fails closed instead of reaching SQL.
            let mut malformed = holding.clone();
            malformed.company_id = "bad company".into();
            match read_landed_cost_work_rows(&mut transaction, &malformed, None)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "INVENTORY_LANDED_COST_WORK_ACTOR_INVALID");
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
