#[path = "../../../../tests/support/quality/quality-facts.rs"]
mod facts;
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;
use erpx_quality_server::public::quality_plan_execute::{
    PgQualityPlanExecutor, execute_lock_plan_on,
};
use serde_json::{Value, json};
use sqlx::Row;
#[tokio::test]
async fn plan_executor_reads_guards_writes_and_locks_on_postgres() {
    fixture::with_database(2, |pool| async move {
        facts::setup(&pool).await;
        facts::hold(&pool, "hold-1").await;
        facts::specification(&pool, "spec").await;
        let executor = PgQualityPlanExecutor::new(pool.clone());
        let rows = executor
            .read_plan("quality_rd_legacy_attachment_scope", &[json!("hold-1")])
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["company_id"], "company");
        assert_eq!(rows[0]["branch_id"], "branch");
        let missing = executor
            .read_plan("quality_rd_legacy_attachment_scope", &[json!("hold-missing")])
            .await
            .unwrap()
            .unwrap();
        assert!(missing.is_empty());
        let allowed = executor
            .read_plan(
                "quality_rd_attach_spec_cas",
                &[json!("spec"), json!("company"), json!(2)],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(allowed[0]["allowed"], true);
        let denied = executor
            .read_plan(
                "quality_rd_attach_spec_cas",
                &[json!("spec"), json!("company-other"), json!(2)],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(denied[0]["allowed"], false);
        let stepped = executor
            .read_plan(
                "quality_rd_attachment_spec_version_step",
                &[json!(1_800_000_000_000_i64), json!("spec"), json!(2)],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stepped[0]["affected"], 1);
        let version: i64 = sqlx::query_scalar("SELECT version FROM inventory_quality_specs WHERE id='spec'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(version, 3);
        let stale = executor
            .read_plan(
                "quality_rd_attachment_spec_version_step",
                &[json!(1_800_000_000_001_i64), json!("spec"), json!(2)],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stale[0]["affected"], 0);
        sqlx::query(
            "INSERT INTO inventory_quality_alerts(id,hold_id,phase,source_version,due_date,detected_at) VALUES('alert-1','hold-1','due_soon',1,'2026-11-10',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let alerts = executor
            .read_plan(
                "quality_rd_alerts",
                &[json!("user-1"), json!("company"), Value::Null, Value::Null],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0]["due_date"], "2026-11-10");
        assert_eq!(alerts[0]["company_id"], "company");
        let foreign_alerts = executor
            .read_plan(
                "quality_rd_alerts",
                &[json!("user-1"), json!("company-other"), Value::Null, Value::Null],
            )
            .await
            .unwrap()
            .unwrap();
        assert!(foreign_alerts.is_empty());
        let inserted = executor
            .read_plan(
                "quality_rd_customer_return_hold_insert",
                &[
                    json!("hold-2"),
                    json!("company"),
                    json!("branch"),
                    json!("warehouse"),
                    json!("product"),
                    json!("Damaged packaging requires independent review"),
                    json!("2026-11-10"),
                    json!("maker"),
                    json!(0),
                    json!(0),
                    Value::Null,
                    json!(5000),
                    json!("commerce_order"),
                    json!("order-1"),
                    json!("spec"),
                    json!(3),
                ],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(inserted[0]["affected"], 1);
        let inserted_company: String = sqlx::query_scalar(
            "SELECT company_id FROM inventory_quality_holds WHERE id='hold-2'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(inserted_company, "company");
        let fragment = executor
            .read_plan("quality_rd_record_source_relevant_staff", &[])
            .await
            .unwrap();
        assert!(fragment.is_none());
        let locked = executor.lock_plan("quality_lock_supply_obligations", &[]).await.unwrap();
        assert_eq!(locked, Some(()));
        let oversized = "\u{00e9}".repeat(16 * 1024 + 1);
        let rejected = executor
            .read_plan("quality_rd_legacy_attachment_scope", &[json!(oversized)])
            .await
            .unwrap_err();
        assert_eq!(rejected.code, "QUALITY_PLAN_EXECUTE_INVALID");
        let mut connection = pool.raw().acquire().await.unwrap();
        let outside = execute_lock_plan_on(
            &mut connection,
            "quality_lock_supply_obligations",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(outside.code, "QUALITY_PLAN_EXECUTE_TRANSACTION_REQUIRED");
        let mut tx = pool.raw().begin().await.unwrap();
        let inside = execute_lock_plan_on(&mut tx, "quality_lock_supply_obligations", &[])
            .await
            .unwrap();
        assert_eq!(inside, Some(()));
        tx.rollback().await.unwrap();
        let row = sqlx::query("SELECT id FROM inventory_quality_holds WHERE id='hold-1' AND company_id='company'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(row.get::<String, _>(0), "hold-1");
    })
    .await;
}
