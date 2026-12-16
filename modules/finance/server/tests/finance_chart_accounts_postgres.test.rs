//! Leased-Postgres integration pins for `FinanceChartAccountsBackend`
//! (`adapters/finance_chart_accounts_backend.rs`, W198 bridge port):
//!
//! - Happy path: a fake-but-bridge-shaped session resolver (the exact
//!   `FinanceChartAccountsSessionResolver` composition binds) returns an
//!   authorized Company actor; the backend runs the real serializable
//!   unit (`lock_finance_setup_sources` + `read_chart_accounts` /
//!   `create_account`) against a leased database migrated to the Holding
//!   write track, and the read is Company-scoped.
//! - Fail-closed paths without any database: the bridge port rejects
//!   missing/malformed context facts with 401 before the resolver is
//!   consulted, rejects a resolver session that contradicts the facts
//!   with 403, and the unbound backend fails closed with 503.
//! - With a pool but no owner SQL: permission and Company-scope gates
//!   stop the request (403) before any unit runs.
//!
//! The leased-database fixture is the crate-local copy of the Planning
//! `tests/support.rs` pattern, inlined here so this crate's tests do not
//! depend on the shared support file. Postgres tests self-skip when
//! `ERPX_TEST_ADMIN_URL` is absent. Note: this crate sets
//! `autotests = false`, so the target must be registered in `Cargo.toml`
//! (`[[test]] name = "finance_chart_accounts_postgres"`) to run.

use erpx_finance_server::public::finance_chart_accounts_backend::{
    BridgeFinanceChartAccountsSessionPort, FinanceChartAccountsBackend,
    FinanceChartAccountsSession, FinanceChartAccountsSessionContext,
    FinanceChartAccountsSessionFuture, FinanceChartAccountsSessionPort,
    FinanceChartAccountsSessionResolver,
};
use erpx_finance_server::public::finance_chart_accounts_http::{
    FinanceChartAccountsCreateHttpRequest, FinanceChartAccountsHttpBackend,
    FinanceChartAccountsHttpRequest,
};
use erpx_finance_server::public::finance_setup::CreateAccountInput;
use erpx_finance_server::public::sales_invoice_create::SalesInvoiceCommandActor;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PoolLimits, connect_pool, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::sync::{Arc, Mutex};
use std::{future::Future, str::FromStr, time::Duration};

const HOST: &str = "acme.jesadakorn.com";
const HOLDING: &str = "acme";

// ---------------------------------------------------------------- leased DB

/// Crate-local leased-database fixture (Planning `support.rs` pattern):
/// owns only the newly-created `erpx_dev_rust_*` database it leases and
/// refuses to drop anything without its exact lease comment.
async fn with_database<F, Fut>(max_connections: u32, test: F)
where
    F: FnOnce(DatabasePool) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
        .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
    let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
    assert!(
        admin_options.get_host() == "127.0.0.1",
        "test admin must be local"
    );
    assert_eq!(
        admin_options.get_port(),
        5432,
        "only existing shared PostgreSQL port is authorized"
    );
    assert_eq!(admin_options.get_database(), Some("postgres"));
    assert_eq!(admin_options.get_username(), "erpx_test_admin");
    let mut admin = PgConnection::connect_with(&admin_options)
        .await
        .expect("test administrator unavailable");
    let role = sqlx::query("SELECT current_user::text AS role,rolsuper,rolcreatedb,rolcreaterole FROM pg_roles WHERE rolname=current_user").fetch_one(&mut admin).await.unwrap();
    assert_eq!(role.get::<String, _>("role"), "erpx_test_admin");
    assert!(!role.get::<bool, _>("rolsuper"));
    assert!(role.get::<bool, _>("rolcreatedb"));
    assert!(!role.get::<bool, _>("rolcreaterole"));
    let token = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("erpx_dev_rust_{token}");
    let lease = format!("erpx-rust-test:{token}");
    // Both interpolations consist exclusively of a fixed prefix and generated lowercase hex.
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" TEMPLATE template0"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    let setup = async {
        sqlx::raw_sql(AssertSqlSafe(format!("REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"))).execute(&mut admin).await.unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        connect_pool(&config, PoolLimits { max_connections, acquire_timeout: Duration::from_secs(5) }).await.unwrap()
    }
    .await;
    let test_pool = setup.clone();
    let result = tokio::spawn(async move { test(test_pool).await }).await;
    setup.close().await;
    let ownership = sqlx::query("SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1").bind(&name).fetch_one(&mut admin).await.unwrap();
    assert!(name.starts_with("erpx_dev_rust_"));
    assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
    assert_eq!(
        ownership.get::<String, _>("lease"),
        lease,
        "refusing to drop a database without our exact lease"
    );
    // A short-lived autovacuum backend may still be finishing in our database.
    // Never terminate a backend with elevated credentials; wait and drop normally.
    for attempt in 0..30 {
        match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
        {
            Ok(_) => break,
            Err(error)
                if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("55006")
                    && attempt < 29 =>
            {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            Err(error) => panic!(
                "owned test database cleanup failed (SQLSTATE {:?})",
                error.as_database_error().and_then(|e| e.code())
            ),
        }
    }
    if let Err(error) = result {
        if error.is_panic() {
            std::panic::resume_unwind(error.into_panic());
        }
        panic!("native database test was cancelled");
    }
}

