//! Native Inventory transit work-rows port for Work Projection F4.
//!
//! Owner-local Rust port of the retained TypeScript `transitWork` read
//! (`adapters/inventory-transit.ts` + `domain/transit.ts` `transitWorkItem`):
//!
//! 1. deny-to-empty owner gates: no `inventory.read`, or a department-scoped
//!    actor, returns no rows without touching the database — exactly the
//!    retained adapter's first line;
//! 2. purchase admission: a resolved `transferSourceAccess` fact whose
//!    `history` axis is false also returns no rows (the retained adapter
//!    returns `[]` where `listTransit` would throw `PACKAGE_REQUIRED`);
//!    `None` is the enforcement-disabled fact and admits, with every
//!    presentation purchase axis unset (`access?.newWork !== false`);
//! 3. the retained transit-list read plan
//!    ([`INVENTORY_RD_TRANSIT_LIST`]) executes unchanged on the caller's
//!    connection — Company/branch binds in the retained order, so a branch
//!    actor only ever sees rows touching that branch;
//! 4. [`transit_work_item`] is the byte-exact presentation mapper of the
//!    retained `transitWorkItem` domain function (title/detail/href/
//!    queue/canAct/blocker/responsible queue/next action/relationships).
//!
//! Beta-skip and the production `inventory` module gate are Work Projection
//! job-construction concerns (`work-items.ts` builds the "Stock in transit"
//! job only for non-beta actors behind the module gate); they are not
//! re-decided here. The binding contract for the lead is documented on
//! [`read_transit_work_rows`].
use crate::adapters::flow_purchase_guard::statement_sql;
use crate::adapters::native_command_sql::{INVENTORY_RD_TRANSIT_LIST, read_statement};
use crate::adapters::native_transfer_list::valid_id;
use crate::domain::service_initial_physical_count::valid_date;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on every row.
pub const TRANSIT_WORK_TYPE: &str = "inventory_transit";

/// The retained transit-list read plan this port executes (bind count 4:
/// Company, branch, branch, branch).
pub const TRANSIT_LIST_KIND: &str = INVENTORY_RD_TRANSIT_LIST;

const BLOCKER_SOURCE: &str =
    "No eligible source operator; Company administrator must repair role coverage";
const BLOCKER_RECEIVING: &str =
    "No independent receiving operator; Company administrator must repair role coverage";
const BLOCKER_FINANCE: &str =
    "No independent Finance reviewer; Company administrator must repair role coverage";

/// The actor facts both retained owner functions read, projected by the
/// binding from its authorized work context. `person_user_ids` carries the
/// retained `iam.personUserIds` aliases: [`same_person`] is user-id equality
/// or alias membership, exactly the retained `samePerson` helper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub has_inventory_read: bool,
    pub has_inventory_prepare: bool,
    pub has_finance_approve: bool,
}

impl TransitWorkActor {
    /// Retained `samePerson(actor, candidate)`: a null persisted candidate
    /// is never the same person.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }
}

/// The resolved `transferSourceAccess` axes the retained adapter passes to
/// every `transitWorkItem` call. `loss_settle_existing` is already the
/// retained conjunction (`supply.transfers.settleExisting &&
/// finance.inventory-valuation.settleExisting`); the opaque `revision` the
/// TS fact also carries is never read by `transitWorkItem` and is not
/// reproduced here. The binding resolves this fact on the same connection
/// (enforcement mode + current-assignment revalidation + purchased
/// accesses), exactly as the retained `transferSourceAccess` does; `None`
/// means enforcement is disabled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransitSourceAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub loss_settle_existing: bool,
    pub history: bool,
}

