//! Native Sales customer-notice delivery worker.
//!
//! One bounded cycle per exact Holding database: the owner claims a due notice,
//! commits its durable attempt, dispatches one provider message and commits the
//! terminal state. The worker is the only delivery writer; the retained
//! TypeScript job process must invoke it and fails closed without it.
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::BusinessError;
use erpx_sales_server::public::sales_notification_execution::{
    DispatchOutcome, DispatchPlan, EmailDispatchPort, ExecutionFuture, OutboundEmail,
    PgNotificationExecution, ResendEmailDispatch, UnconfiguredEmailDispatch, deliver_notification,
    drain_notifications,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_CYCLE: usize = 10;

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

/// `NODE_ENV` selects the retained development `TRUE` release predicate.
pub fn production() -> bool {
    std::env::var("NODE_ENV").ok().as_deref() == Some("production")
}

/// Development-only package enforcement, independently reversible. Any other
/// environment refuses to enable it exactly like the retained boundary.
pub fn package_enforcement_mode() -> Result<PackageEnforcementMode, &'static str> {
    match std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned())
        .as_str()
    {
        "disabled" => Ok(PackageEnforcementMode::Disabled),
        "shadow" => Ok(PackageEnforcementMode::Shadow),
        "enforced" => {
            if std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local") {
                return Err("PACKAGE_ENFORCEMENT_ENVIRONMENT");
            }
            Ok(PackageEnforcementMode::Enforced)
        }
        _ => Err("PACKAGE_ENFORCEMENT_CONFIGURATION"),
    }
}

/// One reviewed provider port. Missing credentials stay explicit.
pub enum CustomerEmailDispatch {
    Resend(ResendEmailDispatch),
    Unconfigured(UnconfiguredEmailDispatch),
}

impl CustomerEmailDispatch {
    pub fn from_environment() -> Self {
        match ResendEmailDispatch::from_environment() {
            Some(dispatch) => Self::Resend(dispatch),
            None => Self::Unconfigured(UnconfiguredEmailDispatch),
        }
    }

    pub fn provider(&self) -> &'static str {
        match self {
            Self::Resend(_) => "resend",
            Self::Unconfigured(_) => "unconfigured",
        }
    }
}

impl EmailDispatchPort for CustomerEmailDispatch {
    fn prepare(&self, plan: DispatchPlan) -> Result<(), BusinessError> {
        match self {
            Self::Resend(dispatch) => dispatch.prepare(plan),
            Self::Unconfigured(dispatch) => dispatch.prepare(plan),
        }
    }

    fn dispatch<'a>(
        &'a self,
        email: OutboundEmail<'a>,
    ) -> ExecutionFuture<'a, DispatchOutcome, BusinessError> {
        match self {
            Self::Resend(dispatch) => dispatch.dispatch(email),
            Self::Unconfigured(dispatch) => dispatch.dispatch(email),
        }
    }
}

/// One bounded drain for one already-opened Holding database.
pub async fn run_once(
    pool: DatabasePool,
    mode: PackageEnforcementMode,
    production: bool,
    dispatch: Arc<dyn EmailDispatchPort>,
    now: i64,
) -> Result<u32, PgTransactionError<BusinessError>> {
    let unit = PgNotificationExecution::new(pool, mode, production);
    drain_notifications(&unit, dispatch, now, MAX_CYCLE).await
}

/// Deliver one exact immutable notice on an already-opened Holding pool. The
/// workflow projection handler calls this before acknowledging the durable
/// `commerce.customer-notification.queue`/`.retry` event. The owner keeps the
/// claim, authority and terminal rules; an unclaimable notice is a no-op.
pub async fn deliver_notification_now(
    pool: DatabasePool,
    notification_id: &str,
    now: i64,
) -> Result<bool, &'static str> {
    let mode = package_enforcement_mode()?;
    let dispatch: Arc<dyn EmailDispatchPort> = Arc::new(CustomerEmailDispatch::from_environment());
    let unit = PgNotificationExecution::new(pool, mode, production());
    match deliver_notification(&unit, dispatch, notification_id, now).await {
        Ok(delivered) => Ok(delivered.is_some()),
        Err(PgTransactionError::Business(error)) => Err(error.code),
        Err(PgTransactionError::Persistence(_)) => {
            Err("SALES_NOTIFICATION_PERSISTENCE_UNAVAILABLE")
        }
    }
}

