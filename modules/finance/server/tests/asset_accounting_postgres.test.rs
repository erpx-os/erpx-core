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
    Asset, AssetAccountingActor, AssetAccountingPorts, AssetDepreciationInput, AssetInput,
    CommitCreate, CommitDepreciation, PgAssetAccountingPorts, PgAssetAccountingPortsOptions,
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
CREATE TABLE command_receipts(command_id text primary key,operation text NOT NULL,actor_id text NOT NULL,request_hash text NOT NULL,record_id text NOT NULL,result_json jsonb NOT NULL,created_at bigint NOT NULL,authority_json text);\
CREATE TABLE audit_events(id text primary key,command_id text NOT NULL,actor_id text NOT NULL,assignment_id text NOT NULL,action text NOT NULL,record_type text NOT NULL,record_id text NOT NULL,record_version bigint NOT NULL,purpose text NOT NULL,created_at bigint NOT NULL,authority_json jsonb NOT NULL);\
CREATE TABLE outbox_events(id text primary key,command_id text NOT NULL,event_type text NOT NULL,aggregate_type text NOT NULL,aggregate_id text NOT NULL,aggregate_version bigint NOT NULL,payload_json jsonb NOT NULL,created_at bigint NOT NULL);\
CREATE TABLE finance_asset_depreciations(id text primary key,asset_id text NOT NULL,company_id text NOT NULL,depreciation_month text NOT NULL,ordinal bigint NOT NULL,period_id text NOT NULL,entry_date text NOT NULL,amount_minor bigint NOT NULL,journal_id text NOT NULL,asset_version bigint NOT NULL,command_id text NOT NULL,created_at bigint NOT NULL);\
CREATE TABLE finance_asset_disposals(id text primary key,asset_id text NOT NULL,company_id text NOT NULL,asset_version bigint NOT NULL,period_id text NOT NULL,entry_date text NOT NULL,proceeds_minor bigint NOT NULL,proceeds_account_id text,gain_account_id text NOT NULL,loss_account_id text NOT NULL,evidence_ref text NOT NULL,status text NOT NULL,journal_id text,decided_by text,created_by text NOT NULL,version bigint NOT NULL DEFAULT 1,created_at bigint NOT NULL,updated_at bigint NOT NULL,policy_source_hash text);\
CREATE TABLE finance_asset_policy_editions(id text primary key,asset_id text NOT NULL,status text NOT NULL);";

fn actor() -> AssetAccountingActor {
    AssetAccountingActor::new("user-1", "company-1")
}

fn foreign() -> AssetAccountingActor {
    AssetAccountingActor::new("user-2", "company-2")
}

async fn seed_receipt(
    pool: &Pool,
    key: &str,
    operation: &str,
    record: &str,
    input: &Value,
    result: &Value,
    authority: Option<&str>,
) {
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,'user-1',$3,$4,$5,42,$6)",
    )
    .bind(key)
    .bind(operation)
    .bind(preflight_hash(key, operation, record, input))
    .bind(record)
    .bind(result)
    .bind(authority)
    .execute(pool.raw())
    .await
    .unwrap();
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
        seed_receipt(
            &pool,
            key,
            op,
            record,
            &input,
            &result,
            Some(&json!({"companyId": "company-1", "userId": "user-1"}).to_string()),
        )
        .await;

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

