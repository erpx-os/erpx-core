//! Files-owned Projects attachment port against PostgreSQL attachment sets and
//! the Projects version step.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_files_server::public::project_attachment::{
    bind_project_attachment_with_current_facts, project_attachment_bound_manifest,
    project_attachment_link_ids, project_attachment_set_facts, validate_project_attachment_binding,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use erpx_projects_server::public::project_attachment::{
    ProjectAttachmentActor, ProjectAttachmentBindingCommand, ProjectAttachmentGrant,
    ProjectAttachmentPurpose, ProjectAttachmentTargetFacts, ProjectAttachmentTargetType,
    advance_project_attachment_target_with_connection, witness,
};
use sqlx::PgConnection;

const NOW: i64 = 1_800_000_000_000;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => {
            BusinessError::invalid("TEST_PERSISTENCE_ERROR", "Unexpected persistence error.")
        }
    }
}

fn company() -> CompanyId {
    CompanyId::new("company").unwrap()
}

fn actor() -> ProjectAttachmentActor {
    ProjectAttachmentActor {
        user_id: "owner".into(),
        company_id: company(),
        branch_id: None,
        department_id: None,
        permissions: vec!["records.write".into(), "records.read".into()],
        modules: vec!["projects".into()],
        expires_at: 4_102_444_800_000,
        active_staff: true,
        wbs_purchased: true,
    }
}

fn facts() -> ProjectAttachmentTargetFacts {
    ProjectAttachmentTargetFacts {
        company_id: "company".into(),
        target_id: "project-1".into(),
        owner_user_id: "owner".into(),
        lifecycle_status: "active".into(),
        version: 3,
        is_owner: true,
        is_member: true,
    }
}

fn command(version: i64, link: &str) -> ProjectAttachmentBindingCommand {
    ProjectAttachmentBindingCommand {
        target_type: "project".into(),
        target_id: "project-1".into(),
        expected_version: version,
        purpose: "new-work".into(),
        link_ids: vec![link.into()],
        caption: Some("Site evidence".into()),
    }
}

fn grant(version: i64) -> ProjectAttachmentGrant {
    ProjectAttachmentGrant {
        company_id: company(),
        branch_id: None,
        department_id: None,
        target_type: ProjectAttachmentTargetType::Project,
        target_id: "project-1".into(),
        expected_version: version,
        actor_id: "owner".into(),
        capability: "projects.wbs",
        purpose: ProjectAttachmentPurpose::NewWork,
        witness: witness(&facts()),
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
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
         VALUES('company','company','company','Company',NULL,'company',NULL,'active',1);\
         INSERT INTO staff_projects(id,company_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) \
         VALUES('project-1','company','Project','Project','owner',3,0,0,'active');\
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) \
         VALUES('upload-1','project','project-1','project_document','plan.pdf','application/pdf',10,'staging-1','ready','owner',4102444800000,0,0),\
         ('upload-2','project','project-1','project_document','pending.pdf','application/pdf',10,'staging-2','ready','owner',4102444800000,0,0);\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) \
         VALUES('attachment-1','upload-1','project','project-1','project_document','original-1',1,'plan.pdf','application/pdf',10,repeat('a',64),'owner',0,'company','application/pdf','available',1,1),\
         ('attachment-2','upload-2','project','project-1','project_document','original-2',1,'pending.pdf','application/pdf',10,repeat('b',64),'owner',0,'company','application/pdf','quarantined',NULL,NULL);\
         INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
         VALUES('set-1','company',NULL,NULL,'project','project-1','record',NULL,'project_document',3,1,'internal','[]',0,50,'draft','owner',0,0),\
         ('set-pending','company',NULL,NULL,'project','project-1','record',NULL,'project_document',3,1,'internal','[]',0,50,'draft','pending-fixture',0,0);\
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) \
         VALUES('link-1','set-1','attachment-1','draft','owner',0,4102444800000),\
         ('link-pending','set-pending','attachment-2','draft','owner',0,4102444800000);",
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

async fn assert_unchanged(connection: &mut PgConnection, set_id: &str, link_id: &str) {
    let state: (i64, String, String, Option<String>, i64) = sqlx::query_as(
        "SELECT p.version,s.state,l.state,l.binding_id,\
         (SELECT count(*) FROM attachment_events e WHERE e.set_id=$1) \
         FROM staff_projects p JOIN attachment_sets s ON s.id=$1 \
         JOIN attachment_links l ON l.set_id=s.id AND l.id=$2 WHERE p.id='project-1'",
    )
    .bind(set_id)
    .bind(link_id)
    .fetch_one(&mut *connection)
    .await
    .unwrap();
    assert_eq!(state, (3, "draft".into(), "draft".into(), None, 0));
}