fn admin_absent() -> bool {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Finance chart-accounts Postgres: ERPX_TEST_ADMIN_URL absent");
        true
    } else {
        false
    }
}

// ------------------------------------------------------------- bridge fakes

fn actor() -> SalesInvoiceCommandActor {
    SalesInvoiceCommandActor {
        user_id: "user-1".to_owned(),
        assignment_id: "assignment-1".to_owned(),
        role: "finance".to_owned(),
        session_id: "session-1".to_owned(),
        revision: 1,
        assignment_version: 1,
        company_id: "company-1".to_owned(),
        branch_id: None,
        department_id: None,
        scope_kind: "holding".to_owned(),
        scope_node_id: "company-1".to_owned(),
        iam_json: "{}".to_owned(),
    }
}

fn session(permissions: &[&str]) -> FinanceChartAccountsSession {
    FinanceChartAccountsSession::new(
        actor(),
        permissions.iter().map(|value| value.to_string()).collect(),
    )
}

/// Fake-but-bridge-shaped composition resolver: records the typed bridge
/// facts it was handed and returns one fixed session (or error), exactly
/// the contract `BridgeFinanceChartAccountsSessionPort` delegates to.
struct FixedResolver {
    outcome: Result<FinanceChartAccountsSession, BusinessError>,
    calls: Arc<Mutex<usize>>,
    seen: Arc<Mutex<Option<String>>>,
}

impl FixedResolver {
    fn ok(
        session: FinanceChartAccountsSession,
    ) -> (Self, Arc<Mutex<usize>>, Arc<Mutex<Option<String>>>) {
        let calls = Arc::new(Mutex::new(0));
        let seen = Arc::new(Mutex::new(None));
        (
            Self {
                outcome: Ok(session),
                calls: calls.clone(),
                seen: seen.clone(),
            },
            calls,
            seen,
        )
    }

    fn err(error: BusinessError) -> (Self, Arc<Mutex<usize>>, Arc<Mutex<Option<String>>>) {
        let calls = Arc::new(Mutex::new(0));
        let seen = Arc::new(Mutex::new(None));
        (
            Self {
                outcome: Err(error),
                calls: calls.clone(),
                seen: seen.clone(),
            },
            calls,
            seen,
        )
    }
}

impl FinanceChartAccountsSessionResolver for FixedResolver {
    fn resolve<'a>(
        &'a self,
        context: FinanceChartAccountsSessionContext<'a>,
    ) -> FinanceChartAccountsSessionFuture<'a> {
        *self.calls.lock().unwrap() += 1;
        *self.seen.lock().unwrap() = Some(format!("{context:?}"));
        match &self.outcome {
            Ok(session) => {
                let session = session.clone();
                Box::pin(async move { Ok(session) })
            }
            Err(error) => {
                let error = error.clone();
                Box::pin(async move { Err(error) })
            }
        }
    }
}

fn bridge_headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for (name, value) in pairs {
        map.insert(
            HeaderName::from_static(name),
            HeaderValue::from_str(value).unwrap(),
        );
    }
    map
}

/// The exact retained-TS bridge facts (`native-finance-setup.ts`) matching
/// [`actor`]: Company, assignment, revision, assignment-version, cookie.
fn good_bridge_headers() -> HeaderMap {
    bridge_headers(&[
        ("x-erpx-context-company", "company-1"),
        ("x-erpx-context-assignment", "assignment-1"),
        ("x-erpx-context-revision", "1"),
        ("x-erpx-context-assignment-version", "1"),
        ("cookie", "erpx_session=test"),
    ])
}

fn read_request<'a>(
    headers: &'a HeaderMap,
    chart_id: &'a str,
) -> FinanceChartAccountsHttpRequest<'a> {
    FinanceChartAccountsHttpRequest {
        host: HOST,
        holding_slug: HOLDING,
        chart_id,
        headers,
    }
}

