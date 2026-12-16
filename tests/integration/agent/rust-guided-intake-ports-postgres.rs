//! Native Agent guided-intake ports over a leased PostgreSQL database. The
//! governance context, validation, evidence write, provider snapshot and rate
//! guard are exercised on one caller-owned serializable unit.
use super::fixture;
use erpx_agent_server::public::guided_intake_ports::*;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::Row;

const NOW: i64 = 1_700_000_000_000;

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

async fn seed_governance(pool: &DatabasePool, settings: bool) {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status) VALUES\
         ('company','company','acme','Acme',NULL,'company','active');\
         INSERT INTO agent_catalog(id,company_id,name,purpose,status,created_by,version,created_at,updated_at)\
         VALUES('agent','company','Agent','Purpose','approved','owner',1,1,1);\
         INSERT INTO agent_versions(id,agent_id,version_number,prompt,allowed_sources_json,status,created_by,version,created_at,updated_at)\
         VALUES('version','agent',1,'Approved prompt','[\"/\"]','approved','owner',1,1,1);\
         INSERT INTO agent_assignments(id,company_id,agent_version_id,user_id,scope_path,status,created_by,version,created_at,updated_at)\
         VALUES('assignment','company','version','user','/','active','owner',1,1,1);",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    if settings {
        sqlx::query(
            "INSERT INTO ai_company_settings(company_id,version,mode,updated_by,updated_at)\
             VALUES('company',9,'deployment','owner',1)",
        )
        .execute(&mut *connection)
        .await
        .unwrap();
    }
}

fn actor() -> GuidedIntakeActor {
    GuidedIntakeActor::new("company", "user", "actor-assignment")
}

#[tokio::test]
async fn governance_context_reuses_the_session_and_records_evidence() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_governance(&pool, false).await;
        let result: Result<_, PgTransactionError<BusinessError>> = PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_millis() as i64;
                    let first = assistant_governance_context(
                        connection,
                        &actor(),
                        "intake:/home",
                        "scope",
                        "/home",
                        now,
                    )
                    .await?;
                    assert_eq!(first.policy.assignment_id.as_deref(), Some("assignment"));
                    assert_eq!(first.policy.agent_version_id.as_deref(), Some("version"));
                    assert_eq!(first.policy.agent_version_revision, Some(1));
                    assert_eq!(first.policy.catalog_version, Some(1));
                    assert_eq!(first.policy.prompt.as_deref(), Some("Approved prompt"));
                    assert_eq!(first.policy.allowed_sources, vec!["/".to_owned()]);
                    let second = assistant_governance_context(
                        connection,
                        &actor(),
                        "intake:/home",
                        "scope",
                        "/home",
                        now,
                    )
                    .await?;
                    assert_eq!(first.session_id, second.session_id);
                    validate_assistant_governance(connection, &actor(), "/home", &first).await?;
                    let guards = assistant_governance_guards(
                        connection,
                        &actor(),
                        "key:reserve",
                        "/home",
                        &first,
                    );
                    // User-bound assignment: no pool lock, four statements.
                    assert_eq!(guards.len(), 4);
                    assert_eq!(guards[0].kind, GuidedIntakeStatementKind::Lock);
                    assert_eq!(guards[3].label, "approved-agent");
                    let turn = AssistantInvocationTurn {
                        governance: first.clone(),
                        turn_id: "turn-1".to_owned(),
                        question: "Prepare a task".to_owned(),
                        sources: json!([{"id":"page:home","title":"Home","version":"1"}]),
                        provider: json!({"model":"model"}),
                        outcome: AssistantInvocationOutcome::Succeeded {
                            input_tokens: 12,
                            output_tokens: 4,
                        },
                    };
                    record_assistant_invocation(connection, &actor(), &turn, NOW).await?;
                    let row = sqlx::query(
                        "SELECT session_id,outcome,input_tokens,output_tokens,governance_snapshot_json \
                         FROM ai_invocation_evidence WHERE turn_id='turn-1'",
                    )
                    .fetch_one(&mut *connection)
                    .await?;
                    assert_eq!(row.try_get::<String, _>("session_id")?, first.session_id);
                    assert_eq!(row.try_get::<String, _>("outcome")?, "succeeded");
                    assert_eq!(row.try_get::<i64, _>("input_tokens")?, 12);
                    assert_eq!(row.try_get::<i64, _>("output_tokens")?, 4);
                    let snapshot: Value =
                        serde_json::from_str(&row.try_get::<String, _>("governance_snapshot_json")?)
                            .unwrap();
                    assert_eq!(snapshot["assignmentId"], json!("assignment"));
                    Ok(())
                })
            })
            .await;
        result.unwrap();
    })
    .await;
}