/// One typed transit-list row: every field `transitWorkItem` reads, plus
/// the source-level purchase axes flattened onto the row (`None` admits,
/// mirroring `access?.<axis> !== false`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitWorkRow {
    pub id: String,
    pub number: String,
    pub source_name: String,
    pub target_name: String,
    pub source_branch_id: String,
    pub target_branch_id: String,
    pub status: String,
    pub created_by: String,
    pub dispatched_by: Option<String>,
    pub receivable_count: i64,
    pub pending_losses: i64,
    pub pending_loss_authors: Vec<String>,
    pub dispatch_candidates: i64,
    pub receipt_candidates: i64,
    pub loss_candidates: i64,
    pub due_date: String,
    pub updated_at: i64,
    pub purchase_new_work: Option<bool>,
    pub purchase_settle_existing: Option<bool>,
    pub purchase_loss_settle_existing: Option<bool>,
}

/// The retained queue vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransitWorkQueue {
    Todo,
    Waiting,
    Completed,
}

impl TransitWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
        }
    }
}

/// The exact presentation row of the retained `transitWorkItem` mapper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: TransitWorkQueue,
    pub can_act: bool,
    /// `Date.parse(due_date + 'T00:00:00Z')` in epoch milliseconds; an
    /// unparseable due date (never produced by the retained writers) is 0.
    pub due_at: i64,
    pub blocker: Option<String>,
    pub responsible_queue: &'static str,
    pub next_action: &'static str,
    pub relationships: Vec<&'static str>,
}

/// Owner-side deny-to-empty gate, in retained order: the adapter returned
/// `[]` for a missing `inventory.read` or a department scope before any
/// purchase fact was read, and `[]` again when the resolved purchase fact
/// carried no `history`.
fn denied(actor: &TransitWorkActor, access: Option<&TransitSourceAccess>) -> bool {
    !actor.has_inventory_read
        || actor.department_id.is_some()
        || access.is_some_and(|access| !access.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_TRANSIT_WORK_ACTOR_INVALID",
        "Use one bounded Inventory transit work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_TRANSIT_WORK_UNAVAILABLE",
        "The Inventory transit work rows are unavailable.",
    )
}

/// Parse the transit-list plan's `pending_loss_authors` JSON text. Non-string
/// elements never satisfy the retained same-person check and are dropped,
/// exactly as the retained string-guarded `samePerson` treats them.
pub fn parse_pending_loss_authors(text: &str) -> Result<Vec<String>, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| unavailable())?;
    let items = value.as_array().ok_or_else(unavailable)?;
    Ok(items
        .iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect())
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

