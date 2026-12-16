//! PostgreSQL adapter for the PMS operational work read.
//!
//! Executes the existing closed `pms_rd_home_tasks` dynamic plan
//! ([`plan_dynamic_read`] with `mine = false`, no property or label
//! filter) on the caller's already-open connection — the same
//! statement the retained TypeScript `tasks()` ran through the native
//! PMS read transport. No SQL is duplicated here: the eight closed
//! permission flags and the routing binds are planned by the owner
//! planner, only its `?` markers are converted to Postgres `$n`
//! binds. The caller owns the connection and its unit; no lock is
//! taken and nothing is committed. Visibility stays with the plan:
//! Company/branch scope, the flag-gated operational kinds and the
//! readable-source assignment EXISTS are all in the retained SQL.

use crate::adapters::native_read_dynamic::{PMS_RD_HOME_TASKS, plan_dynamic_read};
use crate::application::pms_work::{PmsWorkFuture, PmsWorkRead};
use crate::domain::pms_work::{PmsWorkActor, PmsWorkRow, source_invalid_work};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Retained `taskFlags` order (`adapters/pms/home.ts`), matching the
/// planner's closed flag placeholders.
const TASK_FLAG_PERMISSIONS: [&str; 8] = [
    "finance.approve",
    "pms.cashier",
    "pms.approve",
    "pms.audit",
    "pms.frontdesk",
    "pms.housekeeping",
    "pms.inspect",
    "pms.maintenance",
];

fn opt_text(value: &Option<String>) -> Value {
    value
        .as_ref()
        .map_or(Value::Null, |text| Value::String(text.clone()))
}

/// The planner's 19 values for the operational (non-`mine`) work read:
/// eight closed flags, `mine = false`, then the retained `taskQuery`
/// binds for no property and no label filter.
fn plan_values(actor: &PmsWorkActor) -> Vec<Value> {
    let mut values: Vec<Value> = TASK_FLAG_PERMISSIONS
        .iter()
        .map(|permission| Value::Bool(actor.has_permission(permission)))
        .collect();
    values.push(Value::Bool(false));
    let branch = opt_text(&actor.branch_id);
    values.extend([
        Value::String(actor.user_id.clone()),
        Value::String(actor.company_id.clone()),
        branch.clone(),
        branch,
        Value::Null,
        Value::Null,
        Value::String(actor.user_id.clone()),
        opt_text(&actor.assignment_id),
        Value::Null,
        Value::Null,
    ]);
    values
}

/// Convert the planned statement's `?` markers to Postgres `$n` binds,
/// in placeholder order. The home-tasks plan contains no literal `?`
/// beyond its markers.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

fn bind<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> Result<sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>, Error> {
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Null => query.bind(None::<&str>),
            _ => return Err(Error::from(source_invalid_work())),
        };
    }
    Ok(query)
}

fn row(raw: &sqlx::postgres::PgRow) -> Result<PmsWorkRow, Error> {
    Ok(PmsWorkRow {
        id: raw.try_get("id")?,
        property_id: raw.try_get("property_id")?,
        kind: raw.try_get("kind")?,
        data: raw.try_get("data")?,
        version: raw.try_get("version")?,
        updated_at: raw.try_get("updated_at")?,
        company_id: raw.try_get("company_id")?,
        branch_id: raw.try_get("branch_id")?,
        property_name: raw.try_get("property_name")?,
        business_date: raw.try_get("business_date")?,
        label: raw.try_get("label")?,
        urgent: raw.try_get::<Option<bool>, _>("urgent")?.unwrap_or(false),
        actionable: raw
            .try_get::<Option<bool>, _>("actionable")?
            .unwrap_or(false),
        room_number: raw.try_get("room_number")?,
        page_key: raw.try_get("page_key")?,
    })
}