fn resolve_owner<'a>(
    owners: &'a [String],
    scan_error: Option<&'static str>,
) -> Result<&'a str, &'static str> {
    match owners {
        [owner] => Ok(owner),
        [] => Err(scan_error.unwrap_or("SALES_NOTIFICATION_NOT_FOUND")),
        _ => Err("SALES_NOTIFICATION_AMBIGUOUS"),
    }
}

fn validate_slots(slots: &[DatabaseManifestSlot]) -> Result<(), &'static str> {
    let mut seen = std::collections::BTreeSet::new();
    for slot in slots {
        if !seen.insert(slot.id.as_str()) {
            return Err("SALES_NOTIFICATION_AMBIGUOUS");
        }
    }
    Ok(())
}

/// CLI entry for one exact workflow notice: `--notification <id>` scans the
/// reviewed manifest for the Holding that owns this immutable notice. It opens
/// one Holding write binding at a time and never guesses between databases.
pub async fn run_once_notification_file(
    path: &Path,
    notification_id: &str,
) -> Result<String, &'static str> {
    if notification_id.trim().is_empty() || notification_id.len() > 256 {
        return Err("SALES_NOTIFICATION_ID_INVALID");
    }
    let document =
        std::fs::read_to_string(path).map_err(|_| "SALES_NOTIFICATION_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest =
        serde_json::from_str(&document).map_err(|_| "SALES_NOTIFICATION_MANIFEST_INVALID")?;
    if manifest.version != 1 {
        return Err("SALES_NOTIFICATION_MANIFEST_VERSION");
    }
    validate_slots(&manifest.slots)?;
    let mut owners: Vec<String> = Vec::new();
    let mut scan_error: Option<&'static str> = None;
    for slot in &manifest.slots {
        let Some(url) = manifest.databases.get(&slot.write) else {
            let _ = scan_error.get_or_insert("SALES_NOTIFICATION_DATABASE_NOT_CONFIGURED");
            continue;
        };
        let config = match DatabaseConfig::from_url(url) {
            Ok(config) => config,
            Err(_) => {
                let _ = scan_error.get_or_insert("SALES_NOTIFICATION_DATABASE_INVALID");
                continue;
            }
        };
        let pool = match connect_pool(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        {
            Ok(pool) => pool,
            Err(_) => {
                let _ = scan_error.get_or_insert("SALES_NOTIFICATION_DATABASE_UNAVAILABLE");
                continue;
            }
        };
        let found: Result<Option<String>, sqlx::Error> = sqlx::query_scalar(
            "SELECT company_id FROM commerce_customer_notifications WHERE id=$1",
        )
        .bind(notification_id)
        .fetch_optional(pool.raw())
        .await;
        pool.close().await;
        match found {
            Ok(Some(_)) => owners.push(slot.id.clone()),
            Ok(None) => {}
            Err(_) => {
                let _ = scan_error.get_or_insert("SALES_NOTIFICATION_PERSISTENCE_UNAVAILABLE");
            }
        }
    }
    let holding = resolve_owner(&owners, scan_error)?.to_owned();
    let url = holding_url(&manifest, &holding)?;
    let config =
        DatabaseConfig::from_url(url).map_err(|_| "SALES_NOTIFICATION_DATABASE_INVALID")?;
    let pool = connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "SALES_NOTIFICATION_DATABASE_UNAVAILABLE")?;
    let delivered = deliver_notification_now(pool.clone(), notification_id, now()).await;
    pool.close().await;
    let delivered = delivered?;
    Ok(serde_json::json!({
        "holdings": [{
            "holdingId": holding,
            "delivered": delivered,
        }]
    })
    .to_string())
}

