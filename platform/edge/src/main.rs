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
    let listener = match tokio::net::TcpListener::bind(address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("bind {address}: {error}");
            return ExitCode::FAILURE;
        }
    };
    match axum::serve(listener, erpx_edge::proxy(upstream)).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("serve {address}: {error}");
            ExitCode::FAILURE
        }
    }
}
