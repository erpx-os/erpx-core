use erpx_platform_shared_server::edge_identity::EdgeKey;
use std::{net::SocketAddr, process::ExitCode, sync::Arc};

const DEFAULT_ADDRESS: &str = "127.0.0.1:3310";

fn address() -> Result<SocketAddr, String> {
    let value = std::env::var("ERPX_EDGE_ADDR")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_ADDRESS.to_owned());
    let address: SocketAddr = value
        .parse()
        .map_err(|error| format!("invalid ERPX_EDGE_ADDR: {error}"))?;
    if !address.ip().is_loopback() {
        return Err("ERPX_EDGE_ADDR must be loopback".to_owned());
    }
    if matches!(
        address.port(),
        3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080
    ) {
        return Err("ERPX_EDGE_ADDR uses a reserved port".to_owned());
    }
    Ok(address)
}

fn upstream() -> Result<Arc<dyn erpx_edge::Exchange>, String> {
    let value = std::env::var("ERPX_EDGE_UPSTREAM")
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "ERPX_EDGE_UPSTREAM is required".to_owned())?;
    erpx_edge::TcpUpstream::parse(&value).map(|upstream| Arc::new(upstream) as _)
}

fn opt_upstream(name: &str) -> Result<Option<Arc<dyn erpx_edge::Exchange>>, String> {
    let Some(value) = std::env::var(name).ok().filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    erpx_edge::TcpUpstream::parse(&value)
        .map(|upstream| Some(Arc::new(upstream) as _))
        .map_err(|_| format!("invalid {name}"))
}

