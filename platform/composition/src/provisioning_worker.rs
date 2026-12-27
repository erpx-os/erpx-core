use erpx_identity_access_server::public::account_security::MFA_FRESH_MS;
use erpx_identity_access_server::public::technology_postgres::{
    ProvisioningFreshness, ProvisioningFuture, drain_provisioning,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

struct ControlFreshness {
    control: Option<DatabasePool>,
}

impl ProvisioningFreshness for ControlFreshness {
    fn fresh<'a>(
        &'a self,
        user_id: &'a str,
        session_id: &'a str,
        now: i64,
    ) -> ProvisioningFuture<'a, bool> {
        Box::pin(async move {
            let Some(control) = &self.control else {
                return Ok(false);
            };
            let Ok(mut connection) = control.raw().acquire().await else {
                return Ok(false);
            };
            let fresh: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM iam_mfa_sessions f JOIN iam_mfa m ON m.user_id=f.user_id AND m.enabled=true JOIN session s ON s.id=f.session_id AND s.\"userId\"=f.user_id WHERE f.user_id=$1 AND f.session_id=$2 AND f.verified_at>$3 AND s.\"expiresAt\"::timestamptz>to_timestamp($4::double precision/1000.0))",
            )
            .bind(user_id)
            .bind(session_id)
            .bind(now - MFA_FRESH_MS)
            .bind(now as f64)
            .fetch_one(&mut *connection)
            .await
            .unwrap_or(false);
            Ok(fresh)
        })
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn holding_url<'a>(
    manifest: &'a DatabaseManifest,
    holding: &str,
) -> Result<&'a str, &'static str> {
    let slot = manifest
        .slots
        .iter()
        .find(|slot| slot.id == holding)
        .ok_or("PROVISIONING_HOLDING_NOT_FOUND")?;
    manifest
        .databases
        .get(&slot.write)
        .map(String::as_str)
        .ok_or("PROVISIONING_DATABASE_NOT_CONFIGURED")
}

async fn open(url: &str) -> Result<DatabasePool, &'static str> {
    let config = DatabaseConfig::from_url(url).map_err(|_| "PROVISIONING_DATABASE_INVALID")?;
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "PROVISIONING_DATABASE_UNAVAILABLE")
}

fn code(error: PgTransactionError<BusinessError>) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => "PROVISIONING_DATABASE_UNAVAILABLE",
    }
}

pub async fn run_once_file(path: &Path, holding: &str) -> Result<String, &'static str> {
    let document =
        std::fs::read_to_string(path).map_err(|_| "PROVISIONING_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest =
        serde_json::from_str(&document).map_err(|_| "PROVISIONING_MANIFEST_INVALID")?;
    if manifest.version != 1 {
        return Err("PROVISIONING_MANIFEST_VERSION");
    }
    let url = holding_url(&manifest, holding)?;
    let pool = open(url).await?;
    let control = match manifest.databases.get("CONTROL_DB") {
        Some(control_url) => open(control_url).await.ok(),
        None => None,
    };
    let outcome = run_once(&pool, control, holding, now()).await;
    pool.close().await;
    outcome
}

async fn run_once(
    pool: &DatabasePool,
    control: Option<DatabasePool>,
    holding: &str,
    now: i64,
) -> Result<String, &'static str> {
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| "PROVISIONING_DATABASE_UNAVAILABLE")?;
    let freshness = ControlFreshness {
        control: control.clone(),
    };
    let outcome =
        drain_provisioning(&mut connection, &freshness, &|| uuid::Uuid::new_v4().to_string(), now)
            .await;
    if let Some(control) = control {
        control.close().await;
    }
    let completed = outcome.map_err(code)?;
    Ok(
        serde_json::json!({"holdings": [{"holdingId": holding, "completed": completed}]})
            .to_string(),
    )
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
            Err("PROVISIONING_HOLDING_NOT_FOUND")
        );
        assert_eq!(
            holding_url(&manifest, ""),
            Err("PROVISIONING_HOLDING_NOT_FOUND")
        );
    }

    #[test]
    fn holding_url_rejects_unconfigured_database() {
        let manifest = manifest();
        assert_eq!(
            holding_url(&manifest, "other"),
            Err("PROVISIONING_DATABASE_NOT_CONFIGURED")
        );
    }

    #[test]
    fn code_preserves_business_error() {
        let error = PgTransactionError::Business(BusinessError::invalid(
            "PROVISIONING_CONFLICT",
            "conflict",
        ));
        assert_eq!(code(error), "PROVISIONING_CONFLICT");
    }

    #[test]
    fn code_collapses_persistence_error() {
        let error = PgTransactionError::Persistence(PersistenceError::new(
            "PROVISIONING_TRANSACTION_REQUIRED",
        ));
        assert_eq!(code(error), "PROVISIONING_DATABASE_UNAVAILABLE");
    }
}
