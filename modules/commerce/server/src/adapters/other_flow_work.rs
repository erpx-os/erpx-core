//! Order rows for the Work Projection `otherFlowWork` source.
//!
//! Owner-local Rust port of the retained `workOrderRows` read
//! (`commerce/application/commerce.ts` + `commerce-order-read.ts`):
//! the actor must hold `commerce.read` (`allowed(actor, "read")`),
//! then the retained scope binds
//! `[company, branch, branch, department, department]` execute the
//! registered sales-order work-rows plan
//! (`RD_SALES_ORDER_WORK_ROWS`: quote/sales kinds outside terminal
//! states, `due_date` order, party join) verbatim on the caller's
//! connection. The retained adapter's per-id purchase-history
//! filter (`commerceWorkAccess` in the unit layer) is a binding
//! concern and is not applied here; composition applies it around
//! this read exactly as the retained unit does.
//!
//! Mapping onto the Work Projection row shape (kind = order):
//! `title` is the order `number`, `updated_at` is the row
//! `updated_at`, `created_by` binds the retained own gate, and
//! `archived_at`/`source_type` are always `None` — commerce orders
//! carry neither column, so both retained skip predicates stay
//! inert for this kind exactly as in TypeScript.
use crate::adapters::native_commerce_read_sql::read_statement;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Registered plan kind for sales-order work rows.
pub const SALES_ORDER_WORK_ROWS_KIND: &str = "commerce_rd_sales_order_work_rows";

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_OTHER_FLOW_WORK_ACTOR_INVALID",
        "Use one bounded Commerce other-flow work context.",
    )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

/// Bounded Commerce actor for the other-flow order read: the
/// selected Company scope plus the current-applied `commerce.read`
/// fact (the retained `allowed(actor, "read")` outcome, projected
/// by composition).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceOtherFlowWorkActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_commerce_read: bool,
}

/// One order work row in the Work Projection `otherFlowWork` shape
/// (kind is implicitly order at the binding locus).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceOtherFlowWorkRow {
    pub id: String,
    pub title: String,
    pub updated_at: i64,
    pub archived_at: Option<String>,
    pub source_type: Option<String>,
    pub created_by: Option<String>,
    pub customer_name: String,
    pub kind: String,
    pub state: String,
    pub due_date: Option<String>,
}

/// Pure mapping: title is the order `number`; archive/source
/// predicates stay inert for orders (no such columns).
pub fn commerce_order_other_flow_row(
    id: &str,
    number: &str,
    updated_at: i64,
    created_by: &str,
    customer_name: &str,
    kind: &str,
    state: &str,
    due_date: &str,
) -> CommerceOtherFlowWorkRow {
    CommerceOtherFlowWorkRow {
        id: id.to_owned(),
        title: number.to_owned(),
        updated_at,
        archived_at: None,
        source_type: None,
        created_by: Some(created_by.to_owned()),
        customer_name: customer_name.to_owned(),
        kind: kind.to_owned(),
        state: state.to_owned(),
        due_date: Some(due_date.to_owned()),
    }
}

/// Renumber the registered plan's `?` placeholders to Postgres `$n`.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut index = 0usize;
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

