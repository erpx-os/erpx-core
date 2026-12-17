use erpx_agent_server::public::owner_write_http::{
    OwnerWriteHttpBackend, OwnerWriteHttpRequest, OwnerWriteHttpTarget, OwnerWriteFuture,
    owner_write_router_with_plan_executor,
};
use erpx_agent_server::public::owner_write::{
    OwnerWriteCommand, PgOwnerWrite, execute_owner_write,
};
use erpx_agent_server::public::plan_execute::{PgAgentPlanExecutor, execute_plan_pool};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const COMPANY: &str = "company-1";
const OTHER: &str = "company-2";
const USER: &str = "user-1";
const MONTH: &str = "2025-01";
const MONTH_START_MS: i64 = 1_735_689_600_000;

struct Noop;

impl OwnerWriteHttpBackend for Noop {
    fn execute<'a>(&'a self, _: OwnerWriteHttpRequest<'a>) -> OwnerWriteFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_agentplan_{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 4,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error) => {
                    if attempt == 29 {
                        panic!("drop test database failed: {error}");
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        }
    });
}

async fn seed(pool: &DatabasePool) {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "CREATE TABLE ai_private_sessions(id text PRIMARY KEY,company_id text NOT NULL,user_id text NOT NULL,assignment_id text NOT NULL,scope_key text,conversation_key text,generation bigint,created_at bigint,last_used_at bigint,agent_assignment_id text)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE ai_private_session_controls(session_id text PRIMARY KEY,status text NOT NULL,expires_at bigint NOT NULL,last_used_at bigint,updated_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE agent_catalog(id text PRIMARY KEY,company_id text NOT NULL,version bigint NOT NULL,status text NOT NULL,name text)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE agent_versions(id text PRIMARY KEY,agent_id text NOT NULL,version bigint NOT NULL,status text NOT NULL,prompt text,allowed_sources_json text,version_number text,created_at bigint,updated_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE agent_pools(id text PRIMARY KEY,version bigint NOT NULL,status text NOT NULL)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE agent_assignments(id text PRIMARY KEY,company_id text NOT NULL,user_id text NOT NULL,scope_path text NOT NULL,pool_id text,agent_version_id text NOT NULL,version bigint NOT NULL,status text NOT NULL,created_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE agent_pool_members(pool_id text NOT NULL,user_id text NOT NULL,revoked_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE ai_company_settings(company_id text PRIMARY KEY,version bigint NOT NULL,mode text,home_ai_name text)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE ai_connections(id text PRIMARY KEY,company_id text NOT NULL,active_revision bigint,disabled int NOT NULL DEFAULT 0,deleted_at bigint,created_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE ai_connection_revisions(connection_id text NOT NULL,revision bigint NOT NULL,text_verified int NOT NULL DEFAULT 0,image_verified int NOT NULL DEFAULT 0)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE ai_workspace_turns(id text PRIMARY KEY,company_id text NOT NULL,user_id text,assignment_id text,scope_key text,conversation_key text,question text,paths_json text,sources_json text,answer_json text,english_answer_json text,state text,error text,created_at bigint,updated_at bigint,private_session_id text)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE ai_invocation_evidence(id text,turn_id text,company_id text,user_id text,agent_version_id text,outcome text,created_at bigint,governance_snapshot_json text)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE ai_provider_usage(id text,company_id text,connection_id text,model text,created_at bigint,input_tokens bigint,output_tokens bigint,status text)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE social_ai_usage(company_id text NOT NULL,month text NOT NULL,actor_id text,state text,lease_until bigint,created_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE expense_ai_usage(company_id text NOT NULL,month text NOT NULL)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE request_ai_usage(company_id text NOT NULL,month text NOT NULL)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE finance_ai_usage(company_id text NOT NULL,month text NOT NULL,created_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE executive_generation_jobs(company_id text NOT NULL,created_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE beta_policy(company_id text PRIMARY KEY,ai_monthly_limit bigint NOT NULL)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE command_receipts(command_id text PRIMARY KEY,operation text,actor_id text,request_hash text,record_id text,result_json text,created_at bigint,authority_json text)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE audit_events(id text PRIMARY KEY,command_id text,actor_id text,assignment_id text,action text,record_type text,record_id text,record_version bigint,purpose text,created_at bigint,authority_json text)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TABLE outbox_events(id text PRIMARY KEY,command_id text,event_type text,aggregate_type text,aggregate_id text,aggregate_version bigint,payload_json text,created_at bigint)",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
    let far_future = 4_102_444_800_000_i64;
    sqlx::query("INSERT INTO ai_private_sessions(id,company_id,user_id,assignment_id) VALUES($1,$2,$3,$4)")
        .bind("session-1").bind(COMPANY).bind(USER).bind("assignment-1")
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_private_session_controls(session_id,status,expires_at) VALUES($1,'active',$2)")
        .bind("session-1").bind(far_future)
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_private_sessions(id,company_id,user_id,assignment_id) VALUES($1,$2,$3,$4)")
        .bind("session-expired").bind(COMPANY).bind(USER).bind("assignment-1")
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_private_session_controls(session_id,status,expires_at) VALUES($1,'active',$2)")
        .bind("session-expired").bind(1_i64)
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO agent_catalog(id,company_id,version,status,name) VALUES('catalog-1',$1,3,'approved','Agent One')")
        .bind(COMPANY).execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO agent_versions(id,agent_id,version,status,version_number,created_at,updated_at) VALUES('version-1','catalog-1',5,'approved','2.0',100,200)")
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO agent_pools(id,version,status) VALUES('pool-1',7,'active')")
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO agent_assignments(id,company_id,user_id,scope_path,pool_id,agent_version_id,version,status,created_at) VALUES('assignment-1',$1,$2,'/work','pool-1','version-1',11,'active',100)")
        .bind(COMPANY).bind(USER).execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO agent_pool_members(pool_id,user_id,revoked_at) VALUES('pool-1','member-1',NULL)")
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_company_settings(company_id,version,mode,home_ai_name) VALUES($1,9,'deployment','Home')")
        .bind(COMPANY).execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_connections(id,company_id,active_revision,disabled,deleted_at,created_at) VALUES('conn-1',$1,4,0,NULL,100)")
        .bind(COMPANY).execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_connection_revisions(connection_id,revision,text_verified,image_verified) VALUES('conn-1',4,1,0)")
        .execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_workspace_turns(id,company_id,user_id,state,created_at) VALUES('turn-running',$1,$2,'running',100)")
        .bind(COMPANY).bind(USER).execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_workspace_turns(id,company_id,user_id,state,created_at) VALUES('turn-running-2',$1,$2,'running',101)")
        .bind(COMPANY).bind(USER).execute(&mut *connection).await.unwrap();
    sqlx::query("INSERT INTO ai_workspace_turns(id,company_id,user_id,state,created_at) VALUES('turn-ready',$1,$2,'ready',102)")
        .bind(COMPANY).bind(USER).execute(&mut *connection).await.unwrap();
}

