//! F0 regression: `management_command(preview=true)` must be pure.
//!
//! A preview runs the real apply + reconcile inside a savepoint and
//! rolls back before returning {id, previewToken, impact}, so stored
//! values, history and receipts are byte-unchanged, the stamp stays
//! valid for the follow-up apply, and repeated previews yield the
//! same token. Fails at pre-F0 HEAD (preview commits via the caller
//! unit); passes with the savepoint wrap in user_management_postgres.
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_identity_access_server::public::user_management::{
    UserManagementActor, apply_management_review, management_command,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::Row;

const NOW: i64 = 1_800_000_000_000;

fn actor() -> UserManagementActor {
    UserManagementActor {
        user_id: "owner".into(),
        session_id: "session-owner".into(),
        holding_id: "h001".into(),
        company_id: "company".into(),
        assignment_id: "assignment-owner".into(),
        scope_kind: "holding".into(),
        scope_node_id: None,
        role: "it_admin".into(),
        permissions: vec!["people.custom_attributes.write".into()],
        grantable_permissions: Vec::new(),
        platform: false,
        expires_at: 1_900_000_000_000,
    }
}

fn review_actor(permissions: Vec<String>) -> UserManagementActor {
    UserManagementActor {
        permissions,
        ..actor()
    }
}

fn change() -> Value {
    json!({
        "operation": "values",
        "input": {
            "target": "person",
            "objectId": "person-target",
            "expectedVersion": 1,
            "values": {"note": "after"},
            "reason": "F0 preview purity probe",
        },
    })
}

fn unwrap_unit<T>(result: Result<T, PgTransactionError<BusinessError>>, what: &str) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{what} failed: {error:?}"),
    }
}

async fn run_preview(pool: &DatabasePool, raw: Value) -> Value {
    let actor = actor();
    unwrap_unit(
        PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    management_command(connection, &actor, raw, "", true, None, NOW).await
                })
            })
            .await,
        "preview",
    )
}

async fn run_apply(pool: &DatabasePool, raw: Value, key: &str, token: &str) -> Value {
    let actor = actor();
    let key = key.to_owned();
    let token = token.to_owned();
    unwrap_unit(
        PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    management_command(
                        connection,
                        &actor,
                        raw,
                        &key,
                        false,
                        Some(token.as_str()),
                        NOW,
                    )
                    .await
                })
            })
            .await,
        "apply",
    )
}

async fn values_row(pool: &DatabasePool) -> (i32, Value) {
    let row = sqlx::query(
        "SELECT version,definition FROM um_values WHERE company_id='company' \
         AND target='person' AND object_id='person-target'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    (row.get("version"), row.get("definition"))
}

async fn count(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool.raw()).await.unwrap()
}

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
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active');\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','custom_um','Synthetic UM authority',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_um',1,'[\"people.custom_attributes.write\",\"iam.read\"]','[]','[\"holding\"]','fixture',0);\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
         VALUES('person-owner','owner','company','Owner','TH','active',1,'fixture',0,0),\
               ('person-target','target-user','company','Target Person','TH','active',1,'fixture',0,0);\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) \
         VALUES('company','owner','local:owner','person-owner','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
         VALUES('assignment-owner','owner','custom_um','[\"people\"]','company',0,9999999999999,1,'holding');\
         INSERT INTO um_attributes(company_id,id,version,definition) \
         VALUES('company','note',1,'{\"label\":\"Note\",\"type\":\"text\",\"required\":false,\"target\":\"person\",\"options\":[],\"readRoles\":[\"it_admin\"],\"writeRoles\":[\"it_admin\"]}');\
         INSERT INTO um_values(company_id,target,object_id,version,definition) \
         VALUES('company','person','person-target',1,'{\"note\":\"before\"}');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_review_candidate(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_grant','Synthetic Grant authority',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_grant',1,'[]','[]','[\"holding\"]','fixture',0);INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES('company','target-user','local:target-user','person-target','active','local',1);INSERT INTO um_policies(company_id,id,version,definition) VALUES('company','policy-review',1,'{\"archived\":false,\"name\":\"Review policy\",\"grants\":[{\"roleId\":\"custom_grant\",\"expectedRoleRevision\":1,\"scopeKind\":\"holding\",\"scopeNodeId\":null,\"validUntil\":1900000000000}]}');INSERT INTO um_attachments(company_id,id,version,definition,author_id,parent_id) VALUES('company','attachment-review',1,'{\"archived\":false,\"policyId\":\"policy-review\",\"target\":\"person\",\"targetId\":\"company\",\"exclusions\":[]}','owner','assignment-owner');INSERT INTO um_candidates(id,company_id,person_id,user_id,attachment_id,attachment_version,policy_version,grant_index,definition,status,created_at) VALUES('candidate-review','company','person-target','target-user','attachment-review',1,1,0,'{\"userId\":\"target-user\",\"roleId\":\"custom_grant\",\"expectedRoleRevision\":1,\"scopeKind\":\"holding\",\"scopeNodeId\":null,\"validUntil\":1900000000000,\"reason\":\"Policy: Review policy\"}','pending',1800000000000);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_apply_review(
    pool: &DatabasePool,
    permissions: Vec<String>,
) -> Result<Value, PgTransactionError<BusinessError>> {
    let actor = review_actor(permissions);
    PgUnitOfWork::new(pool.clone())
        .run_once(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                apply_management_review(
                    connection,
                    &actor,
                    json!({"candidateId": "candidate-review", "parentId": "assignment-owner"}),
                    NOW,
                )
                .await
            })
        })
        .await
}

