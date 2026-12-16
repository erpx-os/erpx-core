#![allow(dead_code)]
//! Native Support SLA breach-alert work rows over leased PostgreSQL.
//! DB-gated: runs through `review::account::with_system`. Register in
//! `platform/composition/Cargo.toml` as a `[[test]]` target (lead-owned
//! path), beside `support_ticket_read_postgres`.
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_platform_shared_server::public::Clock;
use erpx_support_server::public::sla_alert_work::{load_sla_alert_work, SlaAlertWorkScope};

fn scope(
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    settle_existing: Option<bool>,
) -> SlaAlertWorkScope {
    SlaAlertWorkScope {
        company_id: company.into(),
        user_id: "fixture-b".into(),
        branch_id: branch.map(str::to_owned),
        department_id: department.map(str::to_owned),
        support_read: true,
        settle_existing,
    }
}

async fn serializable<'c>(
    pool: &'c erpx_platform_runtime_server::public::postgres::DatabasePool,
) -> sqlx::Transaction<'c, sqlx::Postgres> {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

async fn configure(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool, now: i64) {
    sqlx::raw_sql(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES\
         ('person-a','fixture-a','company','Synthetic Agent','TH','active',1,'synthetic-fixture',0,0),\
         ('person-b','fixture-b','company','Synthetic Manager','TH','active',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES\
         ('engagement-a','person-a','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0),\
         ('engagement-b','person-b','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES\
         ('company','fixture-a','local:fixture-a','person-a','active','local',1),\
         ('company','fixture-b','local:fixture-b','person-b','active','local',1) ON CONFLICT DO NOTHING;\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id)VALUES\
         ('support-holding-b','fixture-b','support_manager','[\"support\"]','company',0,9007199254740991,3,'holding',NULL),\
         ('support-holding-a','fixture-a','support_agent','[\"support\"]','company',0,9007199254740991,3,'holding',NULL) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO support_tickets(id,company_id,branch_id,department_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at,source_kind)VALUES\
         ('ticket-clock','company','branch-1','department-1','Clock case','Resolution target is attached.','fixture-a','2026-11-16','open',1,'fixture-a',160,360,'general'),\
         ('ticket-clock-2','company','branch-2','department-2','Other clock case','Resolution target is attached elsewhere.','fixture-a','2026-11-17','open',1,'fixture-a',161,361,'general'),\
         ('ticket-other-company','other','branch-9',NULL,'Foreign ticket','This row must never cross the Company.','fixture-a','2026-11-12','open',1,'fixture-a',120,320,'general');\
         INSERT INTO support_sla_alerts(id,ticket_id,source_version,breached_at,detected_at,version,acknowledged_by,acknowledged_at,reason)VALUES\
         ('alert-1','ticket-clock',1,{breached},{detected},1,NULL,NULL,NULL),\
         ('alert-2','ticket-clock-2',1,{breached},{detected},2,'fixture-b',{acked},'Manager has taken responsibility for follow-up'),\
         ('alert-foreign','ticket-other-company',1,{breached},{detected},1,NULL,NULL,NULL);",
        breached = now - 300,
        detected = now - 200,
        acked = now - 100,
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn sla_alert_work_rows_are_scoped_typed_and_never_cross_companies() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = &p.system.holdings[0];
        let now = p.system.scenario.clock.now().get();
        configure(pool, now).await;

        let mut tx = serializable(pool).await;

        // Company-wide holding read: both company alerts, typed and raw.
        let work = load_sla_alert_work(&mut tx, scope("company", None, None, Some(true)))
            .await
            .unwrap();
        assert_eq!(work.settle_existing, Some(true));
        let ids: Vec<&str> = work.rows.iter().map(|row| row.id.as_str()).collect();
        assert!(ids.contains(&"alert-1"));
        assert!(ids.contains(&"alert-2"));
        assert!(!ids.contains(&"alert-foreign"));
        let alert = work
            .rows
            .iter()
            .find(|row| row.id == "alert-1")
            .expect("alert-1");
        assert_eq!(alert.ticket_id, "ticket-clock");
        assert_eq!(alert.title, "Clock case");
        assert_eq!(alert.company_id, "company");
        assert_eq!(alert.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(alert.department_id.as_deref(), Some("department-1"));
        assert_eq!(alert.breached_at, now - 300);
        assert_eq!(alert.detected_at, now - 200);
        assert_eq!(alert.source_version, 1);
        assert_eq!(alert.version, 1);
        assert_eq!(alert.can_ack, 1);
        assert_eq!(alert.recipients, 1);
        assert!(!alert.acknowledged());
        assert!(alert.acknowledged_by.is_none());
        assert!(alert.acknowledged_at.is_none());

        let acked = work
            .rows
            .iter()
            .find(|row| row.id == "alert-2")
            .expect("alert-2");
        assert!(acked.acknowledged());
        assert_eq!(acked.acknowledged_by.as_deref(), Some("fixture-b"));
        assert_eq!(acked.acknowledged_at, Some(now - 100));
        assert_eq!(acked.version, 2);

        // Selected branch/department scopes mask other rows.
        let branch = load_sla_alert_work(
            &mut tx,
            scope("company", Some("branch-1"), None, Some(true)),
        )
        .await
        .unwrap();
        assert_eq!(
            branch.rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["alert-1"]
        );
        let department = load_sla_alert_work(
            &mut tx,
            scope("company", Some("branch-1"), Some("department-1"), Some(true)),
        )
        .await
        .unwrap();
        assert_eq!(department.rows.len(), 1);
        assert_eq!(department.rows[0].id, "alert-1");

        // Empty scope: an absent branch matches nothing.
        let empty = load_sla_alert_work(
            &mut tx,
            scope("company", Some("branch-absent"), None, Some(true)),
        )
        .await
        .unwrap();
        assert!(empty.rows.is_empty());

        // Foreign company scope never surfaces this company's alerts, and a
        // company scope never surfaces the foreign alert (asserted above).
        let foreign = load_sla_alert_work(&mut tx, scope("other", None, None, Some(true)))
            .await
            .unwrap();
        assert!(!foreign.rows.iter().any(|row| row.id == "alert-1"));
        assert!(!foreign.rows.iter().any(|row| row.id == "alert-2"));

        // Purchase settle flag passthrough: raw `can_ack` is untouched at
        // every flag value; intersecting it is the Work Projection rule.
        for settle_existing in [Some(false), None] {
            let gated = load_sla_alert_work(
                &mut tx,
                scope("company", Some("branch-1"), None, settle_existing),
            )
            .await
            .unwrap();
            assert_eq!(gated.settle_existing, settle_existing);
            assert_eq!(gated.rows.len(), 1);
            assert_eq!(gated.rows[0].can_ack, 1);
            assert_eq!(gated.rows[0].recipients, 1);
        }

        tx.rollback().await.unwrap();
    })
    .await;
}
