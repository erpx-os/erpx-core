//! People Payroll-owned SQL ports consumed by native callers. The company/month
//! count is byte-identical to `agentExpenseMonthlyCount`; binds and the caller's
//! command unit stay outside this owner.
//!
//! The authority snapshot below is the exact port of
//! `expenseAuthoritySnapshot` in `adapters/expense-routing.ts`: the same JSON
//! image of organization nodes, people, engagements, levels, positions, the
//! spending template and active assignments, captured on the caller connection
//! before a command and compared inside the caller's committing batch.

use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// Retained expense-AI monthly count, company then month.
pub const EXPENSE_MONTHLY_USAGE_COUNT_SQL: &str =
    "SELECT count(*) FROM expense_ai_usage WHERE company_id=$1 AND month=$2";

#[cfg(test)]
const ORG_NODES: &str = "SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes";
#[cfg(test)]
const ORG_POSITIONS: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"level_id\",\"reports_to_position_id\",\"is_ceo\",\"active\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"requirements\",\"roster_required\" FROM organization_positions";
#[cfg(test)]
const STAFF_LEVELS_INNER: &str = "SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels";
#[cfg(test)]
const STAFF_LEVELS: &str = "SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) staff_levels";
#[cfg(test)]
const SPENDING_TEMPLATE: &str = "SELECT \"company_id\",\"version\",\"exceptions_json\",\"reason\",\"updated_by\",\"updated_at\" FROM spending_approval_templates";
#[cfg(test)]
const ASSIGNMENTS: &str = "SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments";

/// Exact retained `authoritySnapshotSql`, with its `?` binds in original order.
/// The caller owns connection, transaction and assertion staging.
pub const EXPENSE_AUTHORITY_SNAPSHOT_SQL: &str = concat!(
    "SELECT jsonb_build_object(\n",
    "  'organization',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'status',status,'parent',parent_id,'branch',branch_id)) FROM (SELECT * FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE company_id=? ORDER BY id)),\n",
    "  'people',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'user',user_id,'status',status,'merged',merged_into_id)) FROM (SELECT * FROM hr_people WHERE company_id=? ORDER BY id)),\n",
    "  'engagements',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'person',person_id,'version',version,'status',status,'branch',branch_id,'department',department_id,'level',level_id,'manager',manager_person_id,'start',start_date,'end',end_date,'position',position_id)) FROM (SELECT * FROM hr_engagements WHERE company_id=? ORDER BY id)),\n",
    "  'levels',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'rank',rank,'number',level_number,'active',active)) FROM (SELECT * FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) staff_levels) staff_levels WHERE company_id=? ORDER BY id)),\n",
    "  'positions',(SELECT erpx_json_array_agg(to_jsonb(p)) FROM (SELECT * FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"level_id\",\"reports_to_position_id\",\"is_ceo\",\"active\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"requirements\",\"roster_required\" FROM organization_positions) organization_positions WHERE company_id=? ORDER BY id) p),\n",
    "  'template',(SELECT to_jsonb(t) FROM (SELECT \"company_id\",\"version\",\"exceptions_json\",\"reason\",\"updated_by\",\"updated_at\" FROM spending_approval_templates) t WHERE company_id=?),\n",
    "  'assignments',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'user',user_id,'role',role,'scope',scope_kind,'node',scope_node_id)) FROM (SELECT * FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY id))\n",
    ") snapshot"
);

/// The retained guard condition: `(${authoritySnapshotSql})=?` with the last
/// bind carrying the captured image. The explicit `jsonb` cast lets a bound
/// text value compare with the `jsonb` snapshot on PostgreSQL.
pub fn expense_authority_condition() -> String {
    format!("({EXPENSE_AUTHORITY_SNAPSHOT_SQL})=?::jsonb")
}

/// A captured purchase-approval-authority image and the guard binds. The owner
/// reads only on the supplied connection; the caller stages the assertion in
/// its own committing batch under the label `purchase-approval-authority`.
#[derive(Clone, Debug)]
pub struct ExpenseAuthoritySnapshot {
    pub snapshot: String,
    pub condition: String,
    pub args: Vec<String>,
}