async fn candidate_status(pool: &DatabasePool) -> String {
    sqlx::query_scalar("SELECT status FROM um_candidates WHERE id='candidate-review'")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

const POLICY_ASSIGNMENT_SQL: &str = "SELECT count(*) FROM assignments WHERE company_id='company' AND source='policy' AND source_id='candidate-review' AND user_id='target-user' AND role='custom_grant'";

const HISTORY_SQL: &str =
    "SELECT count(*) FROM um_history WHERE company_id='company' AND entity='values:person' AND object_id='person-target'";
const RECEIPT_SQL: &str = "SELECT count(*) FROM iam_receipts WHERE company_id='company'";

#[tokio::test]
async fn preview_leaves_values_unchanged_and_apply_stamp_still_valid() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        assert_eq!(values_row(&pool).await, (1, json!({"note": "before"})));
        assert_eq!(count(&pool, HISTORY_SQL).await, 0);
        assert_eq!(count(&pool, RECEIPT_SQL).await, 0);

        let preview = run_preview(&pool, change()).await;
        let token = preview["previewToken"].as_str().unwrap().to_owned();
        assert!(preview["impact"].is_object());

        // Purity: committed preview unit changed nothing.
        assert_eq!(values_row(&pool).await, (1, json!({"note": "before"})));
        assert_eq!(count(&pool, HISTORY_SQL).await, 0);
        assert_eq!(count(&pool, RECEIPT_SQL).await, 0);

        // Stamp is stable across previews (snapshot unchanged).
        let preview2 = run_preview(&pool, change()).await;
        assert_eq!(preview2["previewToken"].as_str().unwrap(), token);

        // The pre-apply stamp still fences the real apply.
        let applied = run_apply(&pool, change(), "f0-preview-purity-1", &token).await;
        assert_eq!(values_row(&pool).await, (2, json!({"note": "after"})));
        assert_eq!(count(&pool, HISTORY_SQL).await, 1);
        assert_eq!(count(&pool, RECEIPT_SQL).await, 1);

        // Same-key replay returns the recorded result, no re-apply.
        let replay = run_apply(&pool, change(), "f0-preview-purity-1", &token).await;
        assert_eq!(replay, applied);
        assert_eq!(values_row(&pool).await, (2, json!({"note": "after"})));
        assert_eq!(count(&pool, HISTORY_SQL).await, 1);
        assert_eq!(count(&pool, RECEIPT_SQL).await, 1);
    })
    .await;
}

#[tokio::test]
async fn user_management_apply_review_denies_people_manage_without_iam_review() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        seed_review_candidate(&pool).await;
        assert_eq!(candidate_status(&pool).await, "pending");
        assert_eq!(count(&pool, POLICY_ASSIGNMENT_SQL).await, 0);
        let denied = run_apply_review(&pool, vec!["people.manage".into()]).await;
        match denied {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "PERMISSION_REQUIRED");
                assert_eq!(error.kind, FailureKind::Forbidden);
            }
            other => panic!("people.manage-only apply must be denied: {other:?}"),
        }
        assert_eq!(candidate_status(&pool).await, "pending");
        assert_eq!(count(&pool, POLICY_ASSIGNMENT_SQL).await, 0);
    })
    .await;
}

#[tokio::test]
async fn user_management_apply_review_allows_iam_review_and_activates_candidate() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        seed_review_candidate(&pool).await;
        let applied = unwrap_unit(
            run_apply_review(
                &pool,
                vec!["people.manage".into(), "iam.review".into()],
            )
            .await,
            "apply review",
        );
        assert_eq!(applied["id"], json!("candidate-review"));
        let assignment_id = applied["assignmentId"].as_str().unwrap().to_owned();
        assert!(!assignment_id.is_empty());
        assert_eq!(candidate_status(&pool).await, "active");
        assert_eq!(count(&pool, POLICY_ASSIGNMENT_SQL).await, 1);
        let stored: Option<String> =
            sqlx::query_scalar("SELECT assignment_id FROM um_candidates WHERE id='candidate-review'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(stored.as_deref(), Some(assignment_id.as_str()));
    })
    .await;
}