fn account_recovery_from(value: Option<&str>) -> Result<bool, String> {
    match value.filter(|value| !value.is_empty()) {
        None | Some("0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(_) => Err("ERPX_EDGE_ACCOUNT_RECOVERY must be 1 or 0".to_owned()),
    }
}

fn account_recovery() -> Result<bool, String> {
    account_recovery_from(std::env::var("ERPX_EDGE_ACCOUNT_RECOVERY").ok().as_deref())
}

fn trust_cf_from_loopback_from(value: Option<&str>) -> Result<bool, String> {
    match value.filter(|value| !value.is_empty()) {
        None | Some("0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(_) => Err("ERPX_EDGE_TRUST_CF_FROM_LOOPBACK must be 1 or 0".to_owned()),
    }
}

fn trust_cf_from_loopback() -> Result<bool, String> {
    trust_cf_from_loopback_from(
        std::env::var("ERPX_EDGE_TRUST_CF_FROM_LOOPBACK")
            .ok()
            .as_deref(),
    )
}

fn edge_identity_from(
    trust_cf_from_loopback: bool,
    key_hex: Option<&str>,
) -> Result<Option<erpx_edge::EdgeIdentity>, String> {
    if !trust_cf_from_loopback {
        return Ok(None);
    }
    let key_hex = key_hex.filter(|value| !value.is_empty()).ok_or_else(|| {
        "ERPX_EDGE_IDENTITY_KEY_HEX is required when ERPX_EDGE_TRUST_CF_FROM_LOOPBACK=1".to_owned()
    })?;
    let key = EdgeKey::from_hex(key_hex).ok_or_else(|| {
        "ERPX_EDGE_IDENTITY_KEY_HEX must be 64 hex characters and nonzero".to_owned()
    })?;
    Ok(Some(erpx_edge::EdgeIdentity::new(key, true)))
}

fn edge_identity() -> Result<Option<erpx_edge::EdgeIdentity>, String> {
    let trust = trust_cf_from_loopback()?;
    edge_identity_from(
        trust,
        std::env::var("ERPX_EDGE_IDENTITY_KEY_HEX").ok().as_deref(),
    )
}

fn router(fallback: Arc<dyn erpx_edge::Exchange>) -> Result<axum::Router, String> {
    let native = opt_upstream("ERPX_EDGE_NATIVE_UPSTREAM")?;
    let web = opt_upstream("ERPX_EDGE_WEB_UPSTREAM")?;
    let recovery = account_recovery()?;
    if recovery && web.is_none() {
        return Err("ERPX_EDGE_ACCOUNT_RECOVERY requires ERPX_EDGE_WEB_UPSTREAM".to_owned());
    }
    let identity = edge_identity()?;
    Ok(match (native, web) {
        (None, None) => erpx_edge::proxy_with_identity(fallback, identity),
        (Some(native), None) => erpx_edge::proxy_cutover_with_identity(native, fallback, identity),
        (native, Some(web)) if recovery => erpx_edge::proxy_cutover_web_recovery_with_identity(
            native.unwrap_or_else(|| Arc::clone(&fallback)),
            fallback,
            web,
            identity,
        ),
        (native, Some(web)) => erpx_edge::proxy_cutover_web_with_identity(
            native.unwrap_or_else(|| Arc::clone(&fallback)),
            fallback,
            web,
            identity,
        ),
    })
}

#[tokio::main]
async fn main() -> ExitCode {
    let address = match address() {
        Ok(address) => address,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let upstream = match upstream() {
        Ok(upstream) => upstream,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let router = match router(upstream) {
        Ok(router) => router,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let listener = match tokio::net::TcpListener::bind(address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("bind {address}: {error}");
            return ExitCode::FAILURE;
        }
    };
    match axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("serve {address}: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{account_recovery_from, edge_identity_from, trust_cf_from_loopback_from};

    #[test]
    fn account_recovery_flag_is_strict_opt_in() {
        assert_eq!(account_recovery_from(None), Ok(false));
        assert_eq!(account_recovery_from(Some("")), Ok(false));
        assert_eq!(account_recovery_from(Some("0")), Ok(false));
        assert_eq!(account_recovery_from(Some("false")), Ok(false));
        assert_eq!(account_recovery_from(Some("1")), Ok(true));
        assert_eq!(account_recovery_from(Some("true")), Ok(true));
        for value in ["yes", "2", " true", "TRUE"] {
            assert_eq!(
                account_recovery_from(Some(value)),
                Err("ERPX_EDGE_ACCOUNT_RECOVERY must be 1 or 0".to_owned()),
                "{value}"
            );
        }
    }

    #[test]
    fn trust_cf_from_loopback_flag_is_strict_opt_in() {
        assert_eq!(trust_cf_from_loopback_from(None), Ok(false));
        assert_eq!(trust_cf_from_loopback_from(Some("")), Ok(false));
        assert_eq!(trust_cf_from_loopback_from(Some("0")), Ok(false));
        assert_eq!(trust_cf_from_loopback_from(Some("false")), Ok(false));
        assert_eq!(trust_cf_from_loopback_from(Some("1")), Ok(true));
        assert_eq!(trust_cf_from_loopback_from(Some("true")), Ok(true));
        for value in ["yes", "2", " true", "TRUE"] {
            assert_eq!(
                trust_cf_from_loopback_from(Some(value)),
                Err("ERPX_EDGE_TRUST_CF_FROM_LOOPBACK must be 1 or 0".to_owned()),
                "{value}"
            );
        }
    }

    #[test]
    fn edge_identity_requires_key_only_when_trust_enabled() {
        assert!(edge_identity_from(false, None).unwrap().is_none());
        assert!(
            edge_identity_from(false, Some("not-hex"))
                .unwrap()
                .is_none()
        );
        assert!(
            edge_identity_from(true, Some(&"01".repeat(32)))
                .unwrap()
                .is_some()
        );
        for value in [None, Some("")] {
            assert_eq!(
                edge_identity_from(true, value).err(),
                Some(
                    "ERPX_EDGE_IDENTITY_KEY_HEX is required when ERPX_EDGE_TRUST_CF_FROM_LOOPBACK=1"
                        .to_owned()
                )
            );
        }
        for value in ["zz", &"00".repeat(32)] {
            assert_eq!(
                edge_identity_from(true, Some(value)).err(),
                Some("ERPX_EDGE_IDENTITY_KEY_HEX must be 64 hex characters and nonzero".to_owned()),
                "{value}"
            );
        }
    }
}