#[tokio::test]
async fn pg_paired_replay_same_company_prebinding_and_foreign_refusals() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let ports = ports(&pool);
        let disposal_op = "finance.asset.disposal.post";
        let disposal_input = json!({"expectedVersion": 1, "reason": "sold"});
        let disposal_result = json!({"id": "disposal-1", "journalId": "journal-disposal-1", "status": "posted", "version": 2});
        let depreciation_input = json!({"entryDate": "2026-01-31", "expectedVersion": 2, "periodId": "period-1"});
        let depreciation_result = json!({"amount": "10.00", "id": "asset-1", "journalId": "journal-dep-1", "status": "posted", "version": 3});
        let authority = json!({"companyId": "company-1", "userId": "user-1"}).to_string();
        seed_receipt(&pool, "k-disposal-pre", disposal_op, "disposal-1", &disposal_input, &disposal_result, Some(&authority)).await;
        seed_receipt(&pool, "k-dep-pre", "finance.asset.depreciate", "asset-1", &depreciation_input, &depreciation_result, Some(&authority)).await;
        seed_receipt(&pool, "k-auth-missing", disposal_op, "disposal-2", &disposal_input, &disposal_result, Some("{}")).await;
        seed_receipt(&pool, "k-auth-null", disposal_op, "disposal-3", &disposal_input, &disposal_result, None).await;
        seed_receipt(&pool, "k-auth-malformed", disposal_op, "disposal-4", &disposal_input, &disposal_result, Some("not-json")).await;
        seed_receipt(&pool, "k-auth-nonstring", disposal_op, "disposal-5", &disposal_input, &disposal_result, Some("{\"companyId\":42}")).await;
        let trap_result = json!({"companyId": "company-2", "id": "disposal-6", "journalId": "journal-trap-1", "status": "posted", "version": 2});
        seed_receipt(&pool, "k-result-trap", disposal_op, "disposal-6", &disposal_input, &trap_result, Some("{}")).await;

        let p = ports.clone();
        let own = actor();
        let own_snapshot = own.clone();
        let disposal_owned = disposal_input.clone();
        let depreciation_owned = depreciation_input.clone();
        let outcome = ports
            .transaction(
                &own,
                Box::new(move || {
                    let p = p.clone();
                    let own = own_snapshot.clone();
                    let disposal_owned = disposal_owned.clone();
                    let depreciation_owned = depreciation_owned.clone();
                    Box::pin(async move {
                        let refusal = |label: &str, found: Result<Option<Value>, erpx_platform_shared_server::public::BusinessError>| match found {
                            Ok(_) => json!({"label": label, "code": "NO-ERROR"}),
                            Err(error) => json!({"label": label, "code": error.code.clone(), "leaksJournal": format!("{error:?}").contains("journal-")}),
                        };
                        let disposal_hit = p.replay(&own, "k-disposal-pre", disposal_op, "disposal-1", &disposal_owned).await?;
                        let depreciation_hit = p.replay(&own, "k-dep-pre", "finance.asset.depreciate", "asset-1", &depreciation_owned).await?;
                        Ok(json!({
                            "disposalHit": disposal_hit,
                            "depreciationHit": depreciation_hit,
                            "missing": refusal("missing", p.replay(&own, "k-auth-missing", disposal_op, "disposal-2", &disposal_owned).await),
                            "nullAuthority": refusal("null", p.replay(&own, "k-auth-null", disposal_op, "disposal-3", &disposal_owned).await),
                            "malformed": refusal("malformed", p.replay(&own, "k-auth-malformed", disposal_op, "disposal-4", &disposal_owned).await),
                            "nonstring": refusal("nonstring", p.replay(&own, "k-auth-nonstring", disposal_op, "disposal-5", &disposal_owned).await),
                        }))
                    })
                }),
            )
            .await
            .expect("same-company replay unit");
        assert_eq!(outcome["disposalHit"], disposal_result);
        assert_eq!(outcome["disposalHit"].get("companyId"), None);
        assert_eq!(outcome["depreciationHit"], depreciation_result);
        assert_eq!(outcome["depreciationHit"].get("companyId"), None);
        for label in ["missing", "nullAuthority", "malformed", "nonstring"] {
            assert_eq!(outcome[label]["code"], "IDEMPOTENCY_CONFLICT", "{label}");
            assert_eq!(outcome[label]["leaksJournal"], false, "{label}");
        }

        let p = ports.clone();
        let other = foreign();
        let other_snapshot = other.clone();
        let disposal_owned = disposal_input.clone();
        let depreciation_owned = depreciation_input.clone();
        let outcome = ports
            .transaction(
                &other,
                Box::new(move || {
                    let p = p.clone();
                    let other = other_snapshot.clone();
                    let disposal_owned = disposal_owned.clone();
                    let depreciation_owned = depreciation_owned.clone();
                    Box::pin(async move {
                        let refusal = |label: &str, found: Result<Option<Value>, erpx_platform_shared_server::public::BusinessError>| match found {
                            Ok(_) => json!({"label": label, "code": "NO-ERROR"}),
                            Err(error) => json!({"label": label, "code": error.code.clone(), "leaksJournal": format!("{error:?}").contains("journal-")}),
                        };
                        Ok(json!({
                            "disposal": refusal("disposal", p.replay(&other, "k-disposal-pre", disposal_op, "disposal-1", &disposal_owned).await),
                            "depreciation": refusal("depreciation", p.replay(&other, "k-dep-pre", "finance.asset.depreciate", "asset-1", &depreciation_owned).await),
                            "trap": refusal("trap", p.replay(&other, "k-result-trap", disposal_op, "disposal-6", &disposal_owned).await),
                        }))
                    })
                }),
            )
            .await
            .expect("foreign replay unit");
        for label in ["disposal", "depreciation", "trap"] {
            assert_eq!(outcome[label]["code"], "IDEMPOTENCY_CONFLICT", "{label}");
            assert_eq!(outcome[label]["leaksJournal"], false, "{label}");
        }
    })
    .await;
}

