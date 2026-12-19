#[path = "../../../../tests/support/quality/quality-facts.rs"]
mod facts;
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;
use erpx_platform_shared_server::public::{CompanyId, RecordId, UserId};
use erpx_quality_server::public::quality_plan_execute::{
    PgQualityPlanExecutor, PlanExecutionContext, execute_lock_plan_on, execute_plan,
};
use erpx_quality_server::public::quality_read::QualityActor;
use serde_json::{Value, json};
use sqlx::Row;

fn context() -> PlanExecutionContext {
    PlanExecutionContext {
        actor: QualityActor {
            user_id: UserId::new("user-1").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(RecordId::new("branch").unwrap()),
            department_id: None,
            permissions: vec!["quality.read".into()],
        },
        origin: "https://acme.example.test".into(),
    }
}

#[tokio::test]
async fn plan_executor_reads_guards_writes_and_locks_on_postgres() {
    fixture::with_database(2, |pool| async move {
        facts::setup(&pool).await;
        facts::hold(&pool, "hold-1").await;
        facts::specification(&pool, "spec").await;
        let executor = PgQualityPlanExecutor::new(pool.clone());
        let context = context();
        let rows = executor
            .read_plan(&context, "quality_rd_legacy_attachment_scope", &[json!("hold-1")])
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["company_id"], "company");
        assert_eq!(rows[0]["branch_id"], "branch");
        let missing = executor
            .read_plan(&context, "quality_rd_legacy_attachment_scope", &[json!("hold-missing")])
            .await
            .unwrap()
            .unwrap();
        assert!(missing.is_empty());
        sqlx::query(
            "INSERT INTO inventory_quality_holds(id,company_id,branch_id,warehouse_id,product_id,reason,due_date,status,created_by,created_at,updated_at,quantity_scope)VALUES('hold-foreign','company-other','branch','warehouse','product','Foreign packaging requires independent review','2026-11-10','held','maker',0,0,'whole')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let foreign_scope = executor
            .read_plan(&context, "quality_rd_legacy_attachment_scope", &[json!("hold-foreign")])
            .await
            .unwrap_err();
        assert_eq!(foreign_scope.code, "QUALITY_PLAN_FORBIDDEN");
        let foreign_rows = executor
            .read_plan(&context, "quality_rd_purchase_source_rows", &[])
            .await
            .unwrap_err();
        assert_eq!(foreign_rows.code, "QUALITY_PLAN_FORBIDDEN");
        let allowed = executor
            .read_plan(
                &context,
                "quality_rd_attach_spec_cas",
                &[json!("spec"), json!("company"), json!(2)],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(allowed[0]["allowed"], true);
        let denied = executor
            .read_plan(
                &context,
                "quality_rd_attach_spec_cas",
                &[json!("spec"), json!("company-other"), json!(2)],
            )
            .await
            .unwrap_err();
        assert_eq!(denied.code, "QUALITY_PLAN_FORBIDDEN");
        let step_values = [json!(1_800_000_000_000_i64), json!("spec"), json!(2)];
        let refused = executor
            .read_plan(&context, "quality_rd_attachment_spec_version_step", &step_values)
            .await
            .unwrap_err();
        assert_eq!(refused.code, "QUALITY_PLAN_EXECUTE_INVALID");
        let spec_version: i64 = sqlx::query_scalar("SELECT version FROM inventory_quality_specs WHERE id='spec'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(spec_version, 2);
        let mut stepped_conn = pool.raw().acquire().await.unwrap();
        let stepped = execute_plan(
            &mut stepped_conn,
            "quality_rd_attachment_spec_version_step",
            &step_values,
        )
        .await
        .unwrap();
        assert_eq!(stepped["affected"], 1);
        drop(stepped_conn);
        let version: i64 = sqlx::query_scalar("SELECT version FROM inventory_quality_specs WHERE id='spec'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(version, 3);
        let stale = executor
            .read_plan(
                &context,
                "quality_rd_attach_spec_cas",
                &[json!("spec"), json!("company"), json!(2)],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stale[0]["allowed"], false);
        sqlx::query(
            "INSERT INTO inventory_quality_alerts(id,hold_id,phase,source_version,due_date,detected_at) VALUES('alert-1','hold-1','due_soon',1,'2026-11-10',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let alerts = executor
            .read_plan(
                &context,
                "quality_rd_alerts",
                &[json!("user-1"), json!("company"), json!("branch"), json!("branch")],
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0]["due_date"], "2026-11-10");
        assert_eq!(alerts[0]["company_id"], "company");
        let foreign_alerts = executor
            .read_plan(
                &context,
                "quality_rd_alerts",
                &[json!("user-1"), json!("company-other"), json!("branch"), json!("branch")],
            )
            .await
            .unwrap_err();
        assert_eq!(foreign_alerts.code, "QUALITY_PLAN_FORBIDDEN");
        let insert_values = vec![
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
        ];
        let refused_insert = executor
            .read_plan(&context, "quality_rd_customer_return_hold_insert", &insert_values)
            .await
            .unwrap_err();
        assert_eq!(refused_insert.code, "QUALITY_PLAN_EXECUTE_INVALID");
        let mut insert_conn = pool.raw().acquire().await.unwrap();
        let inserted = execute_plan(
            &mut insert_conn,
            "quality_rd_customer_return_hold_insert",
            &insert_values,
        )
        .await
        .unwrap();
        assert_eq!(inserted["affected"], 1);
        drop(insert_conn);
        let inserted_company: String = sqlx::query_scalar(
            "SELECT company_id FROM inventory_quality_holds WHERE id='hold-2'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(inserted_company, "company");
        let fragment = executor
            .read_plan(&context, "quality_rd_record_source_relevant_staff", &[])
            .await
            .unwrap_err();
        assert_eq!(fragment.code, "QUALITY_PLAN_EXECUTE_INVALID");
        let locked = executor.lock_plan(&context, "quality_lock_supply_obligations", &[]).await.unwrap();
        assert_eq!(locked, Some(()));
        let oversized = "é".repeat(16 * 1024 + 1);
        let rejected = executor
            .read_plan(&context, "quality_rd_legacy_attachment_scope", &[json!(oversized)])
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