/// Byte-exact Rust port of the retained `transitWorkItem` domain mapper,
/// including the retained conditional precedence: an `awaiting_dispatch`
/// row is actionable only through dispatch/new-work, while every other
/// non-terminal row is actionable through receipt/settle-existing or
/// loss-review/loss-settle-existing.
pub fn transit_work_item(row: &TransitWorkRow, actor: &TransitWorkActor) -> TransitWorkItem {
    let done = matches!(row.status.as_str(), "completed" | "cancelled");
    let dispatch = actor.has_inventory_prepare
        && (actor.branch_id.is_none()
            || actor.branch_id.as_deref() == Some(row.source_branch_id.as_str()));
    let receive = row.receivable_count > 0
        && actor.has_inventory_prepare
        && (actor.branch_id.is_none()
            || actor.branch_id.as_deref() == Some(row.target_branch_id.as_str()))
        && !actor.same_person(Some(row.created_by.as_str()))
        && !actor.same_person(row.dispatched_by.as_deref());
    let loss = row.pending_losses > 0
        && actor.has_finance_approve
        && actor.branch_id.is_none()
        && !actor.same_person(row.dispatched_by.as_deref())
        && row
            .pending_loss_authors
            .iter()
            .any(|author| !actor.same_person(Some(author.as_str())));
    let can_act = !done
        && if row.status == "awaiting_dispatch" {
            dispatch && row.purchase_new_work.unwrap_or(true)
        } else {
            (receive && row.purchase_settle_existing.unwrap_or(true))
                || (loss && row.purchase_loss_settle_existing.unwrap_or(true))
        };
    let blocker = if done {
        None
    } else if row.status == "awaiting_dispatch" && row.dispatch_candidates <= 0 {
        Some(BLOCKER_SOURCE.to_owned())
    } else if row.status == "in_transit" && row.receivable_count > 0 && row.receipt_candidates <= 0
    {
        Some(BLOCKER_RECEIVING.to_owned())
    } else if row.pending_losses > 0 && row.loss_candidates <= 0 {
        Some(BLOCKER_FINANCE.to_owned())
    } else {
        None
    };
    let relationships = if actor.same_person(Some(row.created_by.as_str())) {
        vec!["requested"]
    } else if can_act {
        vec!["assigned"]
    } else {
        vec!["team"]
    };
    TransitWorkItem {
        id: row.id.clone(),
        kind: TRANSIT_WORK_TYPE,
        title: format!("Transport {}", row.number),
        detail: format!(
            "{} → {} · {} discrepancies",
            row.source_name, row.target_name, row.pending_losses
        ),
        href: format!("/stock-transit/{}", row.id),
        status: row.status.clone(),
        updated_at: row.updated_at,
        queue: if done {
            TransitWorkQueue::Completed
        } else if can_act {
            TransitWorkQueue::Todo
        } else {
            TransitWorkQueue::Waiting
        },
        can_act,
        due_at: due_at_millis(&row.due_date),
        blocker,
        responsible_queue: if row.status == "awaiting_dispatch" {
            "Source warehouse"
        } else if row.pending_losses > 0 {
            "Receiving warehouse / independent Company Finance"
        } else {
            "Receiving warehouse"
        },
        next_action: if row.status == "awaiting_dispatch" {
            "Record physical dispatch and tracking"
        } else {
            "Receive actual quantities or review discrepancies"
        },
        relationships,
    }
}

fn map_row(
    row: sqlx::postgres::PgRow,
    access: Option<&TransitSourceAccess>,
) -> Result<TransitWorkRow, Error> {
    let authors: String = row.try_get("pending_loss_authors")?;
    Ok(TransitWorkRow {
        id: row.try_get("id")?,
        number: row.try_get("number")?,
        source_name: row.try_get("source_name")?,
        target_name: row.try_get("target_name")?,
        source_branch_id: row.try_get("source_branch_id")?,
        target_branch_id: row.try_get("target_branch_id")?,
        status: row.try_get("status")?,
        created_by: row.try_get("created_by")?,
        dispatched_by: row.try_get("dispatched_by")?,
        receivable_count: row.try_get("receivable_count")?,
        pending_losses: row.try_get("pending_losses")?,
        pending_loss_authors: parse_pending_loss_authors(&authors).map_err(Error::from)?,
        dispatch_candidates: row.try_get("dispatch_candidates")?,
        receipt_candidates: row.try_get("receipt_candidates")?,
        loss_candidates: row.try_get("loss_candidates")?,
        due_date: row.try_get("due_date")?,
        updated_at: row.try_get("updated_at")?,
        purchase_new_work: access.map(|fact| fact.new_work),
        purchase_settle_existing: access.map(|fact| fact.settle_existing),
        purchase_loss_settle_existing: access.map(|fact| fact.loss_settle_existing),
    })
}