fn holding_url<'a>(manifest: &'a DatabaseManifest, holding: &str) -> Result<&'a str, &'static str> {
    let mut slots = manifest
        .slots
        .iter()
        .filter(|slot| slot.id == holding);
    let slot = slots
        .next()
        .ok_or("SALES_NOTIFICATION_HOLDING_NOT_FOUND")?;
    if slots.next().is_some() {
        return Err("SALES_NOTIFICATION_AMBIGUOUS");
    }
    manifest
        .databases
        .get(&slot.write)
        .map(String::as_str)
        .ok_or("SALES_NOTIFICATION_DATABASE_NOT_CONFIGURED")
}

/// CLI entry: `sales-notification-worker --once --database-manifest <path>
/// --holding <id>`. The manifest is the same reviewed jobs-role manifest the
/// TypeScript job process already uses; this worker opens only the exact
/// Holding write binding.
pub async fn run_once_file(path: &Path, holding: &str) -> Result<String, &'static str> {
    let document =
        std::fs::read_to_string(path).map_err(|_| "SALES_NOTIFICATION_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest =
        serde_json::from_str(&document).map_err(|_| "SALES_NOTIFICATION_MANIFEST_INVALID")?;
    if manifest.version != 1 {
        return Err("SALES_NOTIFICATION_MANIFEST_VERSION");
    }
    let url = holding_url(&manifest, holding)?;
    let config =
        DatabaseConfig::from_url(url).map_err(|_| "SALES_NOTIFICATION_DATABASE_INVALID")?;
    let pool = connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "SALES_NOTIFICATION_DATABASE_UNAVAILABLE")?;
    let mode = package_enforcement_mode()?;
    let dispatch = CustomerEmailDispatch::from_environment();
    let provider = dispatch.provider();
    let result = run_once(pool.clone(), mode, production(), Arc::new(dispatch), now()).await;
    pool.close().await;
    match result {
        Ok(delivered) => Ok(serde_json::json!({
            "holdings": [{
                "holdingId": holding,
                "delivered": delivered,
                "provider": provider,
            }]
        })
        .to_string()),
        Err(PgTransactionError::Business(error)) => Err(error.code),
        Err(PgTransactionError::Persistence(_)) => {
            Err("SALES_NOTIFICATION_PERSISTENCE_UNAVAILABLE")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DatabaseManifestSlot, resolve_owner, validate_slots};

    #[test]
    fn resolve_owner_requires_exactly_one_owner() {
        assert_eq!(resolve_owner(&["h001".to_owned()], None), Ok("h001"));
        assert_eq!(resolve_owner(&[], None), Err("SALES_NOTIFICATION_NOT_FOUND"));
        assert_eq!(
            resolve_owner(&["h001".to_owned(), "h002".to_owned()], None),
            Err("SALES_NOTIFICATION_AMBIGUOUS")
        );
    }

    #[test]
    fn resolve_owner_tolerates_unrelated_scan_failure() {
        assert_eq!(
            resolve_owner(
                &["h001".to_owned()],
                Some("SALES_NOTIFICATION_DATABASE_UNAVAILABLE")
            ),
            Ok("h001")
        );
        assert_eq!(
            resolve_owner(&[], Some("SALES_NOTIFICATION_DATABASE_UNAVAILABLE")),
            Err("SALES_NOTIFICATION_DATABASE_UNAVAILABLE")
        );
        assert_eq!(
            resolve_owner(
                &["h001".to_owned(), "h002".to_owned()],
                Some("SALES_NOTIFICATION_DATABASE_UNAVAILABLE")
            ),
            Err("SALES_NOTIFICATION_AMBIGUOUS")
        );
    }

    #[test]
    fn validate_slots_rejects_duplicate_slot_id() {
        let slots = vec![
            DatabaseManifestSlot {
                id: "h001".to_owned(),
                write: "h001-write".to_owned(),
            },
            DatabaseManifestSlot {
                id: "h001".to_owned(),
                write: "other-write".to_owned(),
            },
        ];
        assert_eq!(
            validate_slots(&slots),
            Err("SALES_NOTIFICATION_AMBIGUOUS")
        );
        let distinct = vec![
            DatabaseManifestSlot {
                id: "h001".to_owned(),
                write: "h001-write".to_owned(),
            },
            DatabaseManifestSlot {
                id: "h002".to_owned(),
                write: "h002-write".to_owned(),
            },
        ];
        assert_eq!(validate_slots(&distinct), Ok(()));
    }
}
