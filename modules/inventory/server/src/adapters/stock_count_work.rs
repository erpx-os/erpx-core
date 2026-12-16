//! Native Inventory stock-count work-rows port for Work Projection.
//!
//! Owner-local Rust port of the retained TypeScript `stockCountWork`
//! list read (`adapters/inventory-counts.ts` `listCounts` over the
//! `INVENTORY_RD_COUNT_HISTORY_*` registered plans, gated by
//! `requireCountListHistory`):
//!
//! 1. deny-to-empty owner gates: no `inventory.read`, or a
//!    department-scoped actor, returns no rows without touching the
//!    database — exactly the retained `canReadCounts` + readable
//!    403 the WP domain adapter maps to an empty queue;
//! 2. history gate: a resolved aggregate access fact with
//!    `history == false` runs the matching history probe plan; a
//!    probe miss returns no rows (the retained
//!    `requireCountPurchasedRead` 403 the WP adapter maps to `[]`);
//! 3. the retained count-history list plan executes unchanged on
//!    the caller's connection — variant selected by the binding's
//!    current-assignment verdict and enforcement mode, exactly the
//!    retained `countListScope` 8-variant selection; binds are
//!    `[company_id, branch_id, branch_id]`. No plan SQL is retyped
//!    here: statements resolve through the registered
//!    `INVENTORY_RD_COUNT_HISTORY_*` kinds.
//!
//! Purchase axes: rows carry the resolved aggregate
//! `StockCountSourceAccess` axes flattened onto each row (`None`
//! admits, mirroring `access?.<axis> !== false`). Composition may
//! override the axes of initial-physical marked rows afterwards
//! with the per-row `countSourceAccess(id)` facts (marked source
//! capability sets), exactly the seam the WP transport documents;
//! the owner port for those facts is
//! `count_source_access::count_source_access_pg`.
//!
//! Beta-skip and the production `inventory` module gate are Work
//! Projection job-construction concerns; they are not re-decided
//! here. Presentation stays with the WP `stock_count_items` mapper,
//! which already encodes the retained edit/review predicates.
use crate::adapters::flow_purchase_guard::statement_sql;
use crate::adapters::native_command_sql::{
    INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT,
    INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE, INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT,
    INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE, INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT,
    INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE,
    INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT, INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE,
};
use crate::adapters::native_transfer_list::valid_id;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on every row.
pub const STOCK_COUNT_WORK_TYPE: &str = "stock_count";

/// The actor facts both retained owner functions read, projected by
/// the binding from its authorized work context. `person_user_ids`
/// carries the retained `iam.personUserIds` aliases.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StockCountWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub has_inventory_read: bool,
    pub has_inventory_prepare: bool,
    pub has_inventory_approve: bool,
}

impl StockCountWorkActor {
    /// Retained `samePerson(actor, candidate)`.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }

    /// Retained `canReadCounts`: no department scope + `inventory.read`.
    pub fn can_read_counts(&self) -> bool {
        self.department_id.is_none() && self.has_inventory_read
    }
}

/// The resolved aggregate `countSourceAccess` axes (the
/// `supply.counts` conjunction the retained adapter reads; per-row
/// marked-source overrides are composition-side, see module docs).
/// `enforced` mirrors package enforcement mode for plan selection;
/// `None` access means enforcement is disabled (plain plan, axes
/// unset on every row).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StockCountSourceAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub enforced: bool,
}

/// One typed stock-count work row: every field the WP mapper reads,
/// from the retained count-history list plans, plus the aggregate
/// purchase axes flattened onto the row (`None` admits).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StockCountWorkRow {
    pub id: String,
    pub number: String,
    pub warehouse_name: String,
    pub status: String,
    pub created_by: String,
    pub prepared_by: Option<String>,
    pub approved_by: Option<String>,
    pub initial_physical_source: bool,
    pub manufacturing_initial_physical_source: bool,
    pub purchase_new_work: Option<bool>,
    pub purchase_settle_existing: Option<bool>,
    pub updated_at: i64,
}