/// Capture the same authority image the retained TypeScript writer captures
/// before deciding an employee request. Seven company binds, in the retained
/// order, are exposed for the caller's assertion. The read executes the
/// registered `people_payroll_rd_expense_authority_snapshot` plan verbatim;
/// the retained condition text above (snapshot SQL + `=?::jsonb`) is kept
/// byte-identical for existing composition consumers.
pub async fn expense_authority_snapshot(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<ExpenseAuthoritySnapshot, PgTransactionError<BusinessError>> {
    let args = vec![company_id.to_owned(); 7];
    let statement = crate::adapters::native_read_sql::read_statement(
        crate::adapters::native_read_sql::RD_EXPENSE_AUTHORITY_SNAPSHOT,
    )
    .expect("expense authority snapshot plan must be registered");
    assert_eq!(statement.bind_count, 7, "snapshot plan bind count drift");
    let mut index = 0;
    let sql: String = statement
        .sql
        .chars()
        .map(|character| {
            if character == '?' {
                index += 1;
                format!("${index}")
            } else {
                character.to_string()
            }
        })
        .collect();
    let mut query = sqlx::query_scalar::<_, serde_json::Value>(sqlx::AssertSqlSafe(sql));
    for arg in &args {
        query = query.bind(arg);
    }
    let image: serde_json::Value = query.fetch_one(connection).await?;
    Ok(ExpenseAuthoritySnapshot {
        snapshot: image.to_string(),
        condition: expense_authority_condition(),
        args,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expense_count_matches_the_retained_owner_fragment() {
        assert_eq!(
            EXPENSE_MONTHLY_USAGE_COUNT_SQL,
            "SELECT count(*) FROM expense_ai_usage WHERE company_id=$1 AND month=$2"
        );
        let projection = crate::adapters::pp_read_tail_r32_sources::render_pp_rd32_two_col_projection(
            "count(*)",
            "expense_ai_usage",
            "company_id",
            "month",
        );
        assert_eq!(
            projection.replacen('?', "$1", 1).replacen('?', "$2", 1),
            EXPENSE_MONTHLY_USAGE_COUNT_SQL
        );
    }

    #[test]
    fn authority_snapshot_matches_the_retained_owner_fragments() {
        let source = include_str!("native_read_sql.rs");
        assert!(source.contains("'organization',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'status',status,'parent',parent_id,'branch',branch_id))"));
        assert!(source.contains("'assignments',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'user',user_id,'role',role,'scope',scope_kind,'node',scope_node_id))"));
        let caller = include_str!("expense-workflow.ts");
        assert!(
            caller.contains("authority: actor => expenseAuthoritySnapshot(write, actor.companyId)")
        );
        assert_eq!(EXPENSE_AUTHORITY_SNAPSHOT_SQL.matches('?').count(), 7);
        assert_eq!(expense_authority_condition().matches('?').count(), 8);
        assert!(EXPENSE_AUTHORITY_SNAPSHOT_SQL.contains(ORG_NODES));
        assert!(EXPENSE_AUTHORITY_SNAPSHOT_SQL.contains(STAFF_LEVELS_INNER));
        assert!(EXPENSE_AUTHORITY_SNAPSHOT_SQL.contains(ORG_POSITIONS));
        assert!(EXPENSE_AUTHORITY_SNAPSHOT_SQL.contains(SPENDING_TEMPLATE));
        assert!(EXPENSE_AUTHORITY_SNAPSHOT_SQL.contains(ASSIGNMENTS));
    }
    #[test]
    fn snapshot_sql_matches_registered_plan_up_to_whitespace() {
        // The retained condition text is built from
        // EXPENSE_AUTHORITY_SNAPSHOT_SQL while the read executes the
        // registered plan; pin semantic identity (whitespace-insensitive)
        // so the two can never drift into different images.
        let statement = crate::adapters::native_read_sql::read_statement(
            crate::adapters::native_read_sql::RD_EXPENSE_AUTHORITY_SNAPSHOT,
        )
        .expect("snapshot plan registered");
        assert_eq!(statement.bind_count, 7);
        let normalize = |sql: &str| sql.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(
            normalize(EXPENSE_AUTHORITY_SNAPSHOT_SQL),
            normalize(statement.sql)
        );
        // Field-identical contract with the finance evidence guard capture:
        // condition binds are [7 company args..., snapshot image].
        let condition = expense_authority_condition();
        assert_eq!(condition.matches('?').count(), 8);
        assert!(condition.ends_with("=?::jsonb"));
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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES              ('company','company','main-company','Company',NULL,'company',NULL,'active',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn condition_holds(
        connection: &mut PgConnection,
        capture: &ExpenseAuthoritySnapshot,
    ) -> bool {
        let mut index = 0;
        let sql: String = capture
            .condition
            .chars()
            .map(|character| {
                if character == '?' {
                    index += 1;
                    format!("${index}")
                } else {
                    character.to_string()
                }
            })
            .collect();
        let mut query = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(format!("SELECT {sql}")));
        for arg in &capture.args {
            query = query.bind(arg);
        }
        query
            .bind(&capture.snapshot)
            .fetch_one(&mut *connection)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn snapshot_shape_condition_and_empty_company_over_postgres() {
        use sqlx::Connection as _;
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();

            let capture = expense_authority_snapshot(&mut tx, "company").await.unwrap();
            assert_eq!(capture.args, vec!["company".to_owned(); 7]);
            let image: serde_json::Value = serde_json::from_str(&capture.snapshot).unwrap();
            let keys: Vec<&str> = image.as_object().unwrap().keys().map(String::as_str).collect();
            assert_eq!(
                keys,
                ["assignments", "engagements", "levels", "organization", "people", "positions", "template"]
            );
            assert!(condition_holds(&mut tx, &capture).await);

            // Any snapshot-covered mutation flips the condition.
            sqlx::query(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES ('branch','branch','one','Branch One','company','company','branch','active',1)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            assert!(!condition_holds(&mut tx, &capture).await);

            // Empty company: every aggregate is absent, image still
            // captures and self-compares true.
            let empty = expense_authority_snapshot(&mut tx, "no-such-company").await.unwrap();
            assert_eq!(empty.args, vec!["no-such-company".to_owned(); 7]);
            let image: serde_json::Value = serde_json::from_str(&empty.snapshot).unwrap();
            let object = image.as_object().unwrap();
            assert_eq!(object.len(), 7);
            assert!(object.values().all(|value| value.is_null()
                || value.as_array().is_some_and(|rows| rows.is_empty())));
            assert!(condition_holds(&mut tx, &empty).await);

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