fn create_request<'a>(
    headers: &'a HeaderMap,
    key: &'a CommandKey,
    chart_id: &'a str,
    code: &'a str,
) -> FinanceChartAccountsCreateHttpRequest<'a> {
    FinanceChartAccountsCreateHttpRequest {
        host: HOST,
        holding_slug: HOLDING,
        chart_id,
        headers,
        key,
        input: CreateAccountInput {
            chart_id: chart_id.to_owned(),
            code: code.to_owned(),
            name: "Bank fees".to_owned(),
            category: "expense".to_owned(),
            parent_id: None,
            currency: None,
            is_control: false,
            control_kind: "none".to_owned(),
        },
    }
}

// ------------------------------------------------------ no-DB fail-closed

#[tokio::test]
async fn fail_closed_without_db_unbound_backend_and_bridge_port() {
    // Unbound composition binding: 503 before any session or owner call.
    let backend = FinanceChartAccountsBackend::fail_closed();
    let headers = good_bridge_headers();
    let key = CommandKey::new("acct-key-0001").unwrap();
    let error = backend
        .chart_accounts(read_request(&headers, "chart-1"))
        .await
        .unwrap_err();
    assert_eq!(error.code, "FINANCE_CHART_ACCOUNTS_UNAVAILABLE");
    assert_eq!(error.kind, FailureKind::Unavailable);
    let error = backend
        .create_account(create_request(&headers, &key, "chart-1", "1000"))
        .await
        .unwrap_err();
    assert_eq!(error.code, "FINANCE_CHART_ACCOUNTS_UNAVAILABLE");

    // 401: missing/malformed bridge facts stop before the resolver runs.
    let mut duplicate = good_bridge_headers();
    duplicate.append(
        HeaderName::from_static("x-erpx-context-company"),
        HeaderValue::from_str("company-2").unwrap(),
    );
    let bad_fact_sets = [
        bridge_headers(&[("x-erpx-context-assignment", "assignment-1")]),
        duplicate,
        bridge_headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "1.5"),
        ]),
        bridge_headers(&[]),
    ];
    for bad in &bad_fact_sets {
        let (resolver, calls, _) = FixedResolver::ok(session(&["finance.read"]));
        let port = BridgeFinanceChartAccountsSessionPort::new(Arc::new(resolver));
        let error = port.resolve(HOST, HOLDING, bad).await.unwrap_err();
        assert_eq!(error.code, "FINANCE_CHART_ACCOUNTS_SESSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated, "HTTP 401");
        assert_eq!(*calls.lock().unwrap(), 0, "resolver must not be consulted");
    }

    // 401: an unresolvable session proof propagates, never a default actor.
    let (resolver, calls, _) = FixedResolver::err(BusinessError::new(
        FailureKind::Unauthenticated,
        "FINANCE_CHART_ACCOUNTS_SESSION_REQUIRED",
        "Your session could not be confirmed for Finance setup.",
    ));
    let port = BridgeFinanceChartAccountsSessionPort::new(Arc::new(resolver));
    let error = port
        .resolve(HOST, HOLDING, &good_bridge_headers())
        .await
        .unwrap_err();
    assert_eq!(error.code, "FINANCE_CHART_ACCOUNTS_SESSION_REQUIRED");
    assert_eq!(error.kind, FailureKind::Unauthenticated, "HTTP 401");
    assert_eq!(*calls.lock().unwrap(), 1);

    // 403: a resolved session contradicting the bridge facts is rejected.
    let mut mismatched = actor();
    mismatched.company_id = "company-2".to_owned();
    let (resolver, _, _) = FixedResolver::ok(FinanceChartAccountsSession::new(
        mismatched,
        vec!["finance.read".to_owned()],
    ));
    let port = BridgeFinanceChartAccountsSessionPort::new(Arc::new(resolver));
    let error = port
        .resolve(HOST, HOLDING, &good_bridge_headers())
        .await
        .unwrap_err();
    assert_eq!(error.code, "FINANCE_CHART_ACCOUNTS_SESSION_MISMATCH");
    assert_eq!(error.kind, FailureKind::Forbidden, "HTTP 403");

    // Happy bridge binding (no DB): facts delegate once and bind exactly.
    let (resolver, calls, seen) = FixedResolver::ok(session(&["finance.read"]));
    let port = BridgeFinanceChartAccountsSessionPort::new(Arc::new(resolver));
    let resolved = port
        .resolve(HOST, HOLDING, &good_bridge_headers())
        .await
        .unwrap();
    assert_eq!(resolved.actor.company_id, "company-1");
    assert_eq!(*calls.lock().unwrap(), 1);
    let seen = seen.lock().unwrap().clone().unwrap();
    assert!(seen.contains("company_id: Some(\"company-1\")"), "{seen}");
    assert!(
        seen.contains("assignment_id: Some(\"assignment-1\")"),
        "{seen}"
    );
    assert!(seen.contains("revision: Some(1)"), "{seen}");
    assert!(
        seen.contains("cookie: Some(\"erpx_session=test\")"),
        "{seen}"
    );
}