/// Read-only PMS work repository bound to the caller's connection.
pub struct PgPmsWork<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgPmsWork<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    async fn rows(&mut self, actor: &PmsWorkActor) -> Result<Vec<PmsWorkRow>, Error> {
        let values = plan_values(actor);
        let plan = plan_dynamic_read(PMS_RD_HOME_TASKS, &values)
            .ok_or_else(|| Error::from(source_invalid_work()))?;
        let raw_rows = bind(
            sqlx::query(AssertSqlSafe(positional(&plan.sql))),
            &plan.values,
        )?
        .fetch_all(&mut *self.connection)
        .await?;
        let mut rows = Vec::with_capacity(raw_rows.len());
        for raw in &raw_rows {
            let row = row(raw)?;
            row.validate_source()?;
            rows.push(row);
        }
        Ok(rows)
    }
}

impl PmsWorkRead for PgPmsWork<'_> {
    fn work_rows<'a>(&'a mut self, actor: &'a PmsWorkActor) -> PmsWorkFuture<'a, Vec<PmsWorkRow>> {
        Box::pin(async move {
            match self.rows(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid_work()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    #[path = "../../../../../../../tests/support/rust-postgres.rs"]
    mod fixture;
    use super::*;
    use crate::adapters::native_read_dynamic::is_dynamic_read;
    use serde_json::json;

    fn actor() -> PmsWorkActor {
        PmsWorkActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            beta: false,
            assignment_id: Some("grant-1".into()),
            permissions: vec![
                "pms.read".into(),
                "finance.approve".into(),
                "pms.cashier".into(),
                "pms.frontdesk".into(),
                "pms.housekeeping".into(),
            ],
        }
    }

    #[test]
    fn resolver_pins_the_registered_home_tasks_plan() {
        assert!(is_dynamic_read(PMS_RD_HOME_TASKS));
        assert!(!is_dynamic_read("pms_work_missing"));
    }

    #[test]
    fn positional_conversion_numbers_every_placeholder_in_order() {
        assert_eq!(
            positional(
                "SELECT * FROM x WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND user_id=?"
            ),
            "SELECT * FROM x WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$3) AND user_id=$4"
        );
        assert_eq!(positional("SELECT 1"), "SELECT 1");
        assert_eq!(positional("?"), "$1");
    }

    #[test]
    fn plan_values_carry_flags_mine_and_retained_binds() {
        let values = plan_values(&actor());
        assert_eq!(values.len(), 19);
        assert_eq!(
            values[..9],
            [
                json!(true),
                json!(true),
                json!(false),
                json!(false),
                json!(true),
                json!(true),
                json!(false),
                json!(false),
                json!(false),
            ]
        );
        assert_eq!(
            values[9..],
            [
                json!("user-1"),
                json!("company"),
                json!("branch-1"),
                json!("branch-1"),
                Value::Null,
                Value::Null,
                json!("user-1"),
                json!("grant-1"),
                Value::Null,
                Value::Null,
            ]
        );
    }

    #[test]
    fn plan_values_scope_branch_and_assignment_when_absent() {
        let wide = PmsWorkActor {
            branch_id: None,
            assignment_id: None,
            ..actor()
        };
        let values = plan_values(&wide);
        assert_eq!(values[11], Value::Null);
        assert_eq!(values[12], Value::Null);
        assert_eq!(values[16], Value::Null);
    }

    #[test]
    fn planned_statement_keeps_ten_binds_and_no_flag_placeholders() {
        let actor = actor();
        let plan = plan_dynamic_read(PMS_RD_HOME_TASKS, &plan_values(&actor)).expect("plan");
        assert_eq!(plan.values.len(), 10);
        assert!(!plan.sql.contains("__PERM_"));
        assert_eq!(plan.sql.matches('?').count(), 10);
        assert!(plan.sql.contains("WITH operational AS MATERIALIZED"));
        // A short bind list fails closed in the planner, never reaching SQL.
        assert!(plan_dynamic_read(PMS_RD_HOME_TASKS, &plan_values(&actor)[..18]).is_none());
    }

    /// DB-gated allow/scope/presentation proof over real migrated
    /// PostgreSQL. Skips (passes) when no test admin URL is configured,
    /// so the plain lib lane stays green without a database.
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };

    const COMPANY: &str = "company";
    const OTHER_COMPANY: &str = "other-company";

    async fn migrate(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
            .await
            .unwrap();
    }

    async fn seed(pool: &DatabasePool) {
        migrate(pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
             ('company','company','company','Company',NULL,'company',NULL,'active'), \
             ('branch-1','branch','branch-1','Branch 1','company','company','branch-1','active'), \
             ('branch-2','branch','branch-2','Branch 2','company','company','branch-2','active'), \
             ('other-company','company','other','Other',NULL,'other-company',NULL,'active'), \
             ('branch-9','branch','branch-9','Branch 9','other-company','other-company','branch-9','active')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','e2e_pms_worker','E2E PMS Worker',false,1,'active'); \
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
             VALUES('*','e2e_pms_worker',1,'[\"pms.read\",\"finance.read\",\"finance.approve\",\"pms.cashier\",\"pms.approve\",\"pms.audit\",\"pms.frontdesk\",\"pms.housekeeping\",\"pms.inspect\",\"pms.maintenance\",\"pms.reports\"]','[]','[\"holding\"]','fixture',0); \
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('grant-1','user-1','e2e_pms_worker','[\"pms\"]','company',0,8000000000000000,1,'holding')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let properties = [
            ("prop-1", COMPANY, "branch-1", "Riverside"),
            ("prop-2", COMPANY, "branch-2", "Lakeside"),
            ("prop-9", OTHER_COMPANY, "branch-9", "Foreign"),
        ];
        for (id, company, branch, name) in properties {
            sqlx::query(
                "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES($1,$2,$3,$4,'2026-11-04','open','{}',1,'maker',1)",
            )
            .bind(id).bind(company).bind(branch).bind(name)
            .execute(pool.raw()).await.unwrap();
        }
        let records: [(&str, &str, &str, serde_json::Value, i64); 10] = [
            (
                "room-1",
                "prop-1",
                "room",
                json!({"active": true, "cleanliness": "dirty", "number": "101"}),
                101,
            ),
            (
                "room-2",
                "prop-1",
                "room",
                json!({"active": true, "cleanliness": "dirty", "number": "102"}),
                102,
            ),
            (
                "task-1",
                "prop-1",
                "task",
                json!({"state": "dirty", "roomId": "room-2", "type": "housekeeping"}),
                103,
            ),
            (
                "stay-1",
                "prop-1",
                "stay",
                json!({"state": "reserved", "arrival": "2026-11-04", "roomId": "room-1", "guestAccountId": "ga-1"}),
                104,
            ),
            (
                "refund-1",
                "prop-1",
                "refund",
                json!({"state": "approved", "requestedBy": "other-user"}),
                105,
            ),
            (
                "night-1",
                "prop-1",
                "night",
                json!({"state": "blocked"}),
                106,
            ),
            (
                "folio-1",
                "prop-1",
                "entry",
                json!({"state": "posted"}),
                107,
            ),
            (
                "shift-1",
                "prop-1",
                "shift",
                json!({"state": "open", "userId": "user-1"}),
                108,
            ),
            (
                "task-2",
                "prop-2",
                "task",
                json!({"state": "dirty", "roomId": "room-9", "type": "housekeeping"}),
                109,
            ),
            (
                "task-9",
                "prop-9",
                "task",
                json!({"state": "dirty", "type": "housekeeping"}),
                110,
            ),
        ];
        for (id, property_id, kind, data, updated_at) in records {
            sqlx::query(
                "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,$2,$3,$4,1,$5)",
            )
            .bind(id).bind(property_id).bind(kind).bind(data.to_string()).bind(updated_at)
            .execute(pool.raw()).await.unwrap();
        }
        sqlx::query(
            "INSERT INTO pms_transfer_requests(id,company_id,property_id,guest_account_id,shift_id,kind,business_date,currency,amount_minor,reference,state,version,recorded_by,created_at,updated_at) VALUES('transfer-1','company','prop-1','folio-1','shift-1','receipt','2026-11-04','THB',10700,'ref-1','pending',1,'other-user',111,111)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn db_actor(branch: Option<&str>) -> PmsWorkActor {
        PmsWorkActor {
            user_id: "user-1".into(),
            company_id: COMPANY.into(),
            branch_id: branch.map(str::to_owned),
            department_id: None,
            beta: false,
            assignment_id: Some("grant-1".into()),
            permissions: TASK_FLAG_PERMISSIONS
                .iter()
                .map(|permission| (*permission).to_owned())
                .chain(["pms.read".to_owned()])
                .collect(),
        }
    }

    #[tokio::test]
    async fn postgres_work_rows_allow_scope_and_present() {
        if std::env::var("ERPX_TEST_ADMIN_URL")
            .map(|value| value.is_empty())
            .unwrap_or(true)
        {
            return;
        }
        fixture::with_database(2, |pool| async move {
            seed(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();

            // Branch-scoped: only branch-1 operational kinds appear.
            let scoped = db_actor(Some("branch-1"));
            let rows = crate::application::pms_work::pms_work(
                &mut PgPmsWork::new(&mut connection),
                &scoped,
            )
            .await
            .unwrap();
            let mut ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            ids.sort_unstable();
            assert_eq!(
                ids,
                [
                    "night-1",
                    "refund-1",
                    "room-1",
                    "shift-1",
                    "stay-1",
                    "task-1",
                    "transfer-1"
                ]
            );

            let by_id = |id: &str| rows.iter().find(|row| row.id == id).unwrap().view(&scoped);
            let transfer = by_id("transfer-1");
            assert_eq!(transfer.title, "Riverside · Verify bank transfer");
            assert_eq!(
                transfer.href,
                "/finance/hotels?property=prop-1&transfer=transfer-1"
            );
            assert_eq!(transfer.action_kind, "approval");
            assert_eq!(
                transfer.responsible_queue.as_deref(),
                Some("Finance approver")
            );
            let refund = by_id("refund-1");
            assert_eq!(refund.title, "Riverside · Pay approved refund");
            assert_eq!(refund.responsible_queue.as_deref(), Some("Cashier"));
            let stay = by_id("stay-1");
            assert_eq!(stay.label, "arrivals");
            assert!(stay.href.ends_with("&queue=arrivals"), "{}", stay.href);
            let room = by_id("room-1");
            assert_eq!(room.title, "Riverside · 101 · Prepare room");
            let night = by_id("night-1");
            assert_eq!(night.blocker.as_deref(), Some("Resolve day-close blockers"));

            // Company-wide (no branch): the branch-2 task joins, foreign stays out.
            let wide = db_actor(None);
            let rows =
                crate::application::pms_work::pms_work(&mut PgPmsWork::new(&mut connection), &wide)
                    .await
                    .unwrap();
            assert!(rows.iter().any(|row| row.id == "task-2"));
            assert!(!rows.iter().any(|row| row.id == "task-9"));

            // Unknown company scope reads empty, never an error.
            let foreign = PmsWorkActor {
                company_id: "nobody".into(),
                ..db_actor(None)
            };
            let rows = crate::application::pms_work::pms_work(
                &mut PgPmsWork::new(&mut connection),
                &foreign,
            )
            .await
            .unwrap();
            assert!(rows.is_empty());

            // Department scope is denied owner-side without reading.
            let department = PmsWorkActor {
                department_id: Some("dept-1".into()),
                ..db_actor(None)
            };
            let rows = crate::application::pms_work::pms_work(
                &mut PgPmsWork::new(&mut connection),
                &department,
            )
            .await
            .unwrap();
            assert!(rows.is_empty());
        })
        .await;
    }
}