fn denied(actor: &StockCountWorkActor, _access: Option<&StockCountSourceAccess>) -> bool {
    !actor.can_read_counts()
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_STOCK_COUNT_WORK_ACTOR_INVALID",
        "Use one bounded Inventory stock-count work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_STOCK_COUNT_WORK_UNAVAILABLE",
        "The Inventory stock-count work rows are unavailable.",
    )
}

/// The retained list plan for a resolved access fact + current
/// verdict (`countListScope` variants; plain = shadow/disabled).
pub fn stock_count_work_plan_kind(
    access: Option<&StockCountSourceAccess>,
    current: bool,
) -> &'static str {
    let enforced = access.is_some_and(|access| access.enforced);
    match (current, enforced) {
        (true, true) => INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT,
        (true, false) => INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT,
        (false, true) => INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE,
        (false, false) => INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE,
    }
}

/// The retained history probe plan for the same selection.
pub fn stock_count_work_probe_kind(
    access: Option<&StockCountSourceAccess>,
    current: bool,
) -> &'static str {
    let enforced = access.is_some_and(|access| access.enforced);
    match (current, enforced) {
        (true, true) => INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT,
        (true, false) => INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT,
        (false, true) => INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE,
        (false, false) => INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE,
    }
}

fn map_row(
    row: &sqlx::postgres::PgRow,
    access: Option<&StockCountSourceAccess>,
) -> Result<StockCountWorkRow, Error> {
    let err = || Error::from(unavailable());
    Ok(StockCountWorkRow {
        id: row.try_get("id").map_err(|_| err())?,
        number: row.try_get("number").map_err(|_| err())?,
        warehouse_name: row.try_get("warehouse_name").map_err(|_| err())?,
        status: row.try_get("status").map_err(|_| err())?,
        created_by: row.try_get("created_by").map_err(|_| err())?,
        prepared_by: row.try_get("prepared_by").map_err(|_| err())?,
        approved_by: row.try_get("approved_by").map_err(|_| err())?,
        initial_physical_source: row.try_get("initial_physical_source").map_err(|_| err())?,
        manufacturing_initial_physical_source: row
            .try_get("manufacturing_initial_physical_source")
            .map_err(|_| err())?,
        purchase_new_work: access.map(|access| access.new_work),
        purchase_settle_existing: access.map(|access| access.settle_existing),
        updated_at: row.try_get("updated_at").map_err(|_| err())?,
    })
}