#[tokio::test]
async fn provider_snapshot_rate_guard_and_usage_are_caller_unit_writes() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_governance(&pool, true).await;
        let result: Result<_, PgTransactionError<BusinessError>> = PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let env = AiProviderEnv {
                        production: false,
                        deployment_base_url: Some("https://provider.example/v1".to_owned()),
                        deployment_model: Some("model".to_owned()),
                        deployment_api_key: Some("key".to_owned()),
                        simulation_enabled: false,
                    };
                    let snapshot = resolve_ai_provider(
                        connection,
                        "company",
                        &env,
                        AiProviderKind::Text,
                        Some("acme"),
                    )
                    .await?;
                    assert_eq!(snapshot.settings_version, 9);
                    assert_eq!(snapshot.revision, 0);
                    assert_eq!(snapshot.model, "model");
                    assert_eq!(snapshot.deployment_digest.as_deref().unwrap().len(), 64);
                    assert!(ai_snapshot_holds(connection, &snapshot).await?);
                    let guard = ai_snapshot_guard(connection, "key:complete", &snapshot);
                    assert_eq!(guard.label, "ai-provider-revision");
                    sqlx::query("UPDATE ai_company_settings SET version=10 WHERE company_id='company'")
                        .execute(&mut *connection)
                        .await?;
                    assert!(!ai_snapshot_holds(connection, &snapshot).await?);
                    ai_usage_statement(
                        connection,
                        AiUsageStatement {
                            id: "usage-1",
                            snapshot: &snapshot,
                            feature: "guided-intake",
                            status: AiUsageStatus::Succeeded,
                            input_tokens: 7,
                            output_tokens: 3,
                            branch_id: None,
                            now: NOW,
                        },
                    )
                    .await?;
                    let funding: String = sqlx::query_scalar(
                        "SELECT funding_source FROM ai_provider_usage WHERE id='usage-1'",
                    )
                    .fetch_one(&mut *connection)
                    .await?;
                    assert_eq!(funding, "erpx");
                    for index in 0..20 {
                        let id = format!("turn-{index}");
                        sqlx::query(
                            "INSERT INTO ai_workspace_turns(id,company_id,user_id,assignment_id,\
                             scope_key,conversation_key,question,paths_json,state,created_at,updated_at)\
                             VALUES($1,'company','user','actor-assignment','scope','intake:/home','q','[]','ready',999999,999999)",
                        )
                        .bind(id)
                        .execute(&mut *connection)
                        .await?;
                    }
                    assert!(!assistant_rate_allows(connection, "company", 1_000_000).await?);
                    let rate = assistant_rate_guard(connection, "key:reserve", "company", 1_000_000);
                    assert_eq!(rate.label, "assistant-rate");
                    assert_eq!(rate.values.len(), 2);
                    Ok(())
                })
            })
            .await;
        result.unwrap();
    })
    .await;
}

