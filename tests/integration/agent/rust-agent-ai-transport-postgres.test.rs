//! Composition AI transport reserve/finish over a leased PostgreSQL
//! database (N379 slice-3 harness): `AiTransport` with a fixed clock
//! drives `PgAiGateway` lock/policy/reservation-facts and then
//! `PgCompanyQuota` insert/finish in the retained transactions, the
//! same objects `agent_ai_transport.rs` wires in production. Fixture
//! and migration patterns follow `rust-agent-gateway-postgres.test.rs`.
//!
//! Guarded: `tests/support/rust-postgres.rs` requires
//! `ERPX_TEST_ADMIN_URL` (local `erpx_test_admin` on 5432) and leases a
//! fresh `erpx_dev_rust_*` database per test. Compiling this target
//! (`cargo test --no-run`) never touches a database; only running it
//! with the env set does.

#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_agent_server::public::quota::{FundingSource, QuotaOutcome};
use erpx_agent_server::public::transport::{AiGatewayScope, AiTransportPorts};
use erpx_platform_composition::agent_ai_transport::{AiTransport, AiTransportError};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use std::collections::BTreeMap;

const NOW: i64 = 1_780_000_000_000;
const HOLDING: &str = "ai-transport-holding";
const COMPANY: &str = "ai-transport-company";
const PROVIDER: &str = "api.provider.example";

fn code(error: AiTransportError) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => {
            panic!("unexpected persistence failure: {error}")
        }
    }
}

fn migration_root() -> std::path::PathBuf {
    let mut dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    loop {
        let candidate = dir.join("migrations/postgres");
        if dir.join("migrations").exists() && candidate.is_dir() {
            return candidate;
        }
        if !dir.pop() {
            panic!(
                "workspace migrations/postgres not found from {}",
                env!("CARGO_MANIFEST_DIR")
            );
        }
    }
}