/// Read the typed stock-count work rows for one actor on the
/// caller's connection (the caller owns the Holding transaction;
/// no transaction is opened, locked or committed here).
///
/// Binding contract for Work Projection: resolve `access` and the
/// `current` assignment verdict on this same connection before
/// calling — `access: None` only when package enforcement is
/// disabled; `current` is the retained queued-command authority
/// verdict for `inventory.read` (stale contexts select the STALE
/// plan variants, exactly as retained). Denied actors (department
/// scope, no `inventory.read`, history-less enforced purchase with
/// an empty history probe) return an empty vec, never an error.
/// Beta/module applicability is decided by the caller before
/// invoking this port. Composition may override per-row purchase
/// axes for initial-physical marked rows after this read.
pub async fn read_stock_count_work_rows(
    connection: &mut PgConnection,
    actor: &StockCountWorkActor,
    access: Option<&StockCountSourceAccess>,
    current: bool,
) -> Result<Vec<StockCountWorkRow>, Error> {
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
    if access.is_some_and(|access| !access.history) {
        let probe_sql = statement_sql(stock_count_work_probe_kind(access, current));
        let included = sqlx::query_scalar::<_, i32>(sqlx::AssertSqlSafe(probe_sql))
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| Error::from(unavailable()))?;
        if included.is_none() {
            return Ok(Vec::new());
        }
    }
    let sql = statement_sql(stock_count_work_plan_kind(access, current));
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| Error::from(unavailable()))?;
    let mut work = Vec::with_capacity(rows.len());
    for row in &rows {
        work.push(map_row(row, access)?);
    }
    Ok(work)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    fn actor() -> StockCountWorkActor {
        StockCountWorkActor {
            user_id: "counter-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            person_user_ids: Vec::new(),
            has_inventory_read: true,
            has_inventory_prepare: true,
            has_inventory_approve: true,
        }
    }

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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('branch-2','branch','second','Second branch','company','branch-2');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('warehouse-1','company','branch-1','MAIN','Main Warehouse','active',1);\
             INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,approved_by,created_at,updated_at) VALUES \
             ('count-1','company','branch-1','warehouse-1','CNT-1','2026-11-04','Cycle count','submitted',1,0,'creator-1','preparer-1',NULL,10,100),\
             ('count-2','company','branch-1','warehouse-1','CNT-2','2026-11-05','Cycle count','draft',1,0,'counter-1','counter-1',NULL,20,90),\
             ('count-foreign','other-co','branch-1','warehouse-1','CNT-9','2026-11-06','Cycle count','draft',1,0,'creator-1','creator-1',NULL,30,80)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[test]
    fn plan_kinds_follow_retained_variant_selection() {
        let enforced = StockCountSourceAccess {
            new_work: true,
            settle_existing: true,
            history: true,
            enforced: true,
        };
        let shadow = StockCountSourceAccess {
            enforced: false,
            ..enforced
        };
        assert_eq!(
            stock_count_work_plan_kind(Some(&enforced), true),
            INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT
        );
        assert_eq!(
            stock_count_work_plan_kind(Some(&shadow), false),
            INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE
        );
        assert_eq!(
            stock_count_work_plan_kind(None, true),
            INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT
        );
        assert_eq!(
            stock_count_work_probe_kind(Some(&enforced), false),
            INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE
        );
    }

    #[tokio::test]
    async fn stock_count_work_allow_deny_scope_and_axes_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let holding = actor();

            // Disabled enforcement: plain current plan, axes unset,
            // company+branch scoped (foreign count never reads).
            let rows = read_stock_count_work_rows(&mut tx, &holding, None, true)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["count-1", "count-2"]);
            assert_eq!(rows[0].warehouse_name, "Main Warehouse");
            assert_eq!(rows[0].number, "CNT-1");
            assert_eq!(rows[0].prepared_by.as_deref(), Some("preparer-1"));
            assert!(!rows[0].initial_physical_source);
            assert_eq!(rows[0].purchase_new_work, None);

            // Aggregate access flattened onto every row.
            let access = StockCountSourceAccess {
                new_work: false,
                settle_existing: true,
                history: true,
                enforced: false,
            };
            let rows = read_stock_count_work_rows(&mut tx, &holding, Some(&access), true)
                .await
                .unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].purchase_new_work, Some(false));
            assert_eq!(rows[0].purchase_settle_existing, Some(true));

            // Enforced + history-less: the history probe decides
            // (empty probe -> deny-to-empty, never an error).
            let historyless = StockCountSourceAccess {
                history: false,
                ..access
            };
            let mut enforced_historyless = historyless;
            enforced_historyless.enforced = true;
            let rows =
                read_stock_count_work_rows(&mut tx, &holding, Some(&enforced_historyless), true)
                    .await
                    .unwrap();
            assert!(
                rows.iter()
                    .all(|row| row.id == "count-1" || row.id == "count-2"),
                "enforced history probe admits only retained-history rows: {:?}",
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>()
            );

            // Deny-to-empty owner gates without a read.
            let mut dept = holding.clone();
            dept.department_id = Some("dept-1".into());
            assert!(
                read_stock_count_work_rows(&mut tx, &dept, None, true)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut unreadable = holding.clone();
            unreadable.has_inventory_read = false;
            assert!(
                read_stock_count_work_rows(&mut tx, &unreadable, None, true)
                    .await
                    .unwrap()
                    .is_empty()
            );
            // Branch scope: another branch sees nothing.
            let mut other_branch = holding.clone();
            other_branch.branch_id = Some("branch-2".into());
            assert!(
                read_stock_count_work_rows(&mut tx, &other_branch, None, true)
                    .await
                    .unwrap()
                    .is_empty()
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
