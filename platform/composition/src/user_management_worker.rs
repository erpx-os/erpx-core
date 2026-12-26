//! Native user-management reconciliation worker.
//!
//! One bounded cycle for every Holding database in the reviewed jobs manifest
//! that owns an `um_attachments` row for the requested Company. The native
//! owner takes the Company advisory lock, rejects revoked/reviewed candidates,
//! invalidates ineligible access and proposes individually reviewed grants.
//! The TypeScript job process only spawns this worker; there is no TS fallback.
use erpx_identity_access_server::public::user_management::reconcile_management;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PersistenceError, PgTransactionError, PoolLimits, connect_pool,
};
use serde::Deserialize;
use sqlx::Connection;
use std::collections::{BTreeMap, BTreeSet};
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
    write: String,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

async fn open(url: &str) -> Result<DatabasePool, &'static str> {
    let config = DatabaseConfig::from_url(url).map_err(|_| "USER_MANAGEMENT_DATABASE_INVALID")?;
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "USER_MANAGEMENT_DATABASE_UNAVAILABLE")
}

fn manifest(path: &Path) -> Result<DatabaseManifest, &'static str> {
    let document =
        std::fs::read_to_string(path).map_err(|_| "USER_MANAGEMENT_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest =
        serde_json::from_str(&document).map_err(|_| "USER_MANAGEMENT_MANIFEST_INVALID")?;
    if manifest.version != 1 {
        return Err("USER_MANAGEMENT_MANIFEST_VERSION");
    }
    Ok(manifest)
}

const ATTEMPTS: usize = 3;

fn require_company(company: &str) -> Result<(), &'static str> {
    if company.trim().is_empty() || company != company.trim() {
        Err("USER_MANAGEMENT_COMPANY_REQUIRED")
    } else {
        Ok(())
    }
}

fn scope_note(company: &str, write: &str) -> Option<String> {
    require_company(company)
        .err()
        .map(|code| format!("{code}@{write}"))
}

fn note(first: &mut Option<String>, error: String) {
    if first.is_none() {
        *first = Some(error);
    }
}

fn retryable<E>(error: &PgTransactionError<E>) -> bool {
    matches!(error, PgTransactionError::Persistence(persistence) if persistence.retryable())
}

fn writes(manifest: &DatabaseManifest) -> BTreeSet<&str> {
    manifest
        .slots
        .iter()
        .map(|slot| slot.write.as_str())
        .collect()
}

/// CLI entry: `user-management-worker --once --database-manifest <path>
/// --company <id>`. The manifest is the reviewed jobs-role manifest already
/// used by the TypeScript job process.
pub async fn run_once_file(path: &Path, company: &str) -> Result<String, String> {
    require_company(company).map_err(|code| code.to_owned())?;
    let manifest = manifest(path).map_err(|code| code.to_owned())?;
    let mut applied = Vec::new();
    let mut first: Option<String> = None;
    for write in writes(&manifest) {
        let Some(url) = manifest.databases.get(write) else {
            note(
                &mut first,
                format!("USER_MANAGEMENT_DATABASE_NOT_CONFIGURED@{write}"),
            );
            continue;
        };
        let pool = match open(url).await {
            Ok(pool) => pool,
            Err(code) => {
                note(&mut first, format!("{code}@{write}"));
                continue;
            }
        };
        let outcome = reconcile_company(&pool, company, now()).await;
        pool.close().await;
        match outcome {
            Ok(true) => applied.push(write.to_owned()),
            Ok(false) => {}
            Err(code) => note(&mut first, format!("{code}@{write}")),
        }
    }
    if let Some(error) = first {
        return Err(error);
    }
    Ok(serde_json::json!({
        "companies": if applied.is_empty() {
            Vec::<serde_json::Value>::new()
        } else {
            vec![serde_json::json!({
                "companyId": company,
                "databases": applied,
            })]
        }
    })
    .to_string())
}

