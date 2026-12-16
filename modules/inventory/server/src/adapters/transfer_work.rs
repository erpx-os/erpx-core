//! Native Inventory transfer work-rows port for Work Projection.
//!
//! Owner-local Rust port of the retained TypeScript `transferWork`
//! list read (`adapters/inventory-transfer-read.ts` `listTransfers`
//! over the native transfer-list statement, gated by the retained
//! `transferSourceAccess` history check in the WP domain adapter):
//!
//! 1. deny-to-empty owner gates: no `inventory.read`, or a
//!    department-scoped actor, returns no rows without touching the
//!    database — the same `canReadCounts` gate the WP snapshot
//!    applies to both Inventory domain sources;
//! 2. purchase admission: a resolved `transferSourceAccess` fact
//!    whose `history` axis is false returns no rows (the retained
//!    WP domain adapter returns `[]` before listing);
//! 3. the retained transfer-list statement
//!    (`native_transfer_list::statement()`, the byte-identical
//!    `listTransfers` owner SQL) executes unchanged on the caller's
//!    connection — binds `[company_id, branch_id, branch_id]`, so a
//!    branch actor only sees rows touching that branch. No plan SQL
//!    is retyped here.
//!
//! Presentation stays with the WP `transfer_items` mapper, which
//! already encodes the retained edit/review predicates intersected
//! with the per-row purchase axes carried on each row. Beta-skip
//! and the production `inventory` module gate are Work Projection
//! job-construction concerns; they are not re-decided here.
use crate::adapters::native_transfer_list::postgres::statement;
use crate::adapters::native_transfer_list::valid_id;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on every row.
pub const TRANSFER_WORK_TYPE: &str = "transfer";

/// The actor facts the retained owner reads bind, projected by the
/// binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub has_inventory_read: bool,
}

impl TransferWorkActor {
    /// Retained `samePerson(actor, candidate)`.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }
}

/// The resolved aggregate `transferSourceAccess` axes (the retained
/// adapter reads one source-level fact for the whole list; `None`
/// means enforcement is disabled and every axis admits).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransferSourceAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// One typed transfer-list row: every field the WP mapper reads,
/// from the retained transfer-list statement, plus the aggregate
/// purchase axes flattened onto the row (`None` admits, mirroring
/// `access?.<axis> !== false`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransferWorkRow {
    pub id: String,
    pub number: String,
    pub source_warehouse_name: String,
    pub target_warehouse_name: String,
    pub source_branch_id: Option<String>,
    pub target_branch_id: Option<String>,
    pub delivery_mode: Option<String>,
    pub status: String,
    pub created_by: String,
    pub prepared_by: Option<String>,
    pub approved_by: Option<String>,
    pub purchase_new_work: Option<bool>,
    pub purchase_settle_existing: Option<bool>,
    pub updated_at: i64,
}

fn denied(actor: &TransferWorkActor, access: Option<&TransferSourceAccess>) -> bool {
    !actor.has_inventory_read
        || actor.department_id.is_some()
        || access.is_some_and(|access| !access.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_TRANSFER_WORK_ACTOR_INVALID",
        "Use one bounded Inventory transfer work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_TRANSFER_WORK_UNAVAILABLE",
        "The Inventory transfer work rows are unavailable.",
    )
}

fn map_row(row: &Value, access: Option<&TransferSourceAccess>) -> Result<TransferWorkRow, Error> {
    let err = || Error::from(unavailable());
    let text = |key: &str| -> Result<String, Error> {
        row.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(err)
    };
    let optional_text =
        |key: &str| -> Option<String> { row.get(key).and_then(Value::as_str).map(str::to_owned) };
    Ok(TransferWorkRow {
        id: text("id")?,
        number: text("number")?,
        source_warehouse_name: text("source_warehouse_name")?,
        target_warehouse_name: text("target_warehouse_name")?,
        source_branch_id: optional_text("source_branch_id"),
        target_branch_id: optional_text("target_branch_id"),
        delivery_mode: optional_text("delivery_mode"),
        status: text("status")?,
        created_by: text("created_by")?,
        prepared_by: optional_text("prepared_by"),
        approved_by: optional_text("approved_by"),
        purchase_new_work: access.map(|access| access.new_work),
        purchase_settle_existing: access.map(|access| access.settle_existing),
        updated_at: row
            .get("updated_at")
            .and_then(Value::as_i64)
            .ok_or_else(err)?,
    })
}

