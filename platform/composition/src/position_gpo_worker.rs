//! Native Position GPO delivery worker.
//!
//! One bounded cycle per exact Holding database. The worker takes the same
//! catalog and per-connection advisory locks the retained TypeScript drain took,
//! then runs the native owner drain inside one serializable Holding unit. The
//! retained TypeScript job process must invoke this worker and fails closed
//! without it; there is no TypeScript delivery fallback.
use erpx_identity_access_server::public::position_gpo::{
    PgPositionGpo, PgPositionGpoDirectory, ReqwestConnector, drain_position_gpo_locked,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::Deserialize;
use sqlx::Connection as _;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const CATALOG_LOCK: i64 = 821_039_320;
const MAX_CYCLE: i64 = 10;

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

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn holding_url<'a>(manifest: &'a DatabaseManifest, holding: &str) -> Result<&'a str, &'static str> {
    let slot = manifest
        .slots
        .iter()
        .find(|slot| slot.id == holding)
        .ok_or("POSITION_GPO_HOLDING_NOT_FOUND")?;
    manifest
        .databases
        .get(&slot.write)
        .map(String::as_str)
        .ok_or("POSITION_GPO_DATABASE_NOT_CONFIGURED")
}

async fn open(url: &str) -> Result<DatabasePool, &'static str> {
    let config = DatabaseConfig::from_url(url).map_err(|_| "POSITION_GPO_DATABASE_INVALID")?;
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "POSITION_GPO_DATABASE_UNAVAILABLE")
}

fn profile_path() -> Result<std::path::PathBuf, &'static str> {
    let value =
        std::env::var("ERPX_IAM_SECRET_PROFILES").map_err(|_| "POSITION_GPO_CONNECTOR_REQUIRED")?;
    let path = std::path::PathBuf::from(value);
    if !path.is_absolute() {
        return Err("POSITION_GPO_CONNECTOR_REQUIRED");
    }
    Ok(path)
}

/// CLI entry: `position-gpo-worker --once --database-manifest <path> --holding
/// <id>`. The manifest is the same reviewed jobs-role manifest the TypeScript
/// job process already uses.
pub async fn run_once_file(path: &Path, holding: &str) -> Result<String, &'static str> {
    let document = std::fs::read_to_string(path).map_err(|_| "POSITION_GPO_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest =
        serde_json::from_str(&document).map_err(|_| "POSITION_GPO_MANIFEST_INVALID")?;
    if manifest.version != 1 {
        return Err("POSITION_GPO_MANIFEST_VERSION");
    }
    let url = holding_url(&manifest, holding)?;
    let pool = open(url).await?;
    let outcome = run_once(&pool, holding, now()).await;
    pool.close().await;
    outcome
}

async fn run_once(
    pool: &DatabasePool,
    holding: &str,
    now: i64,
) -> Result<String, &'static str> {
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| "POSITION_GPO_DATABASE_UNAVAILABLE")?;
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(CATALOG_LOCK)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| "POSITION_GPO_PERSISTENCE_UNAVAILABLE")?;
    if !locked {
        return Ok(serde_json::json!({
            "holdings": [{"holdingId": holding, "applied": false, "reason": "catalog-lock"}]
        })
        .to_string());
    }
    let relevant: Vec<String> = match sqlx::query_scalar(
        "SELECT connection_id FROM organization_gpo_rules WHERE active \
         UNION SELECT connection_id FROM position_gpo_config_ownership \
         UNION SELECT connection_id FROM organization_gpo_membership_claims \
         UNION SELECT connection_id FROM position_gpo_jobs \
           WHERE status IN ('queued','retry','running') \
         ORDER BY connection_id",
    )
    .fetch_all(&mut *connection)
    .await
    {
        Ok(relevant) => relevant,
        Err(_) => {
            release(&mut connection, &[], true).await;
            return Err("POSITION_GPO_PERSISTENCE_UNAVAILABLE");
        }
    };
    if relevant.is_empty() {
        release(&mut connection, &[], true).await;
        return Ok(serde_json::json!({
            "holdings": [{"holdingId": holding, "applied": false, "reason": "no-connections"}]
        })
        .to_string());
    }
    // Connector profiles are only required when an owner connection actually
    // has GPO work; an unconfigured profile must not fail an idle cycle.
    let profile = match profile_path() {
        Ok(profile) => profile,
        Err(error) => {
            release(&mut connection, &[], true).await;
            return Err(error);
        }
    };
    let mut acquired: Vec<String> = Vec::new();
    for connection_id in relevant {
        let key = format!("people-directory:{connection_id}");
        let locked: bool = match sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext($1))")
            .bind(&key)
            .fetch_one(&mut *connection)
            .await
        {
            Ok(locked) => locked,
            Err(_) => {
                release(&mut connection, &acquired, true).await;
                return Err("POSITION_GPO_PERSISTENCE_UNAVAILABLE");
            }
        };
        if !locked {
            release(&mut connection, &acquired, true).await;
            return Ok(serde_json::json!({
                "holdings": [{"holdingId": holding, "applied": false, "reason": "provider-lock"}]
            })
            .to_string());
        }
        acquired.push(key);
    }
    let applied = match apply(&mut connection, &profile, now).await {
        Ok(applied) => applied,
        Err(error) => {
            release(&mut connection, &acquired, true).await;
            return Err(error);
        }
    };
    release(&mut connection, &acquired, true).await;
    Ok(serde_json::json!({
        "holdings": [{"holdingId": holding, "applied": applied}]
    })
    .to_string())
}