#[tokio::test]
async fn assistant_quota_guard4_compares_seeded_counts_with_allowance() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        let result: Result<_, PgTransactionError<BusinessError>> = PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    sqlx::raw_sql(
                        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)\
                         VALUES('company','company','acme','Acme',NULL,'company','active');\
                         INSERT INTO beta_policy(company_id,member_limit,branch_limit,ai_monthly_limit,storage_bytes,created_at)\
                         VALUES('company',10,2,8,1000,0);\
                         INSERT INTO social_posts(id,author_id,author_name,company_id,body,created_at,updated_at)\
                         VALUES('post','user','User','company','body',0,0);\
                         INSERT INTO finance_expenses(id,company_id,created_by,created_at,updated_at)\
                         VALUES('expense','company','user',0,0);\
                         INSERT INTO employee_requests(id,company_id,kind,category,requester_user_id,created_by,created_at,updated_at)\
                         VALUES('request','company','service','category','user','user',0,0);\
                         INSERT INTO ai_workspace_turns(id,company_id,user_id,assignment_id,scope_key,conversation_key,question,paths_json,state,created_at,updated_at)\
                         VALUES('turn-current','company','user','assignment','scope','chat','q','[]','ready',1700000000000,1700000000000);\
                         INSERT INTO ai_workspace_turns(id,company_id,user_id,assignment_id,scope_key,conversation_key,question,paths_json,state,created_at,updated_at)\
                         VALUES('turn-old','company','user','assignment','scope','chat','q','[]','ready',1,1);\
                         INSERT INTO executive_reports(id,company_id,owner_id,definition_json,filters_json,version,created_at,updated_at)\
                         VALUES('report','company','user','{}','{}',1,0,0);\
                         INSERT INTO executive_generation_jobs(id,report_id,company_id,user_id,assignment_id,scope_key,question,input_json,actor_json,provider_json,state,created_at,updated_at)\
                         VALUES('job','report','company','user','assignment','scope','q','{}','{}','{}','ready',1700000000000,1700000000000);\
                         INSERT INTO finance_ai_proposals(id,company_id,kind,source_id,source_version,source_hash,source_json,source_query_json,company_revision,policy_version,provider_json,actor_json,state,created_at,updated_at)\
                         VALUES('proposal','company','today_brief','source',1,'hash','{}','{}',1,1,'{}','{}','applied',0,0);\
                         INSERT INTO finance_ai_usage(id,proposal_id,company_id,actor_id,month,business_date,state,lease_until,created_at)\
                         VALUES('usage','proposal','company','user','2026-11','2026-11-01','succeeded',0,1700000000000);\
                         INSERT INTO social_ai_drafts(id,post_id,actor_id,kind,source_version,source_hash,comment_ids_json,sources_json,state,model,created_at,expires_at)\
                         VALUES('social-1','post','user','summary',1,'hash','[]','[]','ready','model',0,0),\
                                ('social-2','post','user','summary',1,'hash','[]','[]','ready','model',0,0),\
                                ('social-old','post','user','summary',1,'hash','[]','[]','ready','model',0,0);\
                         INSERT INTO expense_ai_proposals(id,company_id,expense_id,stage,source_version,evidence_digest,provider_json,state,requested_by,created_at,updated_at)\
                         VALUES('expense-1','company','expense','review',1,'digest','{}','ready','user',0,0);\
                         INSERT INTO request_ai_proposals(id,company_id,request_id,source_version,provider_json,actor_json,state,created_at,updated_at)\
                         VALUES('request-1','company','request',1,'{}','{}','ready',0,0);\
                         INSERT INTO social_ai_usage(id,company_id,actor_id,month,state,lease_until,created_at)\
                         VALUES('social-1','company','user','2026-11','succeeded',0,1700000000000),\
                                ('social-2','company','user','2026-11','succeeded',0,1700000000000),\
                                ('social-old','company','user','2026-10','succeeded',0,1);\
                         INSERT INTO expense_ai_usage(id,company_id,actor_id,month,state,lease_until,created_at)\
                         VALUES('expense-1','company','user','2026-11','succeeded',0,1700000000000);\
                         INSERT INTO request_ai_usage(id,company_id,actor_id,month,state,lease_until,created_at)\
                         VALUES('request-1','company','user','2026-11','succeeded',0,1700000000000);",
                    )
                    .execute(&mut *connection)
                    .await?;
                    let statement = assistant_quota_guard_plan("key:guard4", "company", NOW, "2026-11");
                    assert_eq!(statement.values.len(), 9);
                    // Audited: the predicate is composed only from fixed owner SQL
                    // fragments and bound placeholders; no caller text is interpolated.
                    // The assertion writer evaluates it as `SELECT <predicate>`.
                    // 1 dated turn + 1 executive + 1 finance + 2 social + 1 expense + 1 request = 7 < 8.
                    let audited = sqlx::AssertSqlSafe(format!("SELECT {}", statement.sql));
                    let allowed: bool = sqlx::query_scalar::<_, bool>(audited)
                        .bind("company")
                        .bind(NOW)
                        .bind("company")
                        .bind("2026-11")
                        .bind("company")
                        .bind("2026-11")
                        .bind("company")
                        .bind("2026-11")
                        .bind("company")
                        .fetch_one(&mut *connection)
                        .await?;
                    assert!(allowed);
                    sqlx::query("UPDATE beta_policy SET ai_monthly_limit=7 WHERE company_id='company'")
                        .execute(&mut *connection)
                        .await?;
                    let audited = sqlx::AssertSqlSafe(format!("SELECT {}", statement.sql));
                    let denied: bool = sqlx::query_scalar::<_, bool>(audited)
                        .bind("company")
                        .bind(NOW)
                        .bind("company")
                        .bind("2026-11")
                        .bind("company")
                        .bind("2026-11")
                        .bind("company")
                        .bind("2026-11")
                        .bind("company")
                        .fetch_one(&mut *connection)
                        .await?;
                    assert!(!denied);
                    Ok(())
                })
            })
            .await;
        result.unwrap();
    })
    .await;
}