#[tokio::test]
async fn pg_commit_depreciation_persists_receipt_and_replays() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        sqlx::query(
            "INSERT INTO finance_assets(id,company_id,asset_number,name,account_id,currency,cost_minor,residual_minor,useful_life_months,in_service_date,status,created_by,version,created_at,updated_at) VALUES('asset-dep','company-1','A-DEP','Dep Asset','acc-cost','THB',100000,0,12,'2026-01-01','in_service','user-1',2,1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let ports = ports(&pool);
        let owner = actor();
        let input = AssetDepreciationInput {
            expected_version: 2,
            period_id: "period-1".to_owned(),
            entry_date: "2026-01-31".to_owned(),
            dimensions: None,
        };
        let facts = CommitDepreciation {
            actor: owner.clone(),
            input: input.clone(),
            key: "k-dep-fresh".to_owned(),
            id: "asset-dep".to_owned(),
            asset: Asset {
                id: "asset-dep".to_owned(),
                company_id: "company-1".to_owned(),
                asset_number: "A-DEP".to_owned(),
                name: "Dep Asset".to_owned(),
                account_id: "acc-cost".to_owned(),
                depreciation_account_id: None,
                depreciation_expense_account_id: None,
                currency: "THB".to_owned(),
                cost_minor: 100000,
                residual_minor: 0,
                useful_life_months: 12,
                in_service_date: "2026-01-01".to_owned(),
                accumulated_depreciation_minor: 0,
                activation_journal_id: None,
                status: "in_service".to_owned(),
                created_by: "user-1".to_owned(),
                version: 2,
            },
            next: 3,
            index: 0,
            amount_minor: 1000,
            target_minor: 1000,
            now: 42,
            result: json!({"id": "asset-dep", "journalId": "journal-dep-fresh", "status": "posted", "version": 3}),
            journal_id: "journal-dep-fresh".to_owned(),
        };
        let expected = facts.result.clone();
        let input_value = serde_json::to_value(&input).unwrap();

        let p = ports.clone();
        let committed = ports
            .transaction(
                &owner,
                Box::new(move || {
                    let p = p.clone();
                    Box::pin(async move { p.commit_depreciation(facts).await })
                }),
            )
            .await
            .expect("commit_depreciation");
        assert_eq!(committed, expected);
        assert_eq!(
            count(&pool, "SELECT count(*) FROM finance_asset_depreciations WHERE asset_id='asset-dep' AND company_id='company-1' AND command_id='k-dep-fresh' AND journal_id='journal-dep-fresh'").await,
            1
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM finance_assets WHERE id='asset-dep' AND accumulated_depreciation_minor=1000 AND version=3").await,
            1
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='k-dep-fresh' AND operation='finance.asset.depreciate' AND record_id='asset-dep' AND authority_json LIKE '%\"companyId\":\"company-1\"%'").await,
            1
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM finance_asset_events WHERE asset_id='asset-dep' AND event_type='depreciated' AND command_id='k-dep-fresh'").await,
            1
        );

        let p = ports.clone();
        let owner_in = owner.clone();
        let owner_snapshot = owner_in.clone();
        let input_in = input_value.clone();
        let outcome = ports
            .transaction(
                &owner_in,
                Box::new(move || {
                    let p = p.clone();
                    let owner_owned = owner_snapshot.clone();
                    let input_owned = input_in.clone();
                    Box::pin(async move {
                        let hit = p.replay(&owner_owned, "k-dep-fresh", "finance.asset.depreciate", "asset-dep", &input_owned).await?;
                        Ok(json!({"hit": hit}))
                    })
                }),
            )
            .await
            .expect("replay after depreciation commit");
        assert_eq!(outcome["hit"], expected);

        let p = ports.clone();
        let other = foreign();
        let other_snapshot = other.clone();
        let input_in = input_value.clone();
        let outcome = ports
            .transaction(
                &other,
                Box::new(move || {
                    let p = p.clone();
                    let other_owned = other_snapshot.clone();
                    let input_owned = input_in.clone();
                    Box::pin(async move {
                        match p.replay(&other_owned, "k-dep-fresh", "finance.asset.depreciate", "asset-dep", &input_owned).await {
                            Ok(_) => Ok(json!({"code": "NO-ERROR"})),
                            Err(error) => Ok(json!({"code": error.code.clone(), "leaksJournal": format!("{error:?}").contains("journal-dep-fresh")})),
                        }
                    })
                }),
            )
            .await
            .expect("foreign replay after depreciation commit");
        assert_eq!(outcome["code"], "IDEMPOTENCY_CONFLICT");
        assert_eq!(outcome["leaksJournal"], false);
    })
    .await;
}
