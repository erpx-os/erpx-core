//! Real-Postgres pins for `PgAssetAccountingPorts`: `replay` hit, miss and
//! `IDEMPOTENCY_CONFLICT` against the `command_receipts` ledger, plus one
//! `commit_create` round-trip (`collab_asset_create` plan: asset row, event
//! row and receipt/audit/outbox ledger in the serializable owner unit)
//! whose persisted receipt then replays identically in a fresh unit.
//!
//! Owner-local harness note: this crate carries its own leased-database
//! fixture at `server/tests/support.rs` (minimal copy of Planning's
//! crate-local fixture), included via `#[path]`. Like that suite, the
//! tests skip cleanly when `ERPX_TEST_ADMIN_URL` is absent.
#![allow(dead_code)]
#[path = "support.rs"]
mod fixture;

use erpx_finance_server::public::asset_accounting::{
    AssetAccountingActor, AssetAccountingPorts, AssetInput, CommitCreate,
    PgAssetAccountingPorts, PgAssetAccountingPortsOptions,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::AssertSqlSafe;
use std::sync::Arc;

type Pool = erpx_platform_runtime_server::public::postgres::DatabasePool;

/// Minimal relations the create plan and the receipt ledger touch.
const DDL: &str = "\
CREATE TABLE finance_assets(id text primary key,company_id text NOT NULL,asset_number text NOT NULL,name text NOT NULL,account_id text NOT NULL,depreciation_account_id text,depreciation_expense_account_id text,currency text NOT NULL,cost_minor bigint NOT NULL,residual_minor bigint NOT NULL,useful_life_months bigint NOT NULL,in_service_date text NOT NULL,accumulated_depreciation_minor bigint NOT NULL DEFAULT 0,activation_journal_id text,status text NOT NULL,created_by text NOT NULL,version bigint NOT NULL DEFAULT 1,created_at bigint NOT NULL,updated_at bigint NOT NULL);\
CREATE TABLE finance_asset_events(id text primary key,asset_id text NOT NULL,company_id text NOT NULL,event_type text NOT NULL,asset_version bigint NOT NULL,command_id text NOT NULL,payload_json jsonb NOT NULL,actor_id text NOT NULL,created_at bigint NOT NULL);\
CREATE TABLE command_receipts(command_id text primary key,operation text NOT NULL,actor_id text NOT NULL,request_hash text NOT NULL,record_id text NOT NULL,result_json jsonb NOT NULL,created_at bigint NOT NULL,authority_json jsonb NOT NULL);\
CREATE TABLE audit_events(id text primary key,command_id text NOT NULL,actor_id text NOT NULL,assignment_id text NOT NULL,action text NOT NULL,record_type text NOT NULL,record_id text NOT NULL,record_version bigint NOT NULL,purpose text NOT NULL,created_at bigint NOT NULL,authority_json jsonb NOT NULL);\
CREATE TABLE outbox_events(id text primary key,command_id text NOT NULL,event_type text NOT NULL,aggregate_type text NOT NULL,aggregate_id text NOT NULL,aggregate_version bigint NOT NULL,payload_json jsonb NOT NULL,created_at bigint NOT NULL);";

fn actor() -> AssetAccountingActor {
    AssetAccountingActor::new("user-1", "company-1")
}

fn asset_input() -> AssetInput {
    AssetInput {
        asset_number: "A-1".to_owned(),
        name: "Press".to_owned(),
        account_id: "acc-cost".to_owned(),
        depreciation_account_id: Some("acc-dep".to_owned()),
        depreciation_expense_account_id: Some("acc-exp".to_owned()),
        currency: "THB".to_owned(),
        cost: "1000.00".to_owned(),
        residual: "0".to_owned(),
        useful_life_months: 12,
        in_service_date: "2026-01-01".to_owned(),
    }
}

/// Mirror of the adapter's receipt fingerprint (`preflight_hash`):
/// sha256 of `{key,operation,recordId,input}` JSON.
fn preflight_hash(key: &str, operation: &str, record_id: &str, input: &Value) -> String {
    let payload = json!({
        "key": key,
        "operation": operation,
        "recordId": record_id,
        "input": input,
    })
    .to_string();
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn seed(pool: &Pool) {
    sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
        .execute(pool.raw())
        .await
        .unwrap();
}

fn ports(pool: &Pool) -> Arc<PgAssetAccountingPorts> {
    Arc::new(PgAssetAccountingPorts::new(
        pool.raw().clone(),
        PgAssetAccountingPortsOptions::default(),
    ))
}

fn admin_absent() -> bool {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Finance asset-accounting Postgres: ERPX_TEST_ADMIN_URL absent");
        true
    } else {
        false
    }
}

async fn count(pool: &Pool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn pg_replay_hit_miss_and_conflict_against_command_receipts() {
    if admin_absent() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let ports = ports(&pool);
        let actor = actor();
        let (key, op, record) = ("k-replay", "finance.asset.create", "asset-k-replay");
        let input = json!({"a": 1});
        let result = json!({"id": record, "version": 1});
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,'user-1',$3,$4,$5,42,'{}'::jsonb)",
        )
        .bind(key)
        .bind(op)
        .bind(preflight_hash(key, op, record, &input))
        .bind(record)
        .bind(&result)
        .execute(pool.raw())
        .await
        .unwrap();

        let p = ports.clone();
        let actor_in = actor.clone();
        let input_in = input.clone();
        let outcome = ports
            .transaction(
                &actor,
                Box::new(move || {
                    let p = p.clone();
                    let actor_owned = actor_in.clone();
                    let input_owned = input_in.clone();
                    Box::pin(async move {
                        let hit = p.replay(&actor_owned, key, op, record, &input_owned).await?;
                        let miss = p
                            .replay(&actor_owned, "k-miss", op, record, &input_owned)
                            .await?;
                        let conflict =
                            match p.replay(&actor_owned, key, op, record, &json!({"a": 2})).await
                            {
                                Ok(_) => "NO-ERROR".to_owned(),
                                Err(error) => error.code.to_owned(),
                            };
                        Ok(json!({"hit": hit, "miss": miss, "conflict": conflict}))
                    })
                }),
            )
            .await
            .expect("replay unit");
        assert_eq!(outcome["hit"], result, "same key+input replays the stored result");
        assert_eq!(outcome["miss"], Value::Null, "unknown key is a miss");
        assert_eq!(outcome["conflict"], "IDEMPOTENCY_CONFLICT");
    })
    .await;
}

