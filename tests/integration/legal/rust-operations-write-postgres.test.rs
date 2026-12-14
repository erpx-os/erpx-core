//! Native Legal write-composing operations (`import.commit`,
//! `template.apply`, `request.convert`, `revision.create`) over leased
//! PostgreSQL: sub-command composition, replay, receipts and gate order.
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_legal_server::public::auxiliary::LegalAuxiliaryActor;
use erpx_legal_server::public::operations::{
    OperationsError, execute_operations_write, preview_import,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{AssignmentId, CommandKey, CompanyId, HoldingId, UserId};
use serde_json::{Value, json};
use sqlx::Row as _;

fn actor(user: &str, permissions: &[&str]) -> LegalAuxiliaryActor {
    LegalAuxiliaryActor {
        user_id: UserId::new(user).unwrap(),
        assignment_id: AssignmentId::new(format!("assignment-{user}")).unwrap(),
        holding_id: HoldingId::new("holding-a").unwrap(),
        company_id: CompanyId::new("company-a").unwrap(),
        branch_id: None,
        department_id: None,
        role: "legal_manager".into(),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    }
}

fn manager() -> LegalAuxiliaryActor {
    actor("user-one", &["legal.read", "legal.create", "legal.edit"])
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status) \
         VALUES('company-a','company','acme','Synthetic Company',NULL,'company-a','active'); \
         INSERT INTO legal_settings(company_id,enabled) VALUES('company-a',true); \
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) \
         VALUES('assignment-user-one','user-one','legal_manager','[\"legal\"]','company-a',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'legacy',NULL); \
         INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,state,version,created_at,updated_at) VALUES \
           ('template-1','company-a',NULL,NULL,'template','Supply agreement template','Template body source','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','approved',1,0,0), \
           ('target-1','company-a',NULL,NULL,'contract','Target agreement','Draft target','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','draft',1,0,0), \
           ('request-1','company-a',NULL,NULL,'request','Advice question','Confidential question','confidential','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','draft',2,0,0), \
           ('contract-1','company-a',NULL,NULL,'contract','Supply agreement','Current agreement','internal','TH','Thailand','th','THB','Asia/Bangkok','normal','2027-06-01','user-one','user-one','active',3,0,0), \
           ('matter-1','company-a',NULL,NULL,'matter','Open matter','A matter','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','active',1,0,0); \
         INSERT INTO legal_templates(item_id,data) VALUES('template-1','{\"templateType\":\"MSA\",\"body\":\"Dear {{name}}, welcome aboard.\",\"variables\":\"name\"}'); \
         INSERT INTO legal_contracts(item_id,data) VALUES \
           ('target-1','{\"contractType\":\"MSA\",\"parties\":\"Acme and Beta\"}'), \
           ('contract-1','{\"contractType\":\"MSA\",\"parties\":\"Acme and Beta\",\"value\":1500}'); \
         INSERT INTO legal_requests(item_id,data) VALUES('request-1','{\"requestType\":\"advice\",\"question\":\"Can we sign?\"}'); \
         INSERT INTO legal_matters(item_id,data) VALUES('matter-1','{\"parties\":\"Acme\"}'); \
         INSERT INTO legal_members(item_id,user_id,access) VALUES \
           ('target-1','user-one','edit'),('request-1','user-one','edit'), \
           ('contract-1','user-one','edit'),('matter-1','user-one','edit'),('template-1','user-one','edit');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn business_code(error: OperationsError) -> String {
    match error {
        OperationsError::Business(error) => error.code.to_owned(),
        OperationsError::Persistence(_) => "persistence".to_owned(),
    }
}

async fn scalar(pool: &DatabasePool, sql: &str) -> i64 {
    sqlx::query(sql)
        .fetch_one(pool.raw())
        .await
        .unwrap()
        .try_get::<i64, _>(0)
        .unwrap()
}

