#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;
use erpx_identity_access_server::public::directory_operation::{
    DirectoryOperationActor, directory_automation_data,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgUnitOfWork, TransactionOptions, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use std::path::Path;

async fn seed(pool: &DatabasePool, now: i64) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Acme',NULL,'company',NULL,'active'),('branch','branch','north','North','company','company','branch','active'),('department','department','engineering','Engineering','branch','company','branch','active'); INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_rust_context','Finance preparer',true,1,'active'); INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_rust_context',1,'[\"iam.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),('*','custom_rust_context',2,'[\"iam.read\"]','[]','[\"department\"]','fixture',0); INSERT INTO iam_connections(id,company_id,name,provider,config,status,version,created_by,created_at) VALUES('conn-1','company','Directory','active_directory','{}'::jsonb,'active',1,'fixture',0); INSERT INTO people_directory_state(connection_id,company_id,tested_version,write_enabled,definition,observed_at) VALUES('conn-1','company',1,false,'{}'::jsonb,0); INSERT INTO people_directory_operations(id,company_id,connection_id,connection_version,state_version,status,definition,evidence,created_by,assignment_id,created_at,updated_at,approval_mode,steps) VALUES('op-1','company','conn-1',1,1,'queued','{}'::jsonb,'{}'::jsonb,'fixture','grant',1,1,'direct','[]'::jsonb); INSERT INTO hr_people(id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-1','company','Test Person','TH','fixture',0,0); INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('eng-1','person-1','company','employee','salaried','2026-01-01','Engineer','THB','fixture',0,0); INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,definition,created_by,updated_at) VALUES('case-1','company','person-1','eng-1','onboarding','completed',1,100,'{}'::jsonb,'fixture',100);").execute(pool.raw()).await.unwrap();
    sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES('grant','user','custom_rust_context','[\"identity_access\"]','company','branch',$1,$2,3,'holding',NULL)")
        .bind(now - 1000)
        .bind(now + 3600000)
        .execute(pool.raw())
        .await
        .unwrap();
}

#[tokio::test]
async fn directory_automation_read_returns_seeded_rows() {
    fixture::with_database(2, |pool| async move {
        let now: i64 = sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        seed(&pool, now).await;
        let actor = DirectoryOperationActor {
            user_id: "user".to_owned(),
            session_id: "session".to_owned(),
            holding_id: "h001".to_owned(),
            company_id: "company".to_owned(),
            assignment_id: "grant".to_owned(),
            scope_kind: "holding".to_owned(),
            scope_node_id: None,
            role: "custom_rust_context".to_owned(),
            permissions: vec!["iam.read".to_owned()],
            grantable_permissions: vec![],
            platform: false,
            expires_at: now + 3600000,
        };
        let uow = PgUnitOfWork::new(pool.clone());
        let data = uow
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |conn| {
                let actor = actor.clone();
                Box::pin(async move { directory_automation_data(conn, &actor, now).await })
            })
            .await
            .expect("directory automation read must return seeded rows");
        assert_eq!(data["connections"].as_array().map(Vec::len), Some(1));
        assert_eq!(data["connections"][0]["id"], "conn-1");
        assert_eq!(data["connections"][0]["provider"], "active_directory");
        assert_eq!(data["connections"][0]["version"], 1);
        assert_eq!(data["connections"][0]["testedVersion"], 1);
        assert_eq!(data["connections"][0]["writeEnabled"], false);
        assert_eq!(data["jobs"].as_array().map(Vec::len), Some(1));
        assert_eq!(data["jobs"][0]["id"], "op-1");
        assert_eq!(data["jobs"][0]["version"], 1);
        assert_eq!(data["jobs"][0]["created_at"], 1);
        assert_eq!(data["cases"].as_array().map(Vec::len), Some(1));
        assert_eq!(data["cases"][0]["id"], "case-1");
        assert_eq!(data["cases"][0]["name"], "Test Person");
        assert_eq!(data["cases"][0]["effectiveAt"], 100);
        assert_eq!(data["canApply"], false);
        assert_eq!(data["canManage"], false);
        assert_eq!(data["canReview"], false);
    })
    .await;
}