/// Native jobs entry: reconcile every Company that owns a policy attachment in
/// every reviewed Holding. The TypeScript worker used to enumerate
/// `um_attachments` and spawn one CLI process per Company; this keeps the same
/// bounded per-Holding scan without the extra processes.
pub async fn run_all_file(path: &Path) -> Result<String, String> {
    let manifest = manifest(path).map_err(|code| code.to_owned())?;
    let mut companies = Vec::new();
    let mut first: Option<String> = None;
    for write in writes(&manifest) {
        let Some(url) = manifest.databases.get(write) else {
            note(
                &mut first,
                format!("USER_MANAGEMENT_DATABASE_NOT_CONFIGURED@{write}"),
            );
            continue;
        };
        let pool = match open(url).await {
            Ok(pool) => pool,
            Err(code) => {
                note(&mut first, format!("{code}@{write}"));
                continue;
            }
        };
        let found: Result<Vec<String>, &'static str> = sqlx::query_scalar(
            "SELECT DISTINCT company_id FROM um_attachments ORDER BY company_id",
        )
        .fetch_all(pool.raw())
        .await
        .map_err(|_| "USER_MANAGEMENT_PERSISTENCE_UNAVAILABLE");
        let found = match found {
            Ok(found) => found,
            Err(code) => {
                note(&mut first, format!("{code}@{write}"));
                pool.close().await;
                continue;
            }
        };
        for company in found {
            if let Some(code) = scope_note(&company, write) {
                note(&mut first, code);
                continue;
            }
            match reconcile_company(&pool, &company, now()).await {
                Ok(true) => companies.push(serde_json::json!({
                    "companyId": company,
                    "database": write,
                })),
                Ok(false) => {}
                Err(code) => note(&mut first, format!("{code}@{write}/{company}")),
            }
        }
        pool.close().await;
    }
    if let Some(error) = first {
        return Err(error);
    }
    Ok(serde_json::json!({"companies": companies}).to_string())
}

async fn reconcile_company(
    pool: &DatabasePool,
    company: &str,
    now: i64,
) -> Result<bool, &'static str> {
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| "USER_MANAGEMENT_DATABASE_UNAVAILABLE")?;
    let relevant: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM um_attachments WHERE company_id=$1 LIMIT 1")
            .bind(company)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| "USER_MANAGEMENT_PERSISTENCE_UNAVAILABLE")?;
    if relevant.is_none() {
        return Ok(false);
    }
    for attempt in 0..ATTEMPTS {
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .map_err(|_| "USER_MANAGEMENT_PERSISTENCE_UNAVAILABLE")?;
        match reconcile_management(&mut *tx, company, now).await {
            Ok(()) => match tx.commit().await {
                Ok(()) => return Ok(true),
                Err(error) => {
                    let retry = PersistenceError::from(error).retryable() && attempt + 1 < ATTEMPTS;
                    if !retry {
                        return Err("USER_MANAGEMENT_PERSISTENCE_UNAVAILABLE");
                    }
                }
            },
            Err(error) => {
                let retry = retryable(&error) && attempt + 1 < ATTEMPTS;
                let code = match error {
                    PgTransactionError::Business(error) => error.code,
                    PgTransactionError::Persistence(_) => "USER_MANAGEMENT_PERSISTENCE_UNAVAILABLE",
                };
                let _ = tx.rollback().await;
                if !retry {
                    return Err(code);
                }
            }
        }
    }
    Err("USER_MANAGEMENT_PERSISTENCE_UNAVAILABLE")
}

#[cfg(test)]
mod tests {
    use super::{PersistenceError, PgTransactionError, require_company, retryable, scope_note};

    #[test]
    fn company_scope_is_required() {
        assert_eq!(require_company(""), Err("USER_MANAGEMENT_COMPANY_REQUIRED"));
        assert_eq!(require_company("  "), Err("USER_MANAGEMENT_COMPANY_REQUIRED"));
        assert_eq!(require_company(" c001"), Err("USER_MANAGEMENT_COMPANY_REQUIRED"));
        assert_eq!(require_company("c001 "), Err("USER_MANAGEMENT_COMPANY_REQUIRED"));
        assert_eq!(require_company(" c001 "), Err("USER_MANAGEMENT_COMPANY_REQUIRED"));
        assert_eq!(require_company("c001"), Ok(()));
    }

    #[test]
    fn run_all_scope_is_required_and_reported() {
        assert_eq!(
            scope_note("", "w1"),
            Some("USER_MANAGEMENT_COMPANY_REQUIRED@w1".to_owned())
        );
        assert_eq!(
            scope_note(" c001", "w1"),
            Some("USER_MANAGEMENT_COMPANY_REQUIRED@w1".to_owned())
        );
        assert_eq!(scope_note("c001", "w1"), None);
    }

    #[test]
    fn only_serialization_and_deadlock_retry() {
        let serial = PgTransactionError::<&str>::Persistence(
            PersistenceError::serialization_failure("TEST_SER"),
        );
        assert!(retryable(&serial));
        let plain = PgTransactionError::<&str>::Persistence(PersistenceError::new("TEST_DOWN"));
        assert!(!retryable(&plain));
        let business = PgTransactionError::<&str>::Business("TEST_BIZ");
        assert!(!retryable(&business));
    }
}
