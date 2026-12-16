//! Native durable `request.ai.prepare` drain worker.
//!
//! One bounded cycle per exact Holding writer. It takes the same per-Holding
//! advisory lock a serialized drain needs, resolves the deterministic provider
//! through the composition config gate, and runs the Records owner drain unit
//! on one serializable connection. The retained TypeScript jobs runtime must
//! invoke this worker and fails closed without it; there is no TypeScript
//! delivery fallback.
//!
//! CLI: `request-ai-drain-worker --once --database-manifest <path> --holding
//! <id> [--request <id>]`. Omitting `--request` sweeps every due proposal;
//! supplying it narrows the unit to one request (the workflow-event path).
//! The Holding slug used by the fail-closed config gate is read from
//! `ERPX_REQUEST_AI_HOLDING_SLUG` (never from the manifest or request data).
use crate::records_request_ai::drain_due_request_ai_on;
use erpx_identity_access_server::public::SystemAccountClock;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::BusinessError;
use erpx_records_server::public::request_ai_drain::DrainOutcome;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

#[derive(Deserialize)]
struct DatabaseManifest {
    version: u8,
    databases: BTreeMap<String, String>,
    slots: Vec<DatabaseManifestSlot>,
}

#[derive(Deserialize)]
struct DatabaseManifestSlot {
    id: String,
    write: String,
}

fn holding_url<'a>(manifest: &'a DatabaseManifest, holding: &str) -> Result<&'a str, String> {
    let slot = manifest
        .slots
        .iter()
        .find(|slot| slot.id == holding)
        .ok_or_else(|| "REQUEST_AI_WORKER_HOLDING_NOT_FOUND".to_owned())?;
    manifest
        .databases
        .get(&slot.write)
        .map(String::as_str)
        .ok_or_else(|| "REQUEST_AI_WORKER_DATABASE_NOT_CONFIGURED".to_owned())
}

async fn open(url: &str) -> Result<DatabasePool, String> {
    let config = DatabaseConfig::from_url(url)
        .map_err(|_| "REQUEST_AI_WORKER_DATABASE_INVALID".to_owned())?;
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "REQUEST_AI_WORKER_DATABASE_UNAVAILABLE".to_owned())
}

/// The slug is a process-startup selector only. No request or manifest value
/// may enable the simulation provider; an absent slug fails the cycle closed.
fn worker_slug() -> Result<String, String> {
    std::env::var("ERPX_REQUEST_AI_HOLDING_SLUG")
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "REQUEST_AI_WORKER_SLUG_REQUIRED".to_owned())
}

fn code(error: BusinessError) -> String {
    error.code.to_owned()
}

/// CLI entry. Returns one JSON object with the single targeted Holding so the
/// caller can verify the exact target (matching the other native workers).
pub async fn run_once_file(
    path: &Path,
    holding: &str,
    request_id: Option<&str>,
) -> Result<String, String> {
    let slug = worker_slug()?;
    run_once_with_slug_file(path, holding, &slug, request_id).await
}

/// Same bounded cycle with an explicit reviewed Holding slug. The native jobs
/// supervisor resolves the slug from Control `holding_bindings` instead of
/// requiring one global `ERPX_REQUEST_AI_HOLDING_SLUG` for every Holding.
pub async fn run_once_with_slug_file(
    path: &Path,
    holding: &str,
    slug: &str,
    request_id: Option<&str>,
) -> Result<String, String> {
    let document = std::fs::read_to_string(path)
        .map_err(|_| "REQUEST_AI_WORKER_MANIFEST_UNREADABLE".to_owned())?;
    let manifest: DatabaseManifest = serde_json::from_str(&document)
        .map_err(|_| "REQUEST_AI_WORKER_MANIFEST_INVALID".to_owned())?;
    if manifest.version != 1 {
        return Err("REQUEST_AI_WORKER_MANIFEST_VERSION".to_owned());
    }
    let config = crate::records_request_ai_provider::RequestAiProviderConfig::from_env(slug)
        .map_err(code)?;
    let url = holding_url(&manifest, holding)?;
    let pool = open(url).await?;
    let outcome = run_once(&pool, holding, config, request_id).await;
    pool.close().await;
    outcome
}

async fn run_once(
    pool: &DatabasePool,
    holding: &str,
    config: crate::records_request_ai_provider::RequestAiProviderConfig,
    request_id: Option<&str>,
) -> Result<String, String> {
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| "REQUEST_AI_WORKER_DATABASE_UNAVAILABLE".to_owned())?;
    let lock_key = format!("erpx-request-ai-drain:{holding}");
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext($1))")
        .bind(&lock_key)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| "REQUEST_AI_WORKER_PERSISTENCE_UNAVAILABLE".to_owned())?;
    if !locked {
        return Ok(serde_json::json!({
            "holdings": [{"holdingId": holding, "locked": false, "processed": 0,
                "succeeded": 0, "stale": 0, "failed": 0}]
        })
        .to_string());
    }
    let result: Result<DrainOutcome, String> =
        drain_due_request_ai_on(config, &mut connection, &SystemAccountClock, request_id)
            .await
            .map_err(code);
    let _: Result<bool, _> = sqlx::query_scalar("SELECT pg_advisory_unlock(hashtext($1))")
        .bind(&lock_key)
        .fetch_one(&mut *connection)
        .await;
    let outcome = result?;
    Ok(serde_json::json!({
        "holdings": [{
            "holdingId": holding,
            "locked": true,
            "processed": outcome.processed,
            "succeeded": outcome.succeeded,
            "stale": outcome.stale,
            "failed": outcome.failed,
        }]
    })
    .to_string())
}
