//! Real-Postgres proof of the G15c staff-notification grant matrix
//! (inventory-transit :546,553-556): 103 retained `staff_notifications`
//! rows for one private transit stay hidden under enforced/no-grant,
//! surface under an active then draining Supply grant, and the pinned
//! assignment read fails closed after revocation. The list runs through
//! the production `list_staff_notifications` over the composed
//! `PgInboxTargets` + enforced `InventoryInboxTargets` delegate, mirroring
//! the composition wiring in `platform/composition`.
#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_collaboration_server::public::inbox::{
    InboxTargetPort as _, InventoryInboxTargets, PgInboxTargets,
};
use erpx_collaboration_server::public::staff_notifications::{
    StaffNotificationAuthorityFacts, StaffNotificationPackageMode, StaffNotificationPackageModes,
    StaffNotificationScheduled, StaffNotificationScopeFacts, list_staff_notifications,
    prepare_staff_notification_list, staff_notification_finance_clock, staff_notification_scopes,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;

async fn seed(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
         ('co','company','co','Co',NULL,'co',NULL,'active'), \
         ('br','branch','br','Br','co','co',NULL,'active'), \
         ('br-2','branch','br-2','Br2','co','co',NULL,'active'), \
         ('dep-1','department','dep-1','Dep','br','co','br','active'); \
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','inventory_reader','Inventory reader',false,1,'active') ON CONFLICT DO NOTHING; \
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','inventory_reader',1,'[\"finance.read\",\"inventory.read\",\"commerce.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0) ON CONFLICT DO NOTHING; \
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES \
         ('grant-1','user-1','inventory_reader','[]','co',0,9007199254740991,1,'holding'); \
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
         ('ch-1','co','Chart','THB','maker',0,0); \
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES \
         ('acc-1','ch-1','co','100','Cash','asset',0,0); \
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('wh-1','co','br','W1','Warehouse','active',1), \
         ('wh-2','co','br-2','W2','Remote','active',1); \
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES \
         ('co','ch-1','THB','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1','acc-1'); \
         INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,total_value_minor,created_by,prepared_by,created_at,updated_at,delivery_mode) VALUES \
         ('tfr-1','co','wh-1','wh-2','br','br-2',1,1,'T-1','2026-11-02','Restock',0,'maker','maker',1,1,'transit'); \
         INSERT INTO inventory_transit(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,transfer_id,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,created_at,updated_at) VALUES \
         ('tr-1','co','wh-1','wh-2','br','br-2','tfr-1','2026-11-10','THB','ch-1','acc-1','maker','maker',1,1); \
         INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) \
         SELECT 'sn-'||g,'co','user-1','inventory_transit','tr-1',10+g,'Retained private warehouse transit',1000+g FROM generate_series(1,103) g",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_supply_grant(pool: &DatabasePool) {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES \
         ('co','supply',1,'active',0,NULL,1,'fixture','test:inventory-history',0)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let after = serde_json::json!({
        "companyId": "co",
        "packageId": "supply",
        "packageVersion": 1,
        "state": "active",
        "startsAt": 0,
        "endsAt": None::<i64>,
        "version": 1,
        "reason": "fixture",
        "evidence": "test:inventory-history",
    })
    .to_string();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES \
         ('evt-supply','co','supply','fixture','test',NULL,$1::jsonb,0)",
    )
    .bind(after)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn flip_supply_draining(pool: &DatabasePool) {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query(
        "UPDATE company_package_grants SET state='draining',version=2 WHERE company_id='co' AND package_id='supply'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    let after = serde_json::json!({
        "companyId": "co",
        "packageId": "supply",
        "packageVersion": 1,
        "state": "draining",
        "startsAt": 0,
        "endsAt": None::<i64>,
        "version": 2,
        "reason": "fixture",
        "evidence": "test:inventory-history",
    })
    .to_string();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES \
         ('evt-supply-draining','co','supply','fixture','test',NULL,$1::jsonb,1)",
    )
    .bind(after)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn facts() -> StaffNotificationScopeFacts {
    let enforced = Some(StaffNotificationPackageMode::Enforced);
    StaffNotificationScopeFacts {
        company_id: "co".to_owned(),
        user_id: "user-1".to_owned(),
        assignment_id: "grant-1".to_owned(),
        branch_id: None,
        department_id: None,
        role: "inventory_reader".to_owned(),
        modules: Vec::new(),
        permissions: vec![
            "inventory.read".to_owned(),
            "commerce.read".to_owned(),
            "finance.read".to_owned(),
        ],
        authority: Some(StaffNotificationAuthorityFacts {
            session_id: "session-1".to_owned(),
            revision: 1,
            assignment_version: 1,
        }),
        queued_assignment_version: None,
        role_revision: Some(1),
        identity_version: Some(1),
        selected_at: None,
        emergency_until: None,
        hr_appointment_version: None,
        modes: StaffNotificationPackageModes {
            finance: enforced,
            commerce: enforced,
            projects: enforced,
            legal: enforced,
            assets: enforced,
            talent: enforced,
            manufacturing: enforced,
            people: enforced,
            learning: enforced,
            apps: enforced,
        },
        learning_histories: Some([false; 4]),
        learning_scheduled: StaffNotificationScheduled::True,
        benefits_scheduled: StaffNotificationScheduled::True,
    }
}

async fn list_on(connection: &mut PgConnection) -> Result<Vec<Value>, BusinessError> {
    let facts = facts();
    let actor = facts.actor()?;
    let scopes = staff_notification_scopes(&facts)?;
    let prepared = prepare_staff_notification_list(
        &actor,
        &[],
        staff_notification_finance_clock(),
        &scopes,
    )?;
    let delegate = InventoryInboxTargets::new(None, None)
        .assignment(Some("grant-1"))
        .enforcement_mode(PackageEnforcementMode::Enforced);
    let mut targets = PgInboxTargets::with_delegate(None, None, delegate);
    list_staff_notifications(connection, &mut targets, &actor, &prepared, &[]).await
}

async fn staff_list(
    pool: DatabasePool,
) -> Result<Vec<Value>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool)
        .run_once(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                list_on(connection)
                    .await
                    .map_err(PgTransactionError::Business)
            })
        })
        .await
}

#[tokio::test]
async fn g15c_staff_notifications_transit_grant_matrix() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        assert!(staff_list(pool.clone()).await.unwrap().is_empty());
        seed_supply_grant(&pool).await;
        assert!(!staff_list(pool.clone()).await.unwrap().is_empty());
        flip_supply_draining(&pool).await;
        assert!(!staff_list(pool.clone()).await.unwrap().is_empty());
        sqlx::query("UPDATE assignments SET revoked_at=1 WHERE id='grant-1'")
            .execute(pool.raw())
            .await
            .unwrap();
        match staff_list(pool.clone()).await {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "STAFF_NOTIFICATION_ACTOR_NOT_CURRENT");
            }
            other => panic!("expected a pinned-assignment denial, got {other:?}"),
        }
        let retained: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM staff_notifications WHERE company_id='co' AND message='Retained private warehouse transit'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(retained, 103);
    })
    .await;
}