/// Order other-flow work rows on the caller's connection. Without
/// `commerce.read` this fails `403 PERMISSION_REQUIRED` before any
/// read (the Work Projection source skips the kind on 403/404);
/// otherwise the registered plan executes verbatim with the
/// retained scope binds `[company, branch, branch, department,
/// department]`.
pub async fn read_order_other_flow_work_rows_pg(
    connection: &mut PgConnection,
    actor: &CommerceOtherFlowWorkActor,
) -> Result<Vec<CommerceOtherFlowWorkRow>, Error> {
    if !actor.has_commerce_read {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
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
    let statement = read_statement(SALES_ORDER_WORK_ROWS_KIND)
        .ok_or_else(|| PgTransactionError::Business(invalid_actor()))?;
    let sql = positional(statement.sql);
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_all(&mut *connection)
        .await?;
    rows.iter()
        .map(|row| {
            Ok(commerce_order_other_flow_row(
                &row.try_get::<String, _>("id")?,
                &row.try_get::<String, _>("number")?,
                row.try_get::<i64, _>("updated_at")?,
                &row.try_get::<String, _>("created_by")?,
                &row.try_get::<String, _>("customer_name")?,
                &row.try_get::<String, _>("kind")?,
                &row.try_get::<String, _>("state")?,
                &row.try_get::<String, _>("due_date")?,
            ))
        })
        .collect()
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Acquire;

    fn actor() -> CommerceOtherFlowWorkActor {
        CommerceOtherFlowWorkActor {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            has_commerce_read: true,
        }
    }

    #[test]
    fn mapping_carries_wp_order_fields_exactly() {
        let mapped = commerce_order_other_flow_row(
            "order-1",
            "SO-1",
            42,
            "creator-a",
            "Acme",
            "sales",
            "confirmed",
            "2026-12-01",
        );
        assert_eq!(mapped.id, "order-1");
        assert_eq!(mapped.title, "SO-1");
        assert_eq!(mapped.updated_at, 42);
        assert_eq!(mapped.archived_at, None);
        assert_eq!(mapped.source_type, None);
        assert_eq!(mapped.created_by.as_deref(), Some("creator-a"));
        assert_eq!(mapped.customer_name, "Acme");
        assert_eq!(mapped.kind, "sales");
        assert_eq!(mapped.state, "confirmed");
        assert_eq!(mapped.due_date.as_deref(), Some("2026-12-01"));
    }

    #[test]
    fn plan_kind_resolves_with_retained_binds() {
        let statement = read_statement(SALES_ORDER_WORK_ROWS_KIND).unwrap();
        assert_eq!(statement.bind_count, 5);
        assert_eq!(statement.sql.matches('?').count(), 5);
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party','company','customer','CUST','Customer','THB',0,0),\
             ('foreign-party','foreign','customer','FCUST','Foreign','USD',0,0);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,created_by,created_at,updated_at) VALUES \
             ('order-sales','company','branch-1','dept-1','sales','SO-1','party','warehouse','THB','2026-11-01','2026-12-01',100,0,'confirmed','creator-a',1,9),\
             ('order-quote','company','branch-2',NULL,'quote','SO-2','party','warehouse','THB','2026-11-02','2026-12-05',200,0,'draft','creator-b',2,12),\
             ('order-purchase','company','branch-1',NULL,'purchase','PO-1','party','warehouse','THB','2026-11-03','2026-12-03',300,0,'submitted','creator-a',3,99),\
             ('order-done','company','branch-1',NULL,'sales','SO-3','party','warehouse','THB','2026-11-04','2026-12-04',400,0,'fulfilled','creator-a',4,98),\
             ('order-foreign','foreign','branch-1',NULL,'sales','SO-F','foreign-party','warehouse','USD','2026-11-05','2026-12-06',500,0,'confirmed','creator-c',5,97);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    use super::fixture;

    #[tokio::test]
    async fn order_other_flow_rows_scope_mapping_and_permission_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Unscoped actor: quote+sales outside terminal states only,
            // due_date order; purchase/fulfilled/foreign rows excluded
            // by the registered plan itself.
            let rows = read_order_other_flow_work_rows_pg(&mut transaction, &actor())
                .await
                .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["order-sales", "order-quote"]);
            assert_eq!(rows[0].title, "SO-1");
            assert_eq!(rows[0].updated_at, 9);
            assert_eq!(rows[0].archived_at, None);
            assert_eq!(rows[0].source_type, None);
            assert_eq!(rows[0].created_by.as_deref(), Some("creator-a"));
            assert_eq!(rows[1].title, "SO-2");

            // Branch bind narrows to the selected branch.
            let branched = CommerceOtherFlowWorkActor {
                branch_id: Some("branch-1".into()),
                ..actor()
            };
            let rows = read_order_other_flow_work_rows_pg(&mut transaction, &branched)
                .await
                .unwrap();
            assert_eq!(
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["order-sales"]
            );

            // Foreign company sees only its own rows.
            let foreign = CommerceOtherFlowWorkActor {
                company_id: "foreign".into(),
                ..actor()
            };
            let rows = read_order_other_flow_work_rows_pg(&mut transaction, &foreign)
                .await
                .unwrap();
            assert_eq!(
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["order-foreign"]
            );

            // Without commerce.read: exact permission denial, no read.
            let denied = CommerceOtherFlowWorkActor {
                has_commerce_read: false,
                ..actor()
            };
            let error = read_order_other_flow_work_rows_pg(&mut transaction, &denied)
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PERMISSION_REQUIRED");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
        })
        .await;
    }
}