/// Read the typed transit work rows for one actor on the caller's
/// connection (the caller owns the Holding transaction; no transaction is
/// opened, locked or committed here).
///
/// Binding contract for Work Projection: resolve `access` on this same
/// connection before calling — `None` only when package enforcement is
/// disabled, otherwise the `transferSourceAccess` axes
/// (`supply.transfers` new-work/settle-existing/history plus the
/// `finance.inventory-valuation` settle conjunction) with the retained
/// current-assignment revalidation. A denied actor (no `inventory.read`,
/// department scope, or `history == false`) returns an empty vec, never an
/// error; an unavailable owner read returns `Unavailable` so the snapshot
/// degrades this source by its label. Beta/module applicability is decided
/// by the caller before invoking this port.
pub async fn read_transit_work_rows(
    connection: &mut PgConnection,
    actor: &TransitWorkActor,
    access: Option<&TransitSourceAccess>,
) -> Result<Vec<TransitWorkRow>, Error> {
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
    let statement = read_statement(TRANSIT_LIST_KIND).expect("transit list plan is registered");
    if statement.bind_count != 4 {
        return Err(unavailable().into());
    }
    let sql = statement_sql(TRANSIT_LIST_KIND);
    let branch = actor.branch_id.as_deref();
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(branch)
        .bind(branch)
        .bind(branch)
        .fetch_all(&mut *connection)
        .await?;
    rows.into_iter()
        .map(|row| map_row(row, access))
        .collect::<Result<Vec<_>, Error>>()
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> TransitWorkActor {
        TransitWorkActor {
            user_id: "receiver-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            person_user_ids: Vec::new(),
            has_inventory_read: true,
            has_inventory_prepare: true,
            has_finance_approve: false,
        }
    }

    fn row(status: &str) -> TransitWorkRow {
        TransitWorkRow {
            id: "transit-1".into(),
            number: "TF-1".into(),
            source_name: "Source wh".into(),
            target_name: "Target wh".into(),
            source_branch_id: "branch-1".into(),
            target_branch_id: "branch-2".into(),
            status: status.into(),
            created_by: "creator-a".into(),
            dispatched_by: Some("dispatcher-a".into()),
            receivable_count: 2,
            pending_losses: 0,
            pending_loss_authors: Vec::new(),
            dispatch_candidates: 1,
            receipt_candidates: 1,
            loss_candidates: 1,
            due_date: "2026-11-10".into(),
            updated_at: 42,
            purchase_new_work: None,
            purchase_settle_existing: None,
            purchase_loss_settle_existing: None,
        }
    }

    #[test]
    fn presentation_is_exact_for_an_actionable_receipt() {
        let item = transit_work_item(&row("in_transit"), &actor());
        assert_eq!(item.id, "transit-1");
        assert_eq!(item.kind, "inventory_transit");
        assert_eq!(item.title, "Transport TF-1");
        assert_eq!(item.detail, "Source wh → Target wh · 0 discrepancies");
        assert_eq!(item.href, "/stock-transit/transit-1");
        assert_eq!(item.status, "in_transit");
        assert_eq!(item.updated_at, 42);
        assert_eq!(item.queue.as_str(), "todo");
        assert!(item.can_act);
        assert_eq!(item.due_at, 1_794_268_800_000);
        assert_eq!(item.blocker, None);
        assert_eq!(item.responsible_queue, "Receiving warehouse");
        assert_eq!(
            item.next_action,
            "Receive actual quantities or review discrepancies"
        );
        assert_eq!(item.relationships, ["assigned"]);
    }

    #[test]
    fn dispatch_requires_prepare_source_branch_and_new_work() {
        let dispatch = row("awaiting_dispatch");
        let item = transit_work_item(&dispatch, &actor());
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Source warehouse");
        assert_eq!(item.next_action, "Record physical dispatch and tracking");

        let mut drained = dispatch.clone();
        drained.purchase_new_work = Some(false);
        assert!(!transit_work_item(&drained, &actor()).can_act);

        let mut foreign_branch = actor();
        foreign_branch.branch_id = Some("branch-2".into());
        let denied_item = transit_work_item(&dispatch, &foreign_branch);
        assert!(!denied_item.can_act);
        assert_eq!(denied_item.queue.as_str(), "waiting");
        assert_eq!(denied_item.relationships, ["team"]);

        // The creator may dispatch their own row; the retained mapper
        // stamps the relationship `requested` regardless of canAct.
        let mut creator = actor();
        creator.user_id = "creator-a".into();
        let own = transit_work_item(&dispatch, &creator);
        assert!(own.can_act);
        assert_eq!(own.relationships, ["requested"]);
    }

    #[test]
    fn receipt_requires_an_independent_target_operator_within_settle_existing() {
        let receipt = row("in_transit");
        assert!(transit_work_item(&receipt, &actor()).can_act);

        let mut dispatched = actor();
        dispatched.user_id = "dispatcher-a".into();
        assert!(!transit_work_item(&receipt, &dispatched).can_act);

        // Alias membership is the retained same-person rule.
        let mut aliased_creator = actor();
        aliased_creator.person_user_ids = vec!["creator-a".into()];
        assert!(!transit_work_item(&receipt, &aliased_creator).can_act);

        let mut source_branch = actor();
        source_branch.branch_id = Some("branch-1".into());
        assert!(!transit_work_item(&receipt, &source_branch).can_act);

        let mut target_branch = actor();
        target_branch.branch_id = Some("branch-2".into());
        assert!(transit_work_item(&receipt, &target_branch).can_act);

        let mut history_only = receipt.clone();
        history_only.purchase_settle_existing = Some(false);
        assert!(!transit_work_item(&history_only, &actor()).can_act);

        let mut nothing_receivable = receipt.clone();
        nothing_receivable.receivable_count = 0;
        assert!(!transit_work_item(&nothing_receivable, &actor()).can_act);
    }

    #[test]
    fn loss_review_is_the_independent_company_finance_branch() {
        let mut loss = row("in_transit");
        loss.receivable_count = 0;
        loss.pending_losses = 1;
        loss.pending_loss_authors = vec!["receiver-c".into()];

        let mut finance = actor();
        finance.has_finance_approve = true;
        finance.has_inventory_prepare = false;
        let item = transit_work_item(&loss, &finance);
        assert!(item.can_act);
        assert_eq!(
            item.responsible_queue,
            "Receiving warehouse / independent Company Finance"
        );

        // The warehouse settle axis does not gate the loss branch; only
        // loss-settle-existing does.
        let mut no_warehouse_settle = loss.clone();
        no_warehouse_settle.purchase_settle_existing = Some(false);
        assert!(transit_work_item(&no_warehouse_settle, &finance).can_act);
        let mut no_loss_settle = loss.clone();
        no_loss_settle.purchase_loss_settle_existing = Some(false);
        assert!(!transit_work_item(&no_loss_settle, &finance).can_act);

        let mut branch_scoped = finance.clone();
        branch_scoped.branch_id = Some("branch-2".into());
        assert!(!transit_work_item(&loss, &branch_scoped).can_act);

        let mut dispatcher = finance.clone();
        dispatcher.user_id = "dispatcher-a".into();
        assert!(!transit_work_item(&loss, &dispatcher).can_act);

        let mut own_proposal = loss.clone();
        own_proposal.pending_loss_authors = vec!["receiver-a".into()];
        assert!(!transit_work_item(&own_proposal, &finance).can_act);
    }

    #[test]
    fn awaiting_dispatch_never_falls_through_to_the_settle_branches() {
        // Retained precedence: awaiting rows consult dispatch/new-work only,
        // even when a pending loss would otherwise be reviewable.
        let mut awaiting = row("awaiting_dispatch");
        awaiting.pending_losses = 1;
        awaiting.pending_loss_authors = vec!["receiver-c".into()];
        let mut finance_only = actor();
        finance_only.has_finance_approve = true;
        finance_only.has_inventory_prepare = false;
        assert!(!transit_work_item(&awaiting, &finance_only).can_act);
    }

    #[test]
    fn terminal_rows_are_completed_and_never_actionable() {
        for status in ["completed", "cancelled"] {
            let item = transit_work_item(&row(status), &actor());
            assert_eq!(item.queue.as_str(), "completed", "{status}");
            assert!(!item.can_act, "{status}");
            assert_eq!(item.blocker, None, "{status}");
        }
    }

    #[test]
    fn blockers_follow_the_retained_priority_and_wording() {
        let mut awaiting = row("awaiting_dispatch");
        awaiting.dispatch_candidates = 0;
        assert_eq!(
            transit_work_item(&awaiting, &actor()).blocker.as_deref(),
            Some(BLOCKER_SOURCE)
        );

        let mut receiving = row("in_transit");
        receiving.receipt_candidates = 0;
        assert_eq!(
            transit_work_item(&receiving, &actor()).blocker.as_deref(),
            Some(BLOCKER_RECEIVING)
        );

        let mut finance = row("in_transit");
        finance.receivable_count = 0;
        finance.pending_losses = 2;
        finance.loss_candidates = 0;
        assert_eq!(
            transit_work_item(&finance, &actor()).blocker.as_deref(),
            Some(BLOCKER_FINANCE)
        );
    }

    #[test]
    fn deny_to_empty_covers_read_department_and_history_gates() {
        let admitted = TransitSourceAccess {
            new_work: true,
            settle_existing: true,
            loss_settle_existing: true,
            history: true,
        };
        assert!(!denied(&actor(), None));
        assert!(!denied(&actor(), Some(&admitted)));

        let mut unreadable = actor();
        unreadable.has_inventory_read = false;
        assert!(denied(&unreadable, None));

        let mut department = actor();
        department.department_id = Some("dept-1".into());
        assert!(denied(&department, Some(&admitted)));

        let historyless = TransitSourceAccess {
            history: false,
            ..admitted
        };
        assert!(denied(&actor(), Some(&historyless)));
    }

    #[test]
    fn loss_authors_parse_like_the_retained_json_read() {
        assert_eq!(
            parse_pending_loss_authors(r#"["a","b"]"#).unwrap(),
            ["a", "b"]
        );
        assert!(parse_pending_loss_authors("[]").unwrap().is_empty());
        assert_eq!(
            parse_pending_loss_authors(r#"[1,"b",null]"#).unwrap(),
            ["b"]
        );
        assert!(parse_pending_loss_authors("not json").is_err());
        assert!(parse_pending_loss_authors(r#"{"a":1}"#).is_err());
    }

    #[test]
    fn due_at_is_the_retained_utc_midnight_parse() {
        assert_eq!(due_at_millis("1970-01-01"), 0);
        assert_eq!(due_at_millis("2026-11-10"), 1_794_268_800_000);
        assert_eq!(due_at_millis("2026-13-40"), 0);
        assert_eq!(due_at_millis(""), 0);
    }

    #[test]
    fn statement_reuses_the_registered_transit_list_plan() {
        let statement = read_statement(TRANSIT_LIST_KIND).expect("registered plan");
        assert_eq!(statement.kind, "inventory_rd_transit_list");
        assert_eq!(statement.bind_count, 4);
        assert!(
            statement
                .sql
                .contains("FROM inventory_transit d JOIN inventory_transfers t")
        );
        assert!(statement.sql.contains("pending_loss_authors"));
        assert!(statement.sql.contains("ORDER BY d.due_date,d.id"));
        let numbered = statement_sql(TRANSIT_LIST_KIND);
        assert!(numbered.contains("d.company_id=$1"));
        assert!(
            numbered
                .contains("($2::text IS NULL OR d.source_branch_id=$3 OR d.target_branch_id=$4)")
        );
        assert!(!numbered.contains('?'));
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
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('wh-a','company','branch-1','WH-A','Source wh','active',1),\
             ('wh-b','company','branch-2','WH-B','Target wh','active',1),\
             ('wh-c','company','branch-3','WH-C','Third source','active',1),\
             ('wh-d','company','branch-3','WH-D','Third target','active',1);\
             INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version,tracking_mode,item_type) VALUES \
             ('prod-1','company','P-1','Widget','pcs',100,0,'active',1,'none','stock');\
             INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at) VALUES \
             ('transfer-a','company','wh-a','wh-b','branch-1','branch-2',1,1,'TF-A','2026-11-01','Transfer A','posted',1,300,'creator-a','creator-a','approver-a','transit',0,1000),\
             ('transfer-b','company','wh-b','wh-a','branch-2','branch-1',1,1,'TF-B','2026-11-01','Transfer B','posted',1,200,'creator-b','creator-b','approver-a','transit',0,1000),\
             ('transfer-c','company','wh-a','wh-b','branch-1','branch-2',1,1,'TF-C','2026-11-01','Transfer C','posted',1,300,'creator-a','creator-a','approver-a','transit',0,1000),\
             ('transfer-d','company','wh-a','wh-b','branch-1','branch-2',1,1,'TF-D','2026-11-01','Transfer D','posted',1,100,'creator-a','creator-a','approver-a','transit',0,900),\
             ('transfer-e','company','wh-c','wh-d','branch-3','branch-3',1,1,'TF-E','2026-11-01','Transfer E','posted',1,100,'creator-e','creator-e','approver-a','transit',0,1000);\
             INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,dispatched_by,version,created_at,updated_at) VALUES \
             ('transit-a','transfer-a','company','wh-a','wh-b','branch-1','branch-2','in_transit','2026-11-10','THB','chart','acct','creator-a','approver-a','dispatcher-a',2,0,1000),\
             ('transit-b','transfer-b','company','wh-b','wh-a','branch-2','branch-1','awaiting_dispatch','2026-11-11','THB','chart','acct','creator-b','approver-a',NULL,1,0,1000),\
             ('transit-c','transfer-c','company','wh-a','wh-b','branch-1','branch-2','in_transit','2026-11-12','THB','chart','acct','creator-a','approver-a','dispatcher-a',2,0,1000),\
             ('transit-d','transfer-d','company','wh-a','wh-b','branch-1','branch-2','completed','2026-11-09','THB','chart','acct','creator-a','approver-a','dispatcher-a',3,0,900),\
             ('transit-e','transfer-e','company','wh-c','wh-d','branch-3','branch-3','awaiting_dispatch','2026-11-13','THB','chart','acct','creator-e','approver-a',NULL,1,0,1000);\
             INSERT INTO inventory_transfer_lines(id,transfer_id,product_id,product_version,description,unit,quantity_milli,value_minor,source_quantity_milli,source_value_minor,source_version,ordinal) VALUES \
             ('tline-a','transfer-a','prod-1',1,'Line A','pcs',3000,300,3000,300,1,1),\
             ('tline-b','transfer-b','prod-1',1,'Line B','pcs',2000,200,2000,200,1,1),\
             ('tline-c','transfer-c','prod-1',1,'Line C','pcs',3000,300,3000,300,1,1),\
             ('tline-d','transfer-d','prod-1',1,'Line D','pcs',1000,100,1000,100,1,1),\
             ('tline-e','transfer-e','prod-1',1,'Line E','pcs',1000,100,1000,100,1,1);\
             INSERT INTO inventory_transit_lines(id,transit_id,source_line_id,product_id,quantity_milli,value_minor,received_milli,lost_milli,settled_value_minor) VALUES \
             ('line-a','transit-a','tline-a','prod-1',3000,300,1000,0,100),\
             ('line-b','transit-b','tline-b','prod-1',2000,200,0,0,0),\
             ('line-c','transit-c','tline-c','prod-1',3000,300,1000,0,100),\
             ('line-d','transit-d','tline-d','prod-1',1000,100,1000,0,100),\
             ('line-e','transit-e','tline-e','prod-1',1000,100,0,0,0);\
             INSERT INTO inventory_transit_events(id,transit_id,line_id,kind,quantity_milli,value_minor,movement_date,evidence,actor_id,reviewed_version,proposal_id,journal_id,created_at) VALUES \
             ('loss-c','transit-c','line-c','loss_requested',500,0,'2026-11-05','One case missing','receiver-c',2,NULL,NULL,1000);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn transit_work_rows_scope_deny_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let holding = actor();

            // Holding scope, enforcement disabled: every row in retained
            // due-date order, with exact presentation on the seeded facts.
            let rows = read_transit_work_rows(&mut transaction, &holding, None)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(
                ids,
                [
                    "transit-d",
                    "transit-a",
                    "transit-b",
                    "transit-c",
                    "transit-e"
                ]
            );
            let loss_row = rows.iter().find(|row| row.id == "transit-c").unwrap();
            assert_eq!(loss_row.pending_losses, 1);
            assert_eq!(loss_row.pending_loss_authors, ["receiver-c"]);
            assert_eq!(loss_row.receivable_count, 1);
            assert_eq!(loss_row.purchase_new_work, None);
            let loss_item = transit_work_item(loss_row, &holding);
            assert_eq!(loss_item.title, "Transport TF-C");
            assert_eq!(loss_item.detail, "Source wh → Target wh · 1 discrepancies");
            assert!(loss_item.can_act);
            assert_eq!(loss_item.due_at, due_at_millis("2026-11-12"));

            let awaiting = rows.iter().find(|row| row.id == "transit-b").unwrap();
            let awaiting_item = transit_work_item(awaiting, &holding);
            assert!(awaiting_item.can_act);
            assert_eq!(awaiting_item.blocker.as_deref(), Some(BLOCKER_SOURCE));

            let done = rows.iter().find(|row| row.id == "transit-d").unwrap();
            let done_item = transit_work_item(done, &holding);
            assert_eq!(done_item.queue.as_str(), "completed");
            assert!(!done_item.can_act);
            assert_eq!(done_item.blocker, None);

            // Branch scope comes from the retained plan's binds.
            let mut branch_one = holding.clone();
            branch_one.branch_id = Some("branch-1".into());
            let rows = read_transit_work_rows(&mut transaction, &branch_one, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 4);
            assert!(rows.iter().all(|row| row.id != "transit-e"));

            let mut branch_three = holding.clone();
            branch_three.branch_id = Some("branch-3".into());
            let rows = read_transit_work_rows(&mut transaction, &branch_three, None)
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, "transit-e");

            // Company isolation.
            let mut foreign = holding.clone();
            foreign.company_id = "another-company".into();
            assert!(
                read_transit_work_rows(&mut transaction, &foreign, None)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Deny-to-empty owner gates: no SQL and no error.
            let mut department = holding.clone();
            department.department_id = Some("dept-1".into());
            assert!(
                read_transit_work_rows(&mut transaction, &department, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut unreadable = holding.clone();
            unreadable.has_inventory_read = false;
            assert!(
                read_transit_work_rows(&mut transaction, &unreadable, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let historyless = TransitSourceAccess {
                new_work: true,
                settle_existing: true,
                loss_settle_existing: true,
                history: false,
            };
            assert!(
                read_transit_work_rows(&mut transaction, &holding, Some(&historyless))
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Draining purchase: history retains the rows, new-work closes
            // dispatch, settle-existing keeps receipt actionable.
            let draining = TransitSourceAccess {
                new_work: false,
                settle_existing: true,
                loss_settle_existing: true,
                history: true,
            };
            let rows = read_transit_work_rows(&mut transaction, &holding, Some(&draining))
                .await
                .unwrap();
            assert_eq!(rows.len(), 5);
            let awaiting = rows.iter().find(|row| row.id == "transit-b").unwrap();
            assert_eq!(awaiting.purchase_new_work, Some(false));
            assert!(!transit_work_item(awaiting, &holding).can_act);
            let receiving = rows.iter().find(|row| row.id == "transit-a").unwrap();
            assert!(transit_work_item(receiving, &holding).can_act);

            // A malformed company fails closed instead of reaching SQL.
            let mut malformed = holding.clone();
            malformed.company_id = "bad company".into();
            match read_transit_work_rows(&mut transaction, &malformed, None)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "INVENTORY_TRANSIT_WORK_ACTOR_INVALID");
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