async fn migrate(pool: &DatabasePool) {
    let files = load_migrations(migration_root(), MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn seed(pool: &DatabasePool) {
    // Bootstrap holding satisfies the gateway reservation-facts scope
    // branch; the company node satisfies `PgCompanyQuota` active-scope.
    // Policy singleton defaults come from 0342_ai_gateway.sql
    // (platform_enabled=true, reservation_satang=1000).
    sqlx::raw_sql(
        "INSERT INTO beta_bootstrap(singleton,holding_id,owner_user_id,created_at) \
         VALUES(1,'ai-transport-holding','transport-owner',0) ON CONFLICT(singleton) DO NOTHING;\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('ai-transport-company','company','ai-transport','Synthetic Company',NULL,'ai-transport-company',NULL,'active') \
         ON CONFLICT(id) DO NOTHING",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn transport(pool: &DatabasePool) -> AiTransport {
    AiTransport::with_fixed_now(pool.clone(), NOW).expect("transport")
}

fn scope(request_id: &str) -> AiGatewayScope {
    AiGatewayScope {
        holding_id: HOLDING.into(),
        company_id: COMPANY.into(),
        branch_id: None,
        connection_id: None,
        funding_source: FundingSource::Erpx,
        feature: "test".into(),
        request_id: request_id.into(),
        usage_id: None,
    }
}

type Row = (String, i64, Option<i64>, i64, i64, serde_json::Value);

async fn ledger_row(pool: &DatabasePool, request_id: &str) -> Row {
    sqlx::query_as(
        "SELECT status,reservation_satang,completed_at,input_tokens,output_tokens,units_json \
         FROM ai_gateway_requests WHERE id=$1",
    )
    .bind(request_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn reserve_finish_succeeded_and_failed_paths() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed(&pool).await;
        let mut transport = transport(&pool);

        transport
            .reserve(&scope("req-ok"), PROVIDER, "model-1")
            .await
            .unwrap();
        let row = ledger_row(&pool, "req-ok").await;
        assert_eq!(row.0, "reserved");
        assert_eq!(row.1, 1000, "policy reservation_satang from 0342 seed");
        assert_eq!(row.2, None);

        // The retained holding fence: same request id is already reserved.
        assert_eq!(
            code(
                transport
                    .reserve(&scope("req-ok"), PROVIDER, "model-1")
                    .await
                    .unwrap_err()
            ),
            "AI_GATEWAY_BLOCKED"
        );

        let units = BTreeMap::from([("input_tokens".to_owned(), 10_i64)]);
        transport
            .finish(&scope("req-ok"), QuotaOutcome::Succeeded, 10, 5, &units)
            .await
            .unwrap();
        let row = ledger_row(&pool, "req-ok").await;
        assert_eq!(row.0, "succeeded");
        assert_eq!(row.2, Some(NOW));
        assert_eq!((row.3, row.4), (10, 5));
        assert_eq!(row.5, serde_json::json!({"input_tokens": 10}));

        // Finish is exactly-once: a second finish finds no active row.
        assert_eq!(
            code(
                transport
                    .finish(&scope("req-ok"), QuotaOutcome::Succeeded, 10, 5, &units)
                    .await
                    .unwrap_err()
            ),
            "AI_QUOTA_RESERVATION_UNAVAILABLE"
        );

        transport
            .reserve(&scope("req-fail"), PROVIDER, "model-1")
            .await
            .unwrap();
        transport
            .finish(
                &scope("req-fail"),
                QuotaOutcome::Failed,
                0,
                0,
                &BTreeMap::new(),
            )
            .await
            .unwrap();
        let row = ledger_row(&pool, "req-fail").await;
        assert_eq!(row.0, "failed");
        assert_eq!(row.2, Some(NOW));
    })
    .await;
}

#[tokio::test]
async fn platform_kill_switch_blocks_erpx_but_byok_reserves_zero() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed(&pool).await;
        sqlx::query("UPDATE ai_gateway_policies SET platform_enabled=false WHERE singleton=1")
            .execute(pool.raw())
            .await
            .unwrap();
        let mut transport = transport(&pool);

        assert_eq!(
            code(
                transport
                    .reserve(&scope("req-erpx"), PROVIDER, "model-1")
                    .await
                    .unwrap_err()
            ),
            "AI_GATEWAY_BLOCKED"
        );

        let mut byok = scope("req-byok");
        byok.funding_source = FundingSource::Byok;
        transport.reserve(&byok, PROVIDER, "model-1").await.unwrap();
        let row = ledger_row(&pool, "req-byok").await;
        assert_eq!(row.0, "reserved");
        assert_eq!(
            row.1, 0,
            "BYOK reservations never charge reservation_satang"
        );
        transport
            .finish(&byok, QuotaOutcome::Succeeded, 3, 2, &BTreeMap::new())
            .await
            .unwrap();
        assert_eq!(ledger_row(&pool, "req-byok").await.0, "succeeded");
    })
    .await;
}

#[tokio::test]
async fn invalid_scope_and_inactive_company_fail_closed() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed(&pool).await;
        let mut transport = transport(&pool);

        // Scope-field validation runs before any transaction opens.
        let mut bad = scope("req-bad");
        bad.feature = String::new();
        assert_eq!(
            code(
                transport
                    .reserve(&bad, PROVIDER, "model-1")
                    .await
                    .unwrap_err()
            ),
            "AI_GATEWAY_SCOPE"
        );
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ai_gateway_requests WHERE id='req-bad'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(count, 0);

        // No active organization node for the company: PgCompanyQuota
        // refuses inside the reserve transaction.
        let mut foreign = scope("req-foreign");
        foreign.company_id = "no-such-company".into();
        assert_eq!(
            code(
                transport
                    .reserve(&foreign, PROVIDER, "model-1")
                    .await
                    .unwrap_err()
            ),
            "AI_QUOTA_SCOPE"
        );

        // Finishing a request that was never reserved is unavailable.
        assert_eq!(
            code(
                transport
                    .finish(
                        &scope("req-missing"),
                        QuotaOutcome::Failed,
                        0,
                        0,
                        &BTreeMap::new()
                    )
                    .await
                    .unwrap_err()
            ),
            "AI_QUOTA_RESERVATION_UNAVAILABLE"
        );
    })
    .await;
}
