//! Scoped customer follow-up work reads on disposable PostgreSQL.
//!
//! Registration: add a `[[test]]` entry (`sales_followup_work_postgres`)
//! to `modules/sales/server/Cargo.toml`. Mirrors the DB-gated lib test
//! in `src/adapters/customer_followup_work.rs` through the public port.
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgUnitOfWork, TransactionOptions, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::TimestampMillis;
use erpx_sales_server::public::customer_followup_commands::{
    ChangeFollowup, FollowupAction, FollowupReceipt, PgFollowups, change_customer_followup,
};
use erpx_sales_server::public::customer_followup_work::{
    CustomerFollowupWorkItem, FollowupActor, OWNER_INELIGIBLE_BLOCKER, PgCustomerFollowupWork,
    customer_followup_work,
};

const NOW: i64 = 1_800_000_000_000;

fn actor(branch: Option<&str>, permissions: &[&str]) -> FollowupActor {
    FollowupActor {
        user_id: "owner".into(),
        company_id: "company".into(),
        branch_id: branch.map(|value| value.to_owned()),
        department_id: None,
        assignment_id: "assignment-owner".into(),
        role: "sales_manager".into(),
        session_id: None,
        assignment_version: None,
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    }
}

fn manager() -> FollowupActor {
    let mut who = actor(
        Some("branch"),
        &["commerce.read", "commerce.sales", "commerce.approve"],
    );
    who.user_id = "manager".into();
    who.assignment_id = "assignment-manager".into();
    who
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
         VALUES('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
         ('branch-other','branch','branch-other','Other',NULL,'company',NULL,'active',1);\
         INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) \
         VALUES('company','owner','local:owner','active','local',1),\
         ('company','manager','local:manager','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) \
         VALUES('assignment-owner','owner','sales_manager','[]','company','branch',0,9000000000000,NULL,'holding',NULL,'manual'),\
         ('assignment-manager','manager','sales_manager','[]','company','branch',0,9000000000000,NULL,'holding',NULL,'manual');\
         INSERT INTO hr_people(id,company_id,user_id,legal_name,country_code,status,version,created_by,created_at,updated_at,merged_into_id) \
         VALUES('person-owner','company','owner','Person owner','TH','active',1,'fixture',1,1,NULL),\
         ('person-manager','company','manager','Person manager','TH','active',1,'fixture',1,1,NULL);\
         INSERT INTO hr_engagements(id,company_id,person_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) \
         VALUES('engagement-owner','company','person-owner','employee','salaried','active','2020-01-01',NULL,'Sales','THB',1,'fixture',1,1),\
         ('engagement-manager','company','person-manager','employee','salaried','active','2020-01-01',NULL,'Sales','THB',1,'fixture',1,1);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) \
         VALUES('party-1','company','customer','C1','Customer','THB',30,0,'active',1,1,1);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) \
         VALUES('warehouse-1','company','branch','WH1','Main warehouse','active',1);\
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) \
         VALUES('order-1','company','branch',NULL,'quote','Q-1','party-1','warehouse-1','THB','2026-09-02','2026-09-03','','confirmed',1000,0,NULL,3,'owner','owner',100,300),\
         ('sale-1','company','branch',NULL,'sales','S-1','party-1','warehouse-1','THB','2026-09-02','2026-09-03','','confirmed',1000,0,NULL,3,'owner','owner',100,300),\
         ('other-branch','company','branch-other',NULL,'quote','Q-2','party-1','warehouse-1','THB','2026-09-02','2026-09-03','','confirmed',1000,0,NULL,3,'owner','owner',100,300);\
         INSERT INTO customer_followups(id,company_id,order_id,owner_id,due_date,next_action,status,version,created_by,created_at,updated_at) \
         VALUES('quote-followup','company','order-1','owner','2026-10-01','Call customer','open',1,'owner',1,1),\
         ('sale-followup','company','sale-1','owner','2026-10-01','Call customer','open',1,'owner',1,1),\
         ('hidden-followup','company','other-branch','owner','2026-10-01','Call customer','open',1,'owner',1,1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn grant(pool: &DatabasePool, state: &str) {
    let mut transaction = pool.raw().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','sales',1,$1,0,NULL,1,'Isolated Sales follow-up purchase','test:followup-work',$2)",
    )
    .bind(state)
    .bind(NOW)
    .execute(&mut *transaction)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'grant-event',company_id,package_id,'fixture','synthetic-followup-work-grant',NULL,\
         jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,\
           'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 \
         FROM company_package_grants WHERE company_id='company' AND package_id='sales'",
    )
    .bind(NOW)
    .execute(&mut *transaction)
    .await
    .unwrap();
    transaction.commit().await.unwrap();
}

async fn run(
    pool: &DatabasePool,
    who: &FollowupActor,
    mode: PackageEnforcementMode,
) -> Vec<CustomerFollowupWorkItem> {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    let mut pg = PgCustomerFollowupWork::new(&mut tx, mode);
    let items = customer_followup_work(&mut pg, who, mode, TimestampMillis::new(NOW))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    items
}

