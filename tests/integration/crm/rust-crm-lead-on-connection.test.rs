//! CRM lead creation on a caller-owned connection (the Marketing handoff
//! on-connection slice) over real migrated PostgreSQL. Proves the owner
//! validation and account/contact/lead/event inserts run inside the
//! caller's serializable transaction (the owner guard requires it, as
//! `PgUnitOfWork` provides): commit persists all rows, rollback removes
//! them.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_crm_server::public::leads_native::{
    LeadActor, LeadCreateInput, create_lead_on_connection,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, Row};

const NOW: i64 = 1_800_000_000_000;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(value) => value,
        PgTransactionError::Persistence(_) => panic!("unexpected persistence error"),
    }
}

fn actor() -> LeadActor {
    LeadActor {
        user_id: "reviewer".into(),
        company_id: "company".into(),
        can_read: true,
        can_sales: true,
        can_manage: false,
        can_pms: false,
        can_support: false,
        same_person_ids: vec![],
    }
}

fn input() -> LeadCreateInput {
    LeadCreateInput {
        branch_id: "branch".into(),
        title: "Marketing lead · Contact".into(),
        contact_name: "Contact".into(),
        contact_detail: "channel".into(),
        source: "Marketing form form-1; campaign AUTUMN; source web".into(),
        source_evidence: Some("Reviewed candidate candidate-1 from form form-1 version 1".into()),
        source_kind: Some("form".into()),
        source_id: Some("candidate-1".into()),
        campaign_id: Some("campaign-autumn".into()),
        account_id: None,
        contact_id: None,
        brief: "Requested a call".into(),
        due_date: "2026-11-20".into(),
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
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch','company','company',NULL,'active',1),\
         ('department','department','department','Department','branch','company','branch','active',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn create_lead_on_connection_commits_owner_rows_in_caller_tx() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let receipt = create_lead_on_connection(
            &actor(),
            "handoff-key-1",
            &input(),
            Some("department"),
            &mut tx,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(receipt.id, "lead-handoff-key-1");
        assert_eq!(receipt.version, 1);
        let lead = sqlx::query(
            "SELECT company_id,branch_id,department_id,title,owner_id,source FROM crm_leads WHERE id='lead-handoff-key-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            (
                lead.get::<String, _>("company_id"),
                lead.get::<String, _>("branch_id"),
                lead.get::<Option<String>, _>("department_id"),
                lead.get::<String, _>("title"),
                lead.get::<String, _>("owner_id"),
            ),
            (
                "company".into(),
                "branch".into(),
                Some("department".into()),
                "Marketing lead · Contact".into(),
                "reviewer".into(),
            )
        );
        let identities: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM crm_accounts WHERE id='account-handoff-key-1') \
             + (SELECT count(*) FROM crm_contacts WHERE id='contact-handoff-key-1') \
             + (SELECT count(*) FROM crm_case_events WHERE lead_id='lead-handoff-key-1' AND action='create')",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(identities, 3);
        tx.commit().await.unwrap();
        let persisted: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM crm_leads WHERE id='lead-handoff-key-1')")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert!(persisted);
    })
    .await;
}

#[tokio::test]
async fn create_lead_on_connection_rolls_back_with_caller_tx() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        create_lead_on_connection(&actor(), "handoff-key-2", &input(), None, &mut tx, NOW)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        let persisted: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM crm_leads WHERE id='lead-handoff-key-2')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(!persisted);
    })
    .await;
}

#[tokio::test]
async fn create_lead_on_connection_rejects_without_sales_permission() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut denied = actor();
        denied.can_sales = false;
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let error = business(
            create_lead_on_connection(&denied, "handoff-key-3", &input(), None, &mut tx, NOW)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "CRM_LEAD_SALES_REQUIRED");
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM crm_leads WHERE id='lead-handoff-key-3'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(count, 0);
        tx.rollback().await.unwrap();
    })
    .await;
}
