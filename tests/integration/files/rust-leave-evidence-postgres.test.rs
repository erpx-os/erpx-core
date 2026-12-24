//! Files-owned leave evidence binder (OC372 §7.2): draft leave sets freeze
//! inside the caller's serializable unit with bound witness rows and
//! TS-hash `set.bound` events; non-draft, short-count, foreign-company,
//! oversized-selection and newer-version sets fail closed.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_files_server::public::leave_evidence::{bind_leave_evidence, LeaveEvidenceBindingInput};
use erpx_platform_runtime_server::public::postgres::{
    load_migrations, migrate_database, DatabasePool, MigrationTrack, PgTransactionError,
};
use erpx_platform_shared_server::public::BusinessError;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;

const NOW: i64 = 1_800_000_000_000;

fn input(sets: &[&str]) -> LeaveEvidenceBindingInput {
    LeaveEvidenceBindingInput {
        company_id: "company".into(),
        actor_id: "approver-1".into(),
        target_id: "leave-1".into(),
        expected_version: 2,
        command_id: "leave-command-1".into(),
        binding_id: "approval-1".into(),
        attachment_set_ids: sets.iter().map(|value| (*value).to_string()).collect(),
        now: NOW,
    }
}

fn event_id(command: &str, set: &str) -> String {
    let hash = hex::encode(Sha256::digest(format!("{command}\0{set}").as_bytes()));
    format!("attachment-bind-{}", &hash[..32])
}

fn code(error: &PgTransactionError<BusinessError>) -> String {
    match error {
        PgTransactionError::Business(error) => error.code.to_string(),
        PgTransactionError::Persistence(error) => error.code.to_string(),
    }
}

async fn setup(pool: &DatabasePool) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision)
         VALUES('company','company','company','Company',NULL,'company',NULL,'active',1);
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
         VALUES('upload-1','holding','company','leave_evidence','proof.png','image/png',10,'staging-1','ready','fixture',4102444800000,0,0),
         ('upload-2','holding','company','leave_evidence','proof-2.png','image/png',10,'staging-2','ready','fixture',4102444800000,0,0),
         ('upload-3','holding','company','leave_evidence','proof-3.png','image/png',10,'staging-3','ready','fixture',4102444800000,0,0);
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at)
         VALUES('att-1','upload-1','holding','company','leave_evidence','original-1',1,'proof.png','image/png',10,repeat('a',64),'fixture',0,'company','image/png','available',1,1),
         ('att-2','upload-2','holding','company','leave_evidence','original-2',1,'proof-2.png','image/png',10,repeat('b',64),'fixture',0,'company','image/png','available',1,1),
         ('att-3','upload-3','holding','company','leave_evidence','original-3',1,'proof-3.png','image/png',10,repeat('c',64),'fixture',0,'company','image/png','quarantined',NULL,NULL);
         INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at)
         VALUES('set-1','company',NULL,NULL,'leave_request','leave-1','record','leave-evidence:medical_certificate','medical_certificate',2,1,'internal','[]',1,10,'draft','fixture',0,0),
         ('set-2','company',NULL,NULL,'leave_request','leave-1','action','leave-evidence:leave_supporting_photo','leave_supporting_photo',2,1,'internal','[]',1,10,'draft','fixture',0,0);
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
         VALUES('link-1','set-1','att-1','draft','fixture',0,4102444800000),
         ('link-2','set-2','att-2','draft','fixture',0,4102444800000);"#,
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn serial(connection: &mut PgConnection) {
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(connection)
        .await
        .unwrap();
}

async fn mutate(pool: &DatabasePool, sql: &'static str) {
    sqlx::raw_sql(sql).execute(pool.raw()).await.unwrap();
}