/// Read the typed transfer work rows for one actor on the caller's
/// connection (the caller owns the Holding transaction; no
/// transaction is opened, locked or committed here).
///
/// Binding contract for Work Projection: resolve `access` on this
/// same connection before calling — `None` only when package
/// enforcement is disabled. Denied actors (no `inventory.read`,
/// department scope, history-less purchase) return an empty vec,
/// never an error. Beta/module applicability is decided by the
/// caller before invoking this port.
pub async fn read_transfer_work_rows(
    connection: &mut PgConnection,
    actor: &TransferWorkActor,
    access: Option<&TransferSourceAccess>,
) -> Result<Vec<TransferWorkRow>, Error> {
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
    let rows = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(statement()))
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| Error::from(unavailable()))?;
    let mut work = Vec::with_capacity(rows.len());
    for raw in &rows {
        let value: Value = serde_json::from_str(raw).map_err(|_| Error::from(unavailable()))?;
        work.push(map_row(&value, access)?);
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

    fn actor() -> TransferWorkActor {
        TransferWorkActor {
            user_id: "mover-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            person_user_ids: Vec::new(),
            has_inventory_read: true,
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
             ('warehouse-1','company','branch-1','SRC','Source Warehouse','active',1),\
             ('warehouse-2','company','branch-2','TGT','Target Warehouse','active',1);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main','THB','fixture',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES \
             ('acct-1','chart-1','company','1000','Cash','asset',0,0);\
             INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES \
             ('company','chart-1','THB','acct-1','acct-1','acct-1','acct-1','acct-1','acct-1','acct-1','acct-1','acct-1');\
             INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,created_at,updated_at) VALUES \
             ('transfer-1','company','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-1','2026-11-04','Restock','submitted',1,1000,'creator-1','preparer-1',NULL,'transit',10,100),\
             ('transfer-2','company','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-2','2026-11-05','Restock','draft',1,2000,'mover-1','mover-1',NULL,'direct',20,90),\
             ('transfer-foreign','other-co','warehouse-1','warehouse-2','branch-1','branch-2',1,1,'TR-9','2026-11-06','Restock','draft',1,3000,'creator-1','creator-1',NULL,'direct',30,80)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn transfer_work_allow_deny_scope_and_axes_over_postgres() {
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

            // Disabled enforcement: branch-scoped list, axes unset,
            // foreign-company transfer never reads.
            let rows = read_transfer_work_rows(&mut tx, &holding, None)
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["transfer-1", "transfer-2"]);
            assert_eq!(rows[0].source_warehouse_name, "Source Warehouse");
            assert_eq!(rows[0].target_warehouse_name, "Target Warehouse");
            assert_eq!(rows[0].delivery_mode.as_deref(), Some("transit"));
            assert_eq!(rows[0].target_branch_id.as_deref(), Some("branch-2"));
            assert_eq!(rows[0].purchase_new_work, None);

            // Aggregate purchase axes flattened onto every row.
            let access = TransferSourceAccess {
                new_work: false,
                settle_existing: true,
                history: true,
            };
            let rows = read_transfer_work_rows(&mut tx, &holding, Some(&access))
                .await
                .unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].purchase_new_work, Some(false));
            assert_eq!(rows[0].purchase_settle_existing, Some(true));

            // Deny-to-empty owner gates.
            let historyless = TransferSourceAccess {
                history: false,
                ..access
            };
            assert!(
                read_transfer_work_rows(&mut tx, &holding, Some(&historyless))
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut dept = holding.clone();
            dept.department_id = Some("dept-1".into());
            assert!(
                read_transfer_work_rows(&mut tx, &dept, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut unreadable = holding.clone();
            unreadable.has_inventory_read = false;
            assert!(
                read_transfer_work_rows(&mut tx, &unreadable, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            // Branch scope: branch-2 actor sees both rows too (target
            // branch), branch-3 sees none.
            let mut other = holding.clone();
            other.branch_id = Some("branch-2".into());
            assert_eq!(
                read_transfer_work_rows(&mut tx, &other, None)
                    .await
                    .unwrap()
                    .len(),
                2
            );
            let mut nowhere = holding.clone();
            nowhere.branch_id = Some("branch-3".into());
            assert!(
                read_transfer_work_rows(&mut tx, &nowhere, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
