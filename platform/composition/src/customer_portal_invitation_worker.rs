//! Native Customer Portal invitation delivery worker.
//!
//! One bounded cycle per exact Holding database: the owner recovers interrupted
//! invitations, claims one due invitation under a 30 s lease, re-proves its
//! approved binding/order source and purchase entitlement, reproduces the
//! signed token against the stored digest and sends the private enrollment
//! link through the single reviewed email port. The retained TypeScript job
//! process must invoke this worker and fails closed without it.
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_customer_authority_server::public::portal_invitation_delivery::{
    InvitationClaims, PgPortalInvitationDelivery, PortalInvitationEmailPort,
    ResendPortalInvitationEmail, SandboxPortalInvitationEmail, UnconfiguredPortalInvitationEmail,
    deliver_one, require_invitation_token, resolve_account_origin,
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

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// `NODE_ENV` selects the retained development `TRUE` feature predicate.
pub fn production() -> bool {
    std::env::var("NODE_ENV").ok().as_deref() == Some("production")
}

/// Development-only package enforcement, independently reversible.
pub fn package_enforcement_mode() -> Result<PackageEnforcementMode, &'static str> {
    enforcement_mode(
        std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").ok().as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

fn enforcement_mode(
    raw: Option<&str>,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, &'static str> {
    match raw.unwrap_or("disabled") {
        "disabled" => Ok(PackageEnforcementMode::Disabled),
        "shadow" => Ok(PackageEnforcementMode::Shadow),
        "enforced" => {
            if environment != Some("local") {
                return Err("PACKAGE_ENFORCEMENT_ENVIRONMENT");
            }
            Ok(PackageEnforcementMode::Enforced)
        }
        _ => Err("PACKAGE_ENFORCEMENT_CONFIGURATION"),
    }
}

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Exact Account origin for enrollment links, resolved from the reviewed
/// product-routing inputs only.
pub fn account_origin() -> Option<String> {
    if let Some(origin) = oasis_account_origin(
        variable("ERPX_PRODUCT_ROUTING").as_deref(),
        variable("ERPX_PRODUCT_SSO").as_deref(),
        variable("ERPX_HOLDING_ROUTING").as_deref(),
        variable("ERPX_OASIS_DEMO_STAGING").as_deref(),
        variable("ERPX_ENVIRONMENT").as_deref(),
        variable("ERPX_PRODUCT_ENVIRONMENT").as_deref(),
    ) {
        return Some(origin);
    }
    let legacy = variable("BETTER_AUTH_URL");
    let holding_routing = variable("ERPX_HOLDING_ROUTING").as_deref() == Some("enabled")
        && variable("ERPX_ENVIRONMENT").as_deref() == Some("local")
        && variable("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("development");
    let contributor = variable("NODE_ENV").as_deref() == Some("development")
        && variable("NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE").as_deref()
            == Some("container-localhost");
    resolve_account_origin(
        variable("ERPX_PRODUCT_ROUTING").as_deref() == Some("enabled"),
        variable("ERPX_PRODUCT_SSO").as_deref() == Some("enabled"),
        variable("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("development"),
        variable("ERPX_ENVIRONMENT").as_deref() == Some("local"),
        holding_routing,
        contributor,
        legacy.as_deref(),
    )
}

fn oasis_account_origin(
    product_routing: Option<&str>,
    product_sso: Option<&str>,
    holding_routing: Option<&str>,
    oasis_demo_staging: Option<&str>,
    environment: Option<&str>,
    product_environment: Option<&str>,
) -> Option<String> {
    if product_routing == Some("enabled")
        && product_sso == Some("enabled")
        && holding_routing == Some("enabled")
        && oasis_demo_staging == Some("1")
        && environment == Some("staging")
        && product_environment == Some("staging")
    {
        Some("https://account-oasisdreamhouse-demo.jesadakorn.com".to_owned())
    } else {
        None
    }
}

/// One reviewed email port. Sandbox mode keeps the retained sensitive receipt
/// proof in the Control database; live mode requires the exact provider pair.
pub fn email_port(control: Option<DatabasePool>) -> Box<dyn PortalInvitationEmailPort> {
    if variable("ERPX_EMAIL_ADAPTER").as_deref() == Some("sandbox") {
        return Box::new(SandboxPortalInvitationEmail::new(
            control,
            variable("BETTER_AUTH_SECRET"),
            variable("ERPX_ENVIRONMENT").as_deref() == Some("production"),
        ));
    }
    match (variable("RESEND_FROM"), variable("RESEND_API_KEY")) {
        (Some(from), Some(key)) => match ResendPortalInvitationEmail::new(from, key) {
            Ok(port) => Box::new(port),
            Err(_) => Box::new(UnconfiguredPortalInvitationEmail),
        },
        _ => Box::new(UnconfiguredPortalInvitationEmail),
    }
}

fn signer(
    secret: Option<String>,
) -> impl Fn(&InvitationClaims, &str) -> Result<String, BusinessError> {
    move |claims, stored_hash| require_invitation_token(secret.as_deref(), claims, stored_hash)
}

/// One bounded cycle for one already-opened Holding database.
pub async fn run_once(
    pool: DatabasePool,
    control: Option<DatabasePool>,
    mode: PackageEnforcementMode,
    production: bool,
    account_origin: Option<String>,
    now: i64,
) -> Result<bool, PgTransactionError<BusinessError>> {
    let unit = PgPortalInvitationDelivery::new(pool, mode, production);
    let email = email_port(control);
    let sign = signer(variable("BETTER_AUTH_SECRET"));
    deliver_one(
        &unit,
        email.as_ref(),
        &sign,
        account_origin.as_deref(),
        &uuid::Uuid::new_v4().to_string(),
        now,
    )
    .await
}

fn holding_url<'a>(manifest: &'a DatabaseManifest, holding: &str) -> Result<&'a str, &'static str> {
    let slot = manifest
        .slots
        .iter()
        .find(|slot| slot.id == holding)
        .ok_or("CUSTOMER_PORTAL_INVITATION_HOLDING_NOT_FOUND")?;
    manifest
        .databases
        .get(&slot.write)
        .map(String::as_str)
        .ok_or("CUSTOMER_PORTAL_INVITATION_DATABASE_NOT_CONFIGURED")
}

fn resolve_target<'a>(
    manifest: &'a DatabaseManifest,
    holding: &str,
    raw: Option<&str>,
    environment: Option<&str>,
) -> Result<(&'a str, PackageEnforcementMode), &'static str> {
    if manifest.version != 1 {
        return Err("CUSTOMER_PORTAL_INVITATION_MANIFEST_VERSION");
    }
    let url = holding_url(manifest, holding)?;
    let mode = enforcement_mode(raw, environment)?;
    Ok((url, mode))
}

async fn open(url: &str) -> Result<DatabasePool, &'static str> {
    let config =
        DatabaseConfig::from_url(url).map_err(|_| "CUSTOMER_PORTAL_INVITATION_DATABASE_INVALID")?;
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "CUSTOMER_PORTAL_INVITATION_DATABASE_UNAVAILABLE")
}

/// CLI entry: `customer-portal-invitation-worker --once --database-manifest
/// <path> --holding <id>`. The manifest is the same reviewed jobs-role manifest
/// the TypeScript job process already uses.
pub async fn run_once_file(path: &Path, holding: &str) -> Result<String, &'static str> {
    let document = std::fs::read_to_string(path)
        .map_err(|_| "CUSTOMER_PORTAL_INVITATION_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest = serde_json::from_str(&document)
        .map_err(|_| "CUSTOMER_PORTAL_INVITATION_MANIFEST_INVALID")?;
    let (url, mode) = resolve_target(
        &manifest,
        holding,
        std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").ok().as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )?;
    let pool = open(url).await?;
    let control = match manifest.databases.get("CONTROL_DB") {
        Some(url) => open(url).await.ok(),
        None => None,
    };
    let result = run_once(
        pool.clone(),
        control.clone(),
        mode,
        production(),
        account_origin(),
        now(),
    )
    .await;
    pool.close().await;
    if let Some(control) = control {
        control.close().await;
    }
    match result {
        Ok(delivered) => Ok(serde_json::json!({
            "holdings": [{
                "holdingId": holding,
                "delivered": delivered,
            }]
        })
        .to_string()),
        Err(PgTransactionError::Business(error)) => Err(error.code),
        Err(PgTransactionError::Persistence(_)) => {
            Err("CUSTOMER_PORTAL_INVITATION_PERSISTENCE_UNAVAILABLE")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> DatabaseManifest {
        serde_json::from_str(
            r#"{"version":1,"databases":{"db1":"not-a-url"},"slots":[{"id":"h001","write":"db1"}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn holding_scope_must_exist_in_manifest() {
        let manifest = manifest();
        assert_eq!(holding_url(&manifest, "h001"), Ok("not-a-url"));
        assert_eq!(
            holding_url(&manifest, "h999"),
            Err("CUSTOMER_PORTAL_INVITATION_HOLDING_NOT_FOUND")
        );
        assert_eq!(
            holding_url(&manifest, ""),
            Err("CUSTOMER_PORTAL_INVITATION_HOLDING_NOT_FOUND")
        );
        let orphan: DatabaseManifest = serde_json::from_str(
            r#"{"version":1,"databases":{},"slots":[{"id":"h001","write":"db1"}]}"#,
        )
        .unwrap();
        assert_eq!(
            holding_url(&orphan, "h001"),
            Err("CUSTOMER_PORTAL_INVITATION_DATABASE_NOT_CONFIGURED")
        );
    }

    #[test]
    fn enforcement_mode_maps_raw_values() {
        assert_eq!(
            enforcement_mode(None, None),
            Ok(PackageEnforcementMode::Disabled)
        );
        assert_eq!(
            enforcement_mode(Some("disabled"), None),
            Ok(PackageEnforcementMode::Disabled)
        );
        assert_eq!(
            enforcement_mode(Some("shadow"), None),
            Ok(PackageEnforcementMode::Shadow)
        );
        assert_eq!(
            enforcement_mode(Some("enforced"), Some("local")),
            Ok(PackageEnforcementMode::Enforced)
        );
        assert_eq!(
            enforcement_mode(Some("enforced"), Some("staging")),
            Err("PACKAGE_ENFORCEMENT_ENVIRONMENT")
        );
        assert_eq!(
            enforcement_mode(Some("enforced"), None),
            Err("PACKAGE_ENFORCEMENT_ENVIRONMENT")
        );
        assert_eq!(
            enforcement_mode(Some(""), Some("local")),
            Err("PACKAGE_ENFORCEMENT_CONFIGURATION")
        );
        assert_eq!(
            enforcement_mode(Some("bogus"), Some("local")),
            Err("PACKAGE_ENFORCEMENT_CONFIGURATION")
        );
    }

    #[test]
    fn invalid_enforcement_fails_before_any_pool_opens() {
        let manifest = manifest();
        assert_eq!(
            resolve_target(&manifest, "h001", Some("bogus"), Some("local")),
            Err("PACKAGE_ENFORCEMENT_CONFIGURATION")
        );
        assert_eq!(
            resolve_target(&manifest, "h001", None, None),
            Ok(("not-a-url", PackageEnforcementMode::Disabled))
        );
    }

    #[test]
    fn holding_errors_win_over_invalid_enforcement() {
        let manifest = manifest();
        assert_eq!(
            resolve_target(&manifest, "h999", Some("bogus"), Some("local")),
            Err("CUSTOMER_PORTAL_INVITATION_HOLDING_NOT_FOUND")
        );
        assert_eq!(
            resolve_target(&manifest, "h999", Some("enforced"), Some("staging")),
            Err("CUSTOMER_PORTAL_INVITATION_HOLDING_NOT_FOUND")
        );
        let orphan: DatabaseManifest = serde_json::from_str(
            r#"{"version":1,"databases":{},"slots":[{"id":"h001","write":"db1"}]}"#,
        )
        .unwrap();
        assert_eq!(
            resolve_target(&orphan, "h001", Some("bogus"), Some("local")),
            Err("CUSTOMER_PORTAL_INVITATION_DATABASE_NOT_CONFIGURED")
        );
    }

    #[test]
    fn oasis_account_origin_requires_complete_staging_profile() {
        assert_eq!(
            oasis_account_origin(
                Some("enabled"),
                Some("enabled"),
                Some("enabled"),
                Some("1"),
                Some("staging"),
                Some("staging"),
            ),
            Some("https://account-oasisdreamhouse-demo.jesadakorn.com".to_owned())
        );
        for args in [
            ("disabled", "enabled", "enabled", "1", "staging", "staging"),
            ("enabled", "disabled", "enabled", "1", "staging", "staging"),
            ("enabled", "enabled", "disabled", "1", "staging", "staging"),
            ("enabled", "enabled", "enabled", "0", "staging", "staging"),
            ("enabled", "enabled", "enabled", "1", "local", "staging"),
            ("enabled", "enabled", "enabled", "1", "staging", "development"),
            ("enabled", "enabled", "enabled", "true", "staging", "staging"),
        ] {
            assert_eq!(
                oasis_account_origin(
                    Some(args.0),
                    Some(args.1),
                    Some(args.2),
                    Some(args.3),
                    Some(args.4),
                    Some(args.5),
                ),
                None
            );
        }
        assert_eq!(
            oasis_account_origin(None, None, None, None, None, None),
            None
        );
    }
}