async fn reassign(pool: &DatabasePool, who: &FollowupActor, id: &str) -> FollowupReceipt {
    let who = who.clone();
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            let id = id.clone();
            Box::pin(async move {
                let mut pg = PgFollowups::new(connection, PackageEnforcementMode::Enforced);
                change_customer_followup(
                    &who,
                    &id,
                    ChangeFollowup {
                        action: FollowupAction::Reassign,
                        expected_version: 1,
                        owner_id: Some("manager".into()),
                        due_date: Some("2026-10-01".into()),
                        reason: "Customer asked the sales manager to take over".into(),
                    },
                    "customer-followup-work-0001",
                    &mut pg,
                    NOW,
                )
                .await
            })
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn followup_work_reads_scope_purchase_and_eligibility_on_postgres() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed(&pool).await;
        let owner = actor(Some("branch"), &["commerce.read", "commerce.sales"]);

        let items = run(&pool, &owner, PackageEnforcementMode::Disabled).await;
        let ids: Vec<&str> = items
            .iter()
            .map(|item| item.presentation.id.as_str())
            .collect();
        assert_eq!(ids, vec!["quote-followup", "sale-followup"]);
        for item in &items {
            assert_eq!(item.presentation.queue, "todo");
            assert!(item.presentation.can_act);
            assert_eq!(item.presentation.relationships, vec!["assigned"]);
            assert_eq!(item.presentation.responsible_queue, "Person owner");
            assert_eq!(item.presentation.title, "Customer follow-up · Customer");
            assert_eq!(item.presentation.due_at, Some(1_790_812_800_000));
        }

        let denied = actor(Some("branch"), &["commerce.sales"]);
        assert!(
            run(&pool, &denied, PackageEnforcementMode::Disabled)
                .await
                .is_empty()
        );

        let other = actor(Some("branch-other"), &["commerce.read", "commerce.sales"]);
        let items = run(&pool, &other, PackageEnforcementMode::Disabled).await;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].presentation.id, "hidden-followup");

        assert!(
            run(&pool, &owner, PackageEnforcementMode::Enforced)
                .await
                .is_empty()
        );

        grant(&pool, "active").await;
        let items = run(&pool, &owner, PackageEnforcementMode::Enforced).await;
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.presentation.can_act));
        assert!(items.iter().all(|item| item.presentation.queue == "todo"));

        // (Draining-purchase redaction is pinned by the unit suites;
        // the grant guard trigger forbids raw state rewrites here.)

        sqlx::query("UPDATE assignments SET revoked_at=1 WHERE id='assignment-owner'")
            .execute(pool.raw())
            .await
            .unwrap();
        let items = run(&pool, &owner, PackageEnforcementMode::Disabled).await;
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| !item.presentation.can_act));
        assert!(
            items
                .iter()
                .all(|item| item.presentation.blocker == Some(OWNER_INELIGIBLE_BLOCKER))
        );

        let manager = manager();
        let receipt = reassign(&pool, &manager, "quote-followup").await;
        assert_eq!(receipt.version, 2);
        assert_eq!(receipt.status, "open");
        let persisted_owner: String = sqlx::query_scalar(
            "SELECT owner_id FROM customer_followups WHERE id='quote-followup'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(persisted_owner, "manager");
        let persisted_version: i64 = sqlx::query_scalar(
            "SELECT version FROM customer_followups WHERE id='quote-followup'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(persisted_version, 2);

        let items = run(&pool, &owner, PackageEnforcementMode::Disabled).await;
        assert_eq!(items.len(), 2);
        let moved = items
            .iter()
            .find(|item| item.presentation.id == "quote-followup")
            .expect("reassigned row stays visible to its creator");
        assert_eq!(moved.row.owner_id, "manager");
        assert!(!moved.presentation.can_act);
        assert_eq!(moved.presentation.queue, "waiting");
        assert_eq!(moved.presentation.relationships, vec!["requested"]);
        assert_eq!(moved.presentation.responsible_queue, "Person manager");
        assert_eq!(moved.presentation.blocker, None);

        let items = run(&pool, &manager, PackageEnforcementMode::Disabled).await;
        assert_eq!(items.len(), 2);
        let moved = items
            .iter()
            .find(|item| item.presentation.id == "quote-followup")
            .expect("reassigned row is visible to its new owner");
        assert!(moved.presentation.can_act);
        assert_eq!(moved.presentation.queue, "todo");
        assert_eq!(moved.presentation.relationships, vec!["assigned"]);
        assert_eq!(moved.presentation.responsible_queue, "Person manager");
        assert_eq!(moved.presentation.blocker, None);
        let kept = items
            .iter()
            .find(|item| item.presentation.id == "sale-followup")
            .expect("unreassigned row stays visible");
        assert!(!kept.presentation.can_act);
        assert_eq!(kept.presentation.queue, "waiting");
        assert_eq!(kept.presentation.relationships, vec!["team"]);
        assert_eq!(kept.presentation.responsible_queue, "Person owner");
    })
    .await;
}