// ------------------------------------------------------------- Postgres path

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
        "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) \
         VALUES('chart-1','company-1','Main','THB','accrual','user-1',0,0),\
                ('chart-foreign','company-2','Foreign','THB','accrual','user-2',0,0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) \
         VALUES('acct-cash','company-1','chart-1','1000','Cash','asset',0,0),\
                ('acct-sales','company-1','chart-1','2000','Sales','revenue',0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) \
         VALUES('period-1','company-1','January','2026-01-01','2026-01-31',0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn pg_happy_path_read_create_and_replay_through_bridge_resolver() {
    if admin_absent() {
        return;
    }
    with_database(4, |pool| async move {
        setup(&pool).await;
        let (resolver, calls, _) = FixedResolver::ok(session(&["finance.read", "finance.write"]));
        let backend =
            FinanceChartAccountsBackend::with_bridge_resolver(pool.clone(), Arc::new(resolver));
        let headers = good_bridge_headers();

        // Read: the serializable unit locks the setup sources, then reads
        // only this Company's chart, accounts (code order) and periods.
        let view = backend
            .chart_accounts(read_request(&headers, "chart-1"))
            .await
            .expect("authorized chart accounts read");
        assert_eq!(view.chart["id"], "chart-1");
        assert_eq!(view.chart["company_id"], "company-1");
        assert_eq!(view.accounts.len(), 2);
        assert_eq!(view.accounts[0]["code"], "1000");
        assert_eq!(view.accounts[1]["code"], "2000");
        assert_eq!(view.periods.len(), 1);
        assert_eq!(view.periods[0]["id"], "period-1");

        // Company isolation: another Company's chart is not found here.
        let error = backend
            .chart_accounts(read_request(&headers, "chart-foreign"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "CHART_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);

        // Create: same unit, receipt-backed; re-read shows the new account.
        let key = CommandKey::new("acct-key-0001").unwrap();
        let created = backend
            .create_account(create_request(&headers, &key, "chart-1", "3000"))
            .await
            .expect("authorized account create");
        assert_eq!(created.id, "acct-acct-key-0001");
        assert_eq!(created.chart_id, "chart-1");
        assert_eq!(created.code, "3000");
        assert_eq!(created.company_id, "company-1");
        assert_eq!(
            created.currency, "THB",
            "defaults to the chart base currency"
        );

        // Replay-safe: the same key and input return the same receipt.
        let replayed = backend
            .create_account(create_request(&headers, &key, "chart-1", "3000"))
            .await
            .expect("idempotent replay");
        assert_eq!(replayed.id, created.id);

        let view = backend
            .chart_accounts(read_request(&headers, "chart-1"))
            .await
            .expect("read after create");
        assert_eq!(view.accounts.len(), 3);
        assert_eq!(view.accounts[2]["code"], "3000");
        assert_eq!(*calls.lock().unwrap(), 5, "one resolver call per request");
    })
    .await;
}

#[tokio::test]
async fn pg_gates_fail_closed_before_any_owner_sql() {
    if admin_absent() {
        return;
    }
    // No migrations here: a gate leak would surface as an unavailable
    // persistence error, never as the gate codes asserted below.
    with_database(2, |pool| async move {
        let headers = good_bridge_headers();
        let key = CommandKey::new("acct-key-0001").unwrap();

        // 403: read-only actor can never create.
        let (resolver, calls, _) = FixedResolver::ok(session(&["finance.read"]));
        let backend =
            FinanceChartAccountsBackend::with_bridge_resolver(pool.clone(), Arc::new(resolver));
        let error = backend
            .create_account(create_request(&headers, &key, "chart-1", "3000"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden, "HTTP 403");
        assert_eq!(*calls.lock().unwrap(), 1);

        // 403: no permission at all stops the read the same way.
        let (resolver, _, _) = FixedResolver::ok(session(&[]));
        let backend =
            FinanceChartAccountsBackend::with_bridge_resolver(pool.clone(), Arc::new(resolver));
        let error = backend
            .chart_accounts(read_request(&headers, "chart-1"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden, "HTTP 403");

        // 403: a branch-narrowed actor is not a Company Finance assignment.
        // The bridge facts carry workspace slugs, not actor ids, so the
        // port binds and the backend Company-scope gate rejects.
        let mut scoped = actor();
        scoped.branch_id = Some("branch-1".to_owned());
        let (resolver, _, _) = FixedResolver::ok(FinanceChartAccountsSession::new(
            scoped,
            vec!["finance.read".to_owned(), "finance.write".to_owned()],
        ));
        let backend =
            FinanceChartAccountsBackend::with_bridge_resolver(pool.clone(), Arc::new(resolver));
        let error = backend
            .chart_accounts(read_request(&headers, "chart-1"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden, "HTTP 403");
    })
    .await;
}