/// Bind in a fresh serializable unit; commit on success, roll back on error.
async fn bind(
    pool: &DatabasePool,
    request: &LeaveEvidenceBindingInput,
) -> Result<(), PgTransactionError<BusinessError>> {
    let mut tx = pool.raw().begin().await.unwrap();
    serial(&mut tx).await;
    match bind_leave_evidence(&mut tx, request).await {
        Ok(()) => {
            tx.commit().await.unwrap();
            Ok(())
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn set_state(pool: &DatabasePool, set: &str) -> String {
    sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id=$1")
        .bind(set)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn binds_draft_sets_with_bound_witness_and_ts_hash_events() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        bind_leave_evidence(&mut tx, &input(&["set-1", "set-2"]))
            .await
            .unwrap();
        let set_rows: Vec<(String, Option<String>, Option<i64>)> = sqlx::query_as(
            "SELECT state,bound_command_id,bound_at FROM attachment_sets ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            set_rows,
            [
                ("bound".into(), Some("leave-command-1".into()), Some(NOW)),
                ("bound".into(), Some("leave-command-1".into()), Some(NOW)),
            ]
        );
        let link_rows: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT state,attachment_id,binding_type,binding_id FROM attachment_links ORDER BY id",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            link_rows,
            [
                (
                    "bound".into(),
                    "att-1".into(),
                    Some("leave_approval".into()),
                    Some("approval-1".into())
                ),
                (
                    "bound".into(),
                    "att-2".into(),
                    Some("leave_approval".into()),
                    Some("approval-1".into())
                ),
            ]
        );
        let events: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT set_id,id,details_json FROM attachment_events WHERE action='set.bound' ORDER BY set_id",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].1, event_id("leave-command-1", "set-1"));
        assert_eq!(events[1].1, event_id("leave-command-1", "set-2"));
        for (set, expected_len) in [("set-1", 1usize), ("set-2", 2usize)] {
            let details: serde_json::Value = events
                .iter()
                .find(|(set_id, _, _)| set_id == set)
                .map(|(_, _, json)| serde_json::from_str(json).unwrap())
                .unwrap();
            assert_eq!(details["bindingType"], "leave_approval");
            assert_eq!(details["bindingId"], "approval-1");
            let manifest = details["manifest"].as_array().unwrap();
            assert_eq!(manifest.len(), expected_len, "cumulative manifest for {set}");
        }
        let first: serde_json::Value = serde_json::from_str(&events[0].2).unwrap();
        let item = &first["manifest"][0];
        assert_eq!(item["linkId"], "link-1");
        assert_eq!(item["sourceId"], "att-1");
        assert_eq!(item["purposeKey"], "medical_certificate");
        assert_eq!(item["checksumSha256"], "a".repeat(64));
        assert_eq!(item["mediaType"], "image/png");
        assert_eq!(item["bytes"], 10);
        tx.commit().await.unwrap();
        assert_eq!(set_state(&pool, "set-1").await, "bound");
        assert_eq!(set_state(&pool, "set-2").await, "bound");
    })
    .await;
}

#[tokio::test]
async fn refuses_non_draft_set_and_non_draft_link() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        bind(&pool, &input(&["set-1"])).await.unwrap();
        let error = bind(&pool, &input(&["set-1"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_LOCKED");
        mutate(
            &pool,
            "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id) \
             VALUES('link-bound','set-2','att-1','bound','fixture',1,4102444800000,1,'leave_approval','prior')",
        )
        .await;
        let error = bind(&pool, &input(&["set-2"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_LOCKED");
        assert_eq!(set_state(&pool, "set-2").await, "draft");
    })
    .await;
}

#[tokio::test]
async fn refuses_missing_required_count() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        mutate(
            &pool,
            "UPDATE attachment_sets SET required_count=2 WHERE id='set-1'",
        )
        .await;
        let error = bind(&pool, &input(&["set-1"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_REQUIRED");
        assert_eq!(set_state(&pool, "set-1").await, "draft");
    })
    .await;
}

#[tokio::test]
async fn refuses_foreign_company_and_unknown_set() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut foreign = input(&["set-1"]);
        foreign.company_id = "foreign".into();
        let error = bind(&pool, &foreign).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_NOT_FOUND");
        let error = bind(&pool, &input(&["set-missing"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_NOT_FOUND");
        assert_eq!(set_state(&pool, "set-1").await, "draft");
    })
    .await;
}

#[tokio::test]
async fn tenant_mismatch_cannot_reuse_bound_leave_evidence_receipt() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        bind(&pool, &input(&["set-1"])).await.unwrap();
        let mut foreign = input(&["set-1"]);
        foreign.company_id = "foreign".into();
        let error = bind(&pool, &foreign).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_NOT_FOUND");
        assert_eq!(set_state(&pool, "set-1").await, "bound");
        let command: String = sqlx::query_scalar(
            "SELECT bound_command_id FROM attachment_sets WHERE id='set-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(command, "leave-command-1");
        let foreign_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_events \
             WHERE action='set.bound' AND company_id='foreign'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(foreign_events, 0);
    })
    .await;
}

#[tokio::test]
async fn refuses_more_than_twenty_sets_and_empty_selection() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let twenty_one: Vec<String> = (0..21).map(|n| format!("s{n}")).collect();
        let mut request = input(&[]);
        request.attachment_set_ids = twenty_one;
        let error = bind(&pool, &request).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SETS_REQUIRED");
        let error = bind(&pool, &input(&[])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SETS_REQUIRED");
        // Twenty ids pass the selection bound and fail later on missing rows.
        let twenty: Vec<String> = (0..20).map(|n| format!("s{n}")).collect();
        let mut request = input(&[]);
        request.attachment_set_ids = twenty;
        let error = bind(&pool, &request).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_NOT_FOUND");
    })
    .await;
}