#[tokio::test]
async fn pg_commit_create_persists_then_replays_in_a_fresh_unit() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let ports = ports(&pool);
        let actor = actor();
        let facts = CommitCreate {
            actor: actor.clone(),
            input: asset_input(),
            key: "k-create".to_owned(),
            id: "asset-k-create".to_owned(),
            cost_minor: 100000,
            residual_minor: 0,
            now: 42,
            result: json!({"id": "asset-k-create", "version": 1}),
        };
        let expected = facts.result.clone();

        let p = ports.clone();
        let created = ports
            .transaction(
                &actor,
                Box::new(move || {
                    let p = p.clone();
                    Box::pin(async move { p.commit_create(facts).await })
                }),
            )
            .await
            .expect("commit_create");
        assert_eq!(created, expected);

        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_assets WHERE id='asset-k-create' AND company_id='company-1' AND status='draft'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM finance_asset_events WHERE asset_id='asset-k-create' AND event_type='created' AND command_id='k-create'"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='k-create' AND operation='finance.asset.create' AND record_id='asset-k-create'").await,
            1
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM audit_events WHERE command_id='k-create'").await,
            1
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM outbox_events WHERE command_id='k-create'").await,
            1
        );

        // Fresh unit: the persisted receipt replays the same result, and
        // the asset read returns the committed draft row.
        let p = ports.clone();
        let actor_in = actor.clone();
        let input_value = serde_json::to_value(asset_input()).unwrap();
        let outcome = ports
            .transaction(
                &actor,
                Box::new(move || {
                    let p = p.clone();
                    let actor_owned = actor_in.clone();
                    let input_owned = input_value.clone();
                    Box::pin(async move {
                        let hit = p
                            .replay(
                                &actor_owned,
                                "k-create",
                                "finance.asset.create",
                                "asset-k-create",
                                &input_owned,
                            )
                            .await?;
                        let asset = p.asset(&actor_owned, "asset-k-create").await?;
                        let asset = match asset {
                            Some(asset) => json!({
                                "status": asset.status,
                                "costMinor": asset.cost_minor,
                                "version": asset.version,
                            }),
                            None => Value::Null,
                        };
                        Ok(json!({"hit": hit, "asset": asset}))
                    })
                }),
            )
            .await
            .expect("replay after commit");
        assert_eq!(outcome["hit"], expected, "committed receipt replays identically");
        assert_eq!(
            outcome["asset"],
            json!({"status": "draft", "costMinor": 100000, "version": 1})
        );
    })
    .await;
}