async fn execute(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key_value: &str,
    hash: &str,
    body: &Value,
) -> Result<Value, OperationsError> {
    execute_operations_write(pool, actor, "acme", &key(key_value), hash, body, 1000).await
}

#[tokio::test]
async fn template_apply_renders_document_links_and_replays() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = json!({
            "action": "template.apply", "id": "target-1", "expectedVersion": 1,
            "templateId": "template-1", "values": {"name": "Acme"}
        });
        let out = execute(&pool, &manager(), "template-apply-key-1", "hash-t1", &body)
            .await
            .unwrap();
        assert_eq!(out["id"], "target-1");
        assert_eq!(out["version"], 2);
        let rendered: String = sqlx::query_scalar(
            "SELECT body FROM legal_documents WHERE item_id='target-1' ORDER BY version DESC LIMIT 1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(rendered, "Dear Acme, welcome aboard.");
        let doc_name: String = sqlx::query_scalar(
            "SELECT name FROM legal_documents WHERE item_id='target-1' ORDER BY version DESC LIMIT 1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(doc_name, "Supply agreement template");
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_links WHERE source_id='target-1' AND target_id='template-1' AND relation='derived'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.document'",
            )
            .await,
            1
        );

        // Replay: same key and hash returns the retained result, no new version.
        let replay = execute(&pool, &manager(), "template-apply-key-1", "hash-t1", &body)
            .await
            .unwrap();
        assert_eq!(replay, out);
        assert_eq!(
            scalar(&pool, "SELECT count(*) FROM legal_documents WHERE item_id='target-1'").await,
            1
        );

        // Missing variable and missing edit permission write nothing.
        let missing = json!({
            "action": "template.apply", "id": "target-1", "expectedVersion": 2,
            "templateId": "template-1", "values": {}
        });
        let error = execute(&pool, &manager(), "template-apply-key-2", "hash-t2", &missing)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");
        let denied = execute(
            &pool,
            &actor("user-one", &["legal.read"]),
            "template-apply-key-3",
            "hash-t3",
            &body,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(denied), "PERMISSION_REQUIRED");
        assert_eq!(
            scalar(&pool, "SELECT count(*) FROM legal_documents WHERE item_id='target-1'").await,
            1
        );
        assert_eq!(
            scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='target-1'").await,
            2
        );
    })
    .await;
}

#[tokio::test]
async fn import_commit_creates_previewed_rows_and_replays() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let rows = json!([
            {
                "kind": "contract", "title": "Imported agreement", "ownerId": "user-one",
                "data": {"contractType": "MSA", "parties": "Acme and Beta", "value": 1500}
            },
            {
                "kind": "matter", "title": "Imported matter", "ownerId": "user-one",
                "data": {"parties": "Acme"}
            }
        ]);
        let digest = preview_import(&rows).unwrap()["digest"]
            .as_str()
            .unwrap()
            .to_owned();
        let body = json!({"action": "import.commit", "rows": rows, "digest": digest});
        let out = execute(&pool, &manager(), "import-commit-key-1", "hash-i1", &body)
            .await
            .unwrap();
        assert_eq!(out["items"].as_array().unwrap().len(), 2);
        assert_eq!(out["items"][0]["id"], "import-commit-key-1:0");
        assert_eq!(out["items"][1]["id"], "import-commit-key-1:1");
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'import-commit-key-1:%'",
            )
            .await,
            2
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_contracts WHERE item_id='import-commit-key-1:0'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_members WHERE item_id='import-commit-key-1:0' AND user_id='user-one' AND access='edit'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.create'",
            )
            .await,
            2
        );

        let replay = execute(&pool, &manager(), "import-commit-key-1", "hash-i1", &body)
            .await
            .unwrap();
        assert_eq!(replay, out);
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'import-commit-key-1:%'",
            )
            .await,
            2
        );

        let stale = json!({"action": "import.commit", "rows": rows, "digest": "stale-digest"});
        let error = execute(&pool, &manager(), "import-commit-key-2", "hash-i2", &stale)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");
        let denied = execute(
            &pool,
            &actor("user-one", &["legal.read", "legal.edit"]),
            "import-commit-key-3",
            "hash-i3",
            &body,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(denied), "PERMISSION_REQUIRED");
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.create'",
            )
            .await,
            2
        );
    })
    .await;
}