#[tokio::test]
async fn refuses_newer_version_set_but_binds_older_version() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        mutate(
            &pool,
            "UPDATE attachment_sets SET expected_target_version=3 WHERE id='set-1'",
        )
        .await;
        let error = bind(&pool, &input(&["set-1"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_STALE");
        assert_eq!(set_state(&pool, "set-1").await, "draft");
        mutate(
            &pool,
            "UPDATE attachment_sets SET expected_target_version=1 WHERE id='set-1'",
        )
        .await;
        bind(&pool, &input(&["set-1"])).await.unwrap();
        assert_eq!(set_state(&pool, "set-1").await, "bound");
    })
    .await;
}

#[tokio::test]
async fn refuses_wrong_context_target_empty_and_unscanned() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        mutate(
            &pool,
            "UPDATE attachment_sets SET component_ref='leave-evidence:other' WHERE id='set-1'",
        )
        .await;
        let error = bind(&pool, &input(&["set-1"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_BINDING_CONTEXT");
        mutate(
            &pool,
            "UPDATE attachment_sets SET component_ref='leave-evidence:medical_certificate',target_id='leave-other' WHERE id='set-1'",
        )
        .await;
        let error = bind(&pool, &input(&["set-1"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_TARGET");
        mutate(
            &pool,
            "UPDATE attachment_sets SET target_id='leave-1' WHERE id='set-1'; \
             INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
             VALUES('set-empty','company','leave_request','leave-1','record','leave-evidence:medical_certificate','medical_certificate',2,1,'internal','[]',0,10,'draft','fixture-empty',0,0),\
             ('set-scan','company','leave_request','leave-1','record','leave-evidence:medical_certificate','medical_certificate',2,1,'internal','[]',1,10,'draft','fixture-scan',0,0); \
             INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) \
             VALUES('link-scan','set-scan','att-3','draft','fixture',0,4102444800000);",
        )
        .await;
        let error = bind(&pool, &input(&["set-empty"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SET_EMPTY");
        let error = bind(&pool, &input(&["set-scan"])).await.err().unwrap();
        assert_eq!(code(&error), "ATTACHMENT_SCAN_PENDING");
        assert_eq!(set_state(&pool, "set-1").await, "draft");
    })
    .await;
}

#[tokio::test]
async fn requires_transaction_and_serializable_isolation() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let error = bind_leave_evidence(&mut connection, &input(&["set-1"]))
            .await
            .err()
            .unwrap();
        match error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "FILES_TRANSACTION_REQUIRED")
            }
            other => panic!("expected FILES_TRANSACTION_REQUIRED, got {other:?}"),
        }
        drop(connection);
        let mut tx = pool.raw().begin().await.unwrap();
        let error = bind_leave_evidence(&mut tx, &input(&["set-1"]))
            .await
            .err()
            .unwrap();
        match error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "FILES_SERIALIZABLE_REQUIRED")
            }
            other => panic!("expected FILES_SERIALIZABLE_REQUIRED, got {other:?}"),
        }
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn bundle_lock_blocks_second_binder_until_first_unit_releases() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let mut first = pool.raw().begin().await.unwrap();
        serial(&mut first).await;
        bind_leave_evidence(&mut first, &input(&["set-1"]))
            .await
            .unwrap();
        let pool2 = pool.clone();
        let waiter = tokio::spawn(async move {
            let mut tx = pool2.raw().begin().await.unwrap();
            serial(&mut tx).await;
            match bind_leave_evidence(&mut tx, &input(&["set-2"])).await {
                Ok(()) => {
                    tx.commit().await.unwrap();
                    "bound".to_string()
                }
                Err(error) => {
                    tx.rollback().await.unwrap();
                    code(&error)
                }
            }
        });
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        assert!(
            !waiter.is_finished(),
            "second binder must wait on the Files bundle lock"
        );
        first.rollback().await.unwrap();
        let outcome = tokio::time::timeout(std::time::Duration::from_secs(15), waiter)
            .await
            .expect("second binder must finish after the first unit releases")
            .unwrap();
        assert_eq!(outcome, "bound");
        assert_eq!(set_state(&pool, "set-1").await, "draft");
        assert_eq!(set_state(&pool, "set-2").await, "bound");
    })
    .await;
}