async fn guard(executor: &PgAgentPlanExecutor, kind: &str, values: Vec<Value>) -> bool {
    let result = executor.execute(kind, &values).await.unwrap_or_else(|error| {
        panic!(
            "guard {kind} len={} failed: {} {}",
            values.len(),
            error.code,
            error.message
        )
    });
    result["rows"][0]["value"].as_bool().unwrap()
}

async fn set_beta_limit(pool: &DatabasePool, company: &str, limit: i64) {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::query(
        "INSERT INTO beta_policy(company_id,ai_monthly_limit) VALUES($1,$2) ON CONFLICT(company_id) DO UPDATE SET ai_monthly_limit=excluded.ai_monthly_limit",
    )
    .bind(company)
    .bind(limit)
    .execute(&mut *connection)
    .await
    .unwrap();
}

#[test]
fn guards_execute_with_tenant_isolation() {
    with_database(|pool| async move {
        seed(&pool).await;
        let executor = PgAgentPlanExecutor::new(pool.clone());
        assert!(guard(&executor, "ag_guard_private_session", json!(["session-1", COMPANY, USER, "assignment-1"]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_private_session", json!(["session-expired", COMPANY, USER, "assignment-1"]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_private_session", json!(["session-1", OTHER, USER, "assignment-1"]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_private_session", json!(["session-1", COMPANY, "user-2", "assignment-1"]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_default_policy", json!([COMPANY, "/work/x", "/work/x", "/work/x", USER, "member-1"]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_default_policy", json!([OTHER, "/work/x", "/work/x", "/work/x", USER, "member-1"]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_default_policy", json!([COMPANY, "/other", "/other", "/other", "user-9", "user-9"]).as_array().unwrap().clone()).await);
        let approved = |user: &str, pool: Value| {
            json!(["assignment-1", COMPANY, 11, "version-1", 5, 3, user, pool, 7, user])
                .as_array()
                .unwrap()
                .clone()
        };
        assert!(guard(&executor, "ag_guard_approved_policy", approved(USER, json!("pool-1"))).await);
        assert!(guard(&executor, "ag_guard_approved_policy", approved("member-1", json!("pool-1"))).await);
        assert!(!guard(&executor, "ag_guard_approved_policy", approved("outsider", json!("pool-1"))).await);
        let mut wrong_company = approved(USER, json!("pool-1"));
        wrong_company[1] = json!(OTHER);
        assert!(!guard(&executor, "ag_guard_approved_policy", wrong_company).await);
        assert!(guard(&executor, "ag_guard_ai_snapshot_settings", json!([COMPANY, 9]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_ai_snapshot_settings", json!([COMPANY, 8]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_ai_snapshot_settings", json!([OTHER, 0]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_ai_snapshot_deployment", json!([COMPANY, 9, COMPANY]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_ai_snapshot_deployment", json!([OTHER, 9, OTHER]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_ai_snapshot_byok", json!([COMPANY, 9, "conn-1", COMPANY, 4, "text"]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_ai_snapshot_byok", json!([COMPANY, 9, "conn-1", COMPANY, 4, "image"]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_ai_snapshot_byok", json!([COMPANY, 9, "conn-1", OTHER, 4, "text"]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_assistant_rate", json!([COMPANY, MONTH_START_MS]).as_array().unwrap().clone()).await);
    });
}

#[test]
fn assistant_rate_guard_flips_at_twenty_rows() {
    with_database(|pool| async move {
        seed(&pool).await;
        let executor = PgAgentPlanExecutor::new(pool.clone());
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            for index in 0..20 {
                sqlx::query("INSERT INTO ai_workspace_turns(id,company_id,created_at) VALUES($1,$2,$3)")
                    .bind(format!("turn-{index}"))
                    .bind(COMPANY)
                    .bind(MONTH_START_MS + i64::from(index) + 1)
                    .execute(&mut *connection)
                    .await
                    .unwrap();
            }
            sqlx::query("INSERT INTO ai_workspace_turns(id,company_id,created_at) VALUES('turn-other',$1,$2)")
                .bind(OTHER)
                .bind(MONTH_START_MS + 50)
                .execute(&mut *connection)
                .await
                .unwrap();
        }
        assert!(!guard(&executor, "ag_guard_assistant_rate", json!([COMPANY, MONTH_START_MS]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_assistant_rate", json!([OTHER, MONTH_START_MS]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_assistant_rate", json!([COMPANY, MONTH_START_MS + 100]).as_array().unwrap().clone()).await);
    });
}

#[test]
fn quota_guards_execute_and_respect_company_policy() {
    with_database(|pool| async move {
        seed(&pool).await;
        let executor = PgAgentPlanExecutor::new(pool.clone());
        let nine = |company: &str| {
            json!([company, MONTH_START_MS, company, MONTH, company, MONTH, company, MONTH, company])
                .as_array()
                .unwrap()
                .clone()
        };
        for kind in [
            "ag_guard_guided_intake_quota",
            "ag_guard_workspace_assistant_quota",
            "ag_guard_workspace_translation_quota",
        ] {
            assert!(guard(&executor, kind, nine(COMPANY)).await, "{kind} empty");
        }
        assert!(guard(&executor, "ag_guard_records_ai_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_collaboration_agent_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY, COMPANY, MONTH_START_MS, 5, USER, MONTH_START_MS, 5]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_collaboration_ai_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, COMPANY, MONTH_START_MS, 5, USER, MONTH_START_MS, 5]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_executive_generation_quota", json!([COMPANY, MONTH_START_MS, COMPANY, MONTH_START_MS, COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY]).as_array().unwrap().clone()).await);
        set_beta_limit(&pool, COMPANY, 0).await;
        for kind in [
            "ag_guard_guided_intake_quota",
            "ag_guard_workspace_assistant_quota",
            "ag_guard_workspace_translation_quota",
        ] {
            assert!(!guard(&executor, kind, nine(COMPANY)).await, "{kind} zero limit");
            assert!(guard(&executor, kind, nine(OTHER)).await, "{kind} other company");
        }
        assert!(!guard(&executor, "ag_guard_records_ai_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_collaboration_agent_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY, COMPANY, MONTH_START_MS, 5, USER, MONTH_START_MS, 5]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_collaboration_ai_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, COMPANY, MONTH_START_MS, 5, USER, MONTH_START_MS, 5]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_executive_generation_quota", json!([COMPANY, MONTH_START_MS, COMPANY, MONTH_START_MS, COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY]).as_array().unwrap().clone()).await);
        set_beta_limit(&pool, COMPANY, 100).await;
        {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::query("INSERT INTO social_ai_usage(company_id,month,actor_id,state,lease_until,created_at) VALUES($1,$2,$3,'reserved',$4,$5)")
                .bind(COMPANY).bind(MONTH).bind(USER).bind(MONTH_START_MS + 60_000).bind(MONTH_START_MS + 10)
                .execute(&mut *connection).await.unwrap();
        }
        assert!(!guard(&executor, "ag_guard_collaboration_agent_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY, COMPANY, MONTH_START_MS, 1, USER, MONTH_START_MS, 5]).as_array().unwrap().clone()).await);
        assert!(guard(&executor, "ag_guard_collaboration_agent_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY, COMPANY, MONTH_START_MS, 2, USER, MONTH_START_MS, 5]).as_array().unwrap().clone()).await);
        assert!(!guard(&executor, "ag_guard_collaboration_agent_quota", json!([COMPANY, MONTH, COMPANY, MONTH, COMPANY, MONTH, COMPANY, COMPANY, MONTH_START_MS, 5, USER, MONTH_START_MS, 1]).as_array().unwrap().clone()).await);
    });
}

#[test]
fn reads_and_locks_execute_with_not_found_semantics() {
    with_database(|pool| async move {
        seed(&pool).await;
        let executor = PgAgentPlanExecutor::new(pool.clone());
        let found = executor
            .execute("ag_rd_ai_connection", &json!(["conn-1", COMPANY]).as_array().unwrap().clone())
            .await
            .unwrap();
        assert_eq!(found["rows"].as_array().unwrap().len(), 1);
        assert_eq!(found["rows"][0]["company_id"], COMPANY);
        let wrong_tenant = executor
            .execute("ag_rd_ai_connection", &json!(["conn-1", OTHER]).as_array().unwrap().clone())
            .await
            .unwrap();
        assert_eq!(wrong_tenant["rows"].as_array().unwrap().len(), 0);
        let missing = executor
            .execute("ag_rd_ai_connection", &json!(["conn-404", COMPANY]).as_array().unwrap().clone())
            .await
            .unwrap();
        assert_eq!(missing["rows"].as_array().unwrap().len(), 0);
        let noop = executor.execute("ag_rd_owner_write_noop", &[]).await.unwrap();
        assert_eq!(noop["rows"].as_array().unwrap().len(), 1);
        let locked = executor
            .execute("ag_lock_private_session", &json!(["session-1"]).as_array().unwrap().clone())
            .await
            .unwrap();
        assert_eq!(locked["rows"].as_array().unwrap().len(), 1);
        let unlocked_missing = executor
            .execute("ag_lock_private_session", &json!(["session-404"]).as_array().unwrap().clone())
            .await
            .unwrap();
        assert_eq!(unlocked_missing["rows"].as_array().unwrap().len(), 0);
        let table_lock = executor.execute("ag_lock_provider_sources", &[]).await.unwrap();
        assert_eq!(table_lock["rows"].as_array().unwrap().len(), 0);
        let advisory = executor
            .execute("ag_lock_gateway_holding", &json!(["holding-1"]).as_array().unwrap().clone())
            .await
            .unwrap();
        assert_eq!(advisory["rows"].as_array().unwrap().len(), 1);
        let advisory_company = executor
            .execute("ag_lock_request_budget", &json!(["company-1"]).as_array().unwrap().clone())
            .await
            .unwrap();
        assert_eq!(advisory_company["rows"].as_array().unwrap().len(), 1);
        assert!(executor.execute("ag_rd_unknown", &[]).await.is_err());
        assert!(executor
            .execute("ag_rd_ai_connection", &json!(["conn-1"]).as_array().unwrap().clone())
            .await
            .is_err());
        assert!(executor
            .execute("ag_guard_private_session", &json!(["session-1"]).as_array().unwrap().clone())
            .await
            .is_err());
        let pooled_lock = execute_plan_pool(
            pool.raw(),
            "LOCK TABLE ai_company_settings IN SHARE ROW EXCLUSIVE MODE",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(pooled_lock.code, "AGENT_PLAN_EXECUTE_TRANSACTION_REQUIRED");
        let pooled_share = execute_plan_pool(
            pool.raw(),
            "SELECT session_id FROM ai_private_session_controls WHERE session_id=$1 FOR SHARE",
            &json!(["session-1"]).as_array().unwrap().clone(),
        )
        .await
        .unwrap_err();
        assert_eq!(pooled_share.code, "AGENT_PLAN_EXECUTE_TRANSACTION_REQUIRED");
    });
}

async fn http_round_trip(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let bytes = tokio::time::timeout(Duration::from_secs(10), async {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        bytes
    })
    .await
    .expect("bounded HTTP test exchange");
    let text = String::from_utf8_lossy(&bytes);
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

#[test]
fn http_read_plan_executes_guard_and_keeps_caller_statement() {
    with_database(|pool| async move {
        seed(&pool).await;
        let router = owner_write_router_with_plan_executor(
            vec![OwnerWriteHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                control: false,
                backend: std::sync::Arc::new(Noop),
            }],
            Some(std::sync::Arc::new(PgAgentPlanExecutor::new(pool.clone()))),
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let post = |path: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let path = "/api/v1/holdings/acme/agent/read-plan";
        let body = format!(
            "{{\"kind\":\"ag_guard_private_session\",\"values\":[\"session-1\",\"{COMPANY}\",\"{USER}\",\"assignment-1\"]}}"
        );
        let (status, payload) = http_round_trip(addr, post(path, &body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["kind"], "ag_guard_private_session");
        assert_eq!(payload["data"]["rows"], json!([{"value": true}]));
        assert!(payload["data"]["statements"][0]["sql"]
            .as_str()
            .unwrap()
            .starts_with("EXISTS("));
        let denied_body = format!(
            "{{\"kind\":\"ag_guard_private_session\",\"values\":[\"session-1\",\"{OTHER}\",\"{USER}\",\"assignment-1\"]}}"
        );
        let (status, payload) = http_round_trip(addr, post(path, &denied_body)).await;
        assert_eq!(status, 200);
        assert_eq!(payload["data"]["rows"], json!([{"value": false}]));
        let forged = format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, _) = http_round_trip(addr, forged).await;
        assert_eq!(status, 403);
        server.abort();
    });
}

async fn run_write(
    pool: &DatabasePool,
    kind: &str,
    values: Vec<Value>,
    key: &str,
) -> Result<Value, BusinessError> {
    let kind = kind.to_owned();
    let key = key.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let kind = kind.clone();
            let values = values.clone();
            let key = key.clone();
            Box::pin(async move {
                let mut repository = PgOwnerWrite::new(&mut *connection);
                let command = OwnerWriteCommand {
                    kind: &kind,
                    values: &values,
                    company_id: COMPANY,
                    actor_id: USER,
                    now: MONTH_START_MS,
                };
                execute_owner_write(&mut repository, &command, &key).await
            })
        })
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(business) => business,
            PgTransactionError::Persistence(_) => BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "AGENT_PLAN_TEST_PERSISTENCE",
                "The test owner write hit a persistence error.",
            ),
        })
}

async fn turn_state(pool: &DatabasePool, id: &str) -> String {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar::<_, String>("SELECT state FROM ai_workspace_turns WHERE id=$1")
        .bind(id)
        .fetch_one(&mut *connection)
        .await
        .unwrap()
}

async fn receipt_count(pool: &DatabasePool, command_id: &str) -> i64 {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts WHERE command_id=$1")
        .bind(command_id)
        .fetch_one(&mut *connection)
        .await
        .unwrap()
}

#[test]
fn owner_write_updates_require_existing_turn() {
    with_database(|pool| async move {
        seed(&pool).await;
        let ready = run_write(
            &pool,
            "ag_workspace_turn_ready",
            json!(["answer", "[]", MONTH_START_MS + 10, "turn-running"])
                .as_array()
                .unwrap()
                .clone(),
            "ag-turn-ready:turn-running",
        )
        .await
        .unwrap();
        assert_eq!(ready["ok"], true);
        assert_eq!(turn_state(&pool, "turn-running").await, "ready");
        assert_eq!(
            receipt_count(
                &pool,
                "agent-owner-write:ag_workspace_turn_ready:ag-turn-ready:turn-running"
            )
            .await,
            1
        );
        let missing = run_write(
            &pool,
            "ag_workspace_turn_ready",
            json!(["answer", "[]", MONTH_START_MS + 11, "turn-404"])
                .as_array()
                .unwrap()
                .clone(),
            "ag-turn-ready:turn-404",
        )
        .await
        .unwrap_err();
        assert_eq!(missing.code, "NOT_FOUND");
        assert_eq!(
            receipt_count(
                &pool,
                "agent-owner-write:ag_workspace_turn_ready:ag-turn-ready:turn-404"
            )
            .await,
            0
        );
        let conflicted = run_write(
            &pool,
            "ag_workspace_turn_ready",
            json!(["answer", "[]", MONTH_START_MS + 12, "turn-ready"])
                .as_array()
                .unwrap()
                .clone(),
            "ag-turn-ready:turn-ready",
        )
        .await
        .unwrap_err();
        assert_eq!(conflicted.code, "CONFLICT");
        assert_eq!(
            receipt_count(
                &pool,
                "agent-owner-write:ag_workspace_turn_ready:ag-turn-ready:turn-ready"
            )
            .await,
            0
        );
        let wrong_tenant = run_write(
            &pool,
            "ag_workspace_turn_english",
            json!(["english", "turn-ready", OTHER, USER])
                .as_array()
                .unwrap()
                .clone(),
            "ag-turn-english:turn-ready",
        )
        .await
        .unwrap_err();
        assert_eq!(wrong_tenant.code, "NOT_FOUND");
        run_write(
            &pool,
            "ag_workspace_turn_english",
            json!(["english", "turn-ready", COMPANY, USER])
                .as_array()
                .unwrap()
                .clone(),
            "ag-turn-english-done:turn-ready",
        )
        .await
        .unwrap();
        let missing_translation = run_write(
            &pool,
            "ag_workspace_turn_translation_failed",
            json!([MONTH_START_MS + 13, "turn-404"])
                .as_array()
                .unwrap()
                .clone(),
            "ag-turn-translation-failed:turn-404",
        )
        .await
        .unwrap_err();
        assert_eq!(missing_translation.code, "NOT_FOUND");
        run_write(
            &pool,
            "ag_workspace_turn_failed",
            json!(["boom", MONTH_START_MS + 14, "turn-running-2"])
                .as_array()
                .unwrap()
                .clone(),
            "ag-turn-failed:turn-running-2",
        )
        .await
        .unwrap();
        assert_eq!(turn_state(&pool, "turn-running-2").await, "failed");
    });
}