#[tokio::test]
async fn reads_scoped_set_facts_and_current_draft_links_without_bytes() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let facts = project_attachment_set_facts(&mut tx, "company", "set-1")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(facts.set_id, "set-1");
        assert_eq!(facts.company_id, "company");
        assert_eq!(facts.target_type, "project");
        assert_eq!(facts.target_id, "project-1");
        assert_eq!(facts.component_kind, "record");
        assert_eq!(facts.purpose_key, "project_document");
        assert_eq!(facts.expected_target_version, 3);
        assert_eq!(facts.state, "draft");
        assert!(
            project_attachment_set_facts(&mut tx, "other-company", "set-1")
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            project_attachment_link_ids(&mut tx, "company", "set-1")
                .await
                .unwrap(),
            ["link-1"]
        );
        assert!(
            project_attachment_link_ids(&mut tx, "other-company", "set-1")
                .await
                .unwrap()
                .is_empty()
        );
        let receipt = bind_project_attachment_with_current_facts(
            &mut tx,
            &actor(),
            &command(3, "link-1"),
            TimestampMillis::new(NOW),
        )
        .await
        .unwrap();
        assert_eq!(receipt.target_version, 4);
        assert!(
            project_attachment_link_ids(&mut tx, "company", "set-1")
                .await
                .unwrap()
                .is_empty()
        );
        let manifest = project_attachment_bound_manifest(&mut tx, "company", "set-1", "project-1")
            .await
            .unwrap();
        assert_eq!(manifest.len(), 1);
        assert_eq!(manifest[0].link_id, "link-1");
        assert_eq!(manifest[0].source_id, "attachment-1");
        assert_eq!(manifest[0].media_type, "application/pdf");
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn binds_current_owner_links_and_advances_the_project_version() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let receipt = bind_project_attachment_with_current_facts(
            &mut tx,
            &actor(),
            &command(3, "link-1"),
            TimestampMillis::new(NOW),
        )
        .await
        .unwrap();
        assert_eq!(receipt.set_id, "set-1");
        assert_eq!(receipt.link_ids, ["link-1"]);
        assert_eq!(receipt.target_version, 4);
        let version: i64 =
            sqlx::query_scalar("SELECT version FROM staff_projects WHERE id='project-1'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(version, 4);
        let state: (String, String, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT s.state,l.state,l.binding_type,l.binding_id FROM attachment_sets s \
             JOIN attachment_links l ON l.set_id=s.id WHERE s.id='set-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            state,
            (
                "bound".into(),
                "bound".into(),
                Some("record_document".into()),
                Some("project-1".into())
            )
        );
        tx.rollback().await.unwrap();
        let after: (i64, String) = sqlx::query_as(
            "SELECT p.version,s.state FROM staff_projects p CROSS JOIN attachment_sets s \
             WHERE p.id='project-1' AND s.id='set-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(after, (3, "draft".into()));
    })
    .await;
}

#[tokio::test]
async fn quarantined_project_files_fail_closed() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let error = business(
            bind_project_attachment_with_current_facts(
                &mut tx,
                &actor(),
                &command(3, "link-pending"),
                TimestampMillis::new(NOW),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "PROJECT_ATTACHMENT_CHANGED");
        assert_unchanged(&mut tx, "set-pending", "link-pending").await;
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn unsupported_targets_and_stale_version_steps_fail_closed() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut unsupported = command(3, "link-1");
        unsupported.target_type = "commerce_order".into();
        let error = validate_project_attachment_binding(&grant(3), &unsupported).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_TARGET_UNSUPPORTED");

        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let error = business(
            advance_project_attachment_target_with_connection(&mut tx, &grant(2), NOW)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "PROJECT_ATTACHMENT_CHANGED");
        assert_unchanged(&mut tx, "set-1", "link-1").await;
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn cross_company_ids_and_stale_proof_leave_writes_unchanged() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let mut foreign_actor = actor();
        foreign_actor.company_id = CompanyId::new("other-company").unwrap();
        let error = business(
            bind_project_attachment_with_current_facts(
                &mut tx,
                &foreign_actor,
                &command(3, "link-1"),
                TimestampMillis::new(NOW),
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_unchanged(&mut tx, "set-1", "link-1").await;
        tx.rollback().await.unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        serial(&mut tx).await;
        let mut stale = grant(3);
        stale.witness = witness(&ProjectAttachmentTargetFacts {
            version: 2,
            ..facts()
        });
        let error = business(
            advance_project_attachment_target_with_connection(&mut tx, &stale, NOW)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "PROJECT_ATTACHMENT_CHANGED");
        assert_unchanged(&mut tx, "set-1", "link-1").await;
        let mut foreign = grant(3);
        foreign.company_id = CompanyId::new("other-company").unwrap();
        foreign.witness = witness(&ProjectAttachmentTargetFacts {
            company_id: "other-company".into(),
            ..facts()
        });
        let error = business(
            advance_project_attachment_target_with_connection(&mut tx, &foreign, NOW)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "PROJECT_ATTACHMENT_CHANGED");
        assert_unchanged(&mut tx, "set-1", "link-1").await;
        tx.rollback().await.unwrap();
    })
    .await;
}