async fn apply(
    connection: &mut sqlx::PgConnection,
    profile: &Path,
    now: i64,
) -> Result<bool, &'static str> {
    let mut transaction = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .map_err(|_| "POSITION_GPO_PERSISTENCE_UNAVAILABLE")?;
    match drain(&mut transaction, profile, now).await {
        Ok(()) => transaction
            .commit()
            .await
            .map(|()| true)
            .map_err(|_| "POSITION_GPO_PERSISTENCE_UNAVAILABLE"),
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(code(error))
        }
    }
}

fn code(error: PgTransactionError<BusinessError>) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => "POSITION_GPO_PERSISTENCE_UNAVAILABLE",
    }
}

async fn drain(
    connection: &mut sqlx::PgConnection,
    profile: &Path,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>> {
    let mut directory = PgPositionGpoDirectory::new(profile, ReqwestConnector);
    let mut repository = PgPositionGpo::new(&mut *connection);
    drain_position_gpo_locked(&mut repository, &mut directory, MAX_CYCLE, now).await
}

async fn release(connection: &mut sqlx::PgConnection, acquired: &[String], catalog: bool) {
    for key in acquired.iter().rev() {
        let _ = sqlx::query("SELECT pg_advisory_unlock(hashtext($1))")
            .bind(key)
            .execute(&mut *connection)
            .await;
    }
    if catalog {
        let _: Result<bool, _> = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
            .bind(CATALOG_LOCK)
            .fetch_one(&mut *connection)
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PersistenceError;

    fn manifest() -> DatabaseManifest {
        DatabaseManifest {
            version: 1,
            databases: BTreeMap::from([
                ("acme-write".to_owned(), "postgres://acme".to_owned()),
                ("other-write".to_owned(), "postgres://other".to_owned()),
            ]),
            slots: vec![
                DatabaseManifestSlot {
                    id: "acme".to_owned(),
                    write: "acme-write".to_owned(),
                },
                DatabaseManifestSlot {
                    id: "other".to_owned(),
                    write: "unconfigured".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn holding_url_selects_exact_slot() {
        let manifest = manifest();
        assert_eq!(holding_url(&manifest, "acme"), Ok("postgres://acme"));
    }

    #[test]
    fn holding_url_rejects_unknown_holding() {
        let manifest = manifest();
        assert_eq!(
            holding_url(&manifest, "missing"),
            Err("POSITION_GPO_HOLDING_NOT_FOUND")
        );
        assert_eq!(
            holding_url(&manifest, ""),
            Err("POSITION_GPO_HOLDING_NOT_FOUND")
        );
    }

    #[test]
    fn code_preserves_business_error() {
        let error = PgTransactionError::Business(BusinessError::invalid(
            "POSITION_GPO_CONFLICT",
            "conflict",
        ));
        assert_eq!(code(error), "POSITION_GPO_CONFLICT");
    }

    #[test]
    fn code_collapses_persistence_error() {
        let error = PgTransactionError::Persistence(PersistenceError::new(
            "POSITION_GPO_TRANSACTION_REQUIRED",
        ));
        assert_eq!(code(error), "POSITION_GPO_PERSISTENCE_UNAVAILABLE");
    }

    #[test]
    fn holding_url_rejects_unconfigured_database() {
        let manifest = manifest();
        assert_eq!(
            holding_url(&manifest, "other"),
            Err("POSITION_GPO_DATABASE_NOT_CONFIGURED")
        );
    }
}