#[tokio::test]
async fn request_convert_creates_matter_and_links_derived() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = json!({
            "action": "request.convert", "id": "request-1", "expectedVersion": 2,
            "item": {
                "kind": "matter", "title": "Converted matter", "ownerId": "user-one",
                "data": {"parties": "Acme"}
            }
        });
        let out = execute(&pool, &manager(), "request-convert-key-1", "hash-c1", &body)
            .await
            .unwrap();
        assert_eq!(out, json!({"id": "request-convert-key-1:create", "version": 1}));
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_links WHERE source_id='request-1' AND target_id='request-convert-key-1:create' AND relation='derived'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='request-1'").await,
            3
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation IN ('legal.create','legal.link')",
            )
            .await,
            2
        );

        let wrong_kind = json!({
            "action": "request.convert", "id": "request-1", "expectedVersion": 3,
            "item": {
                "kind": "license", "title": "A license record", "ownerId": "user-one",
                "data": {"issuer": "Office"}
            }
        });
        let error = execute(&pool, &manager(), "request-convert-key-2", "hash-c2", &wrong_kind)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");

        let stale = json!({
            "action": "request.convert", "id": "request-1", "expectedVersion": 99,
            "item": {
                "kind": "matter", "title": "Converted matter", "ownerId": "user-one",
                "data": {"parties": "Acme"}
            }
        });
        let error = execute(&pool, &manager(), "request-convert-key-3", "hash-c3", &stale)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'request-convert-key-%'",
            )
            .await,
            1
        );
    })
    .await;
}

#[tokio::test]
async fn revision_create_copies_links_amends_and_replays() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = json!({
            "action": "revision.create", "id": "contract-1", "expectedVersion": 3,
            "title": "Revised supply agreement",
            "reason": "The parties amended the renewal terms."
        });
        let out = execute(&pool, &manager(), "revision-create-key-1", "hash-r1", &body)
            .await
            .unwrap();
        assert_eq!(out, json!({"id": "revision-create-key-1:create", "version": 1}));
        let description: String = sqlx::query_scalar(
            "SELECT description FROM legal_items WHERE id='revision-create-key-1:create'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(description, "The parties amended the renewal terms.");
        let due: Option<String> = sqlx::query_scalar(
            "SELECT due_date FROM legal_items WHERE id='revision-create-key-1:create'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(due, None);
        let copied: Value = sqlx::query_scalar(
            "SELECT data FROM legal_contracts WHERE item_id='revision-create-key-1:create'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            copied,
            json!({"contractType": "MSA", "parties": "Acme and Beta", "value": 1500})
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_links WHERE source_id='contract-1' AND target_id='revision-create-key-1:create' AND relation='amends'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await,
            4
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.revision' AND record_id='contract-1'",
            )
            .await,
            1
        );

        let replay = execute(&pool, &manager(), "revision-create-key-1", "hash-r1", &body)
            .await
            .unwrap();
        assert_eq!(replay, out);
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE description='The parties amended the renewal terms.'",
            )
            .await,
            1
        );

        let matter_body = json!({
            "action": "revision.create", "id": "matter-1", "expectedVersion": 1,
            "title": "Revised matter title", "reason": "A reason for this revision."
        });
        let error = execute(&pool, &manager(), "revision-create-key-2", "hash-r2", &matter_body)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");

        let stale = json!({
            "action": "revision.create", "id": "contract-1", "expectedVersion": 99,
            "title": "Revised supply agreement",
            "reason": "The parties amended the renewal terms."
        });
        let error = execute(&pool, &manager(), "revision-create-key-3", "hash-r3", &stale)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_VERSION_CONFLICT");
    })
    .await;
}
