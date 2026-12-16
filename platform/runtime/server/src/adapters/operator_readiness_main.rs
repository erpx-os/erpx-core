use erpx_platform_runtime_server::public::{
    native_r3_ready::{ControlReadySource, r3_ready_router},
    postgres::{DatabaseBinding, DatabaseManifest, PoolLimits, connect_pool},
};
use std::{net::Ipv4Addr, path::PathBuf, process::ExitCode, time::Duration};

#[tokio::main]
async fn main() -> ExitCode {
    match serve().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => {
            eprintln!("{code}");
            ExitCode::FAILURE
        }
    }
}

fn absolute_environment_path(name: &str) -> Result<PathBuf, &'static str> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("OPERATOR_READINESS_ABSOLUTE_PATH_REQUIRED")
}

async fn serve() -> Result<(), &'static str> {
    let data_dir = absolute_environment_path("ERPX_DATA_DIR")?;
    let manifest = DatabaseManifest::load(absolute_environment_path("ERPX_DATABASE_MANIFEST")?)
        .await
        .map_err(|_| "OPERATOR_READINESS_MANIFEST_INVALID")?;
    let control = manifest
        .database(DatabaseBinding::ControlWrite)
        .and_then(|config| config.with_application_name("erpx-operator-readiness"))
        .map_err(|_| "OPERATOR_READINESS_CONTROL_INVALID")?;
    let pool = connect_pool(
        &control,
        PoolLimits {
            max_connections: 2,
            acquire_timeout: Duration::from_secs(2),
        },
    )
    .await
    .map_err(|_| "OPERATOR_READINESS_CONTROL_UNAVAILABLE")?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|_| "OPERATOR_READINESS_LISTEN_FAILED")?;
    let address = listener
        .local_addr()
        .map_err(|_| "OPERATOR_READINESS_ADDRESS_UNAVAILABLE")?;
    println!("http://{address}");

    axum::serve(
        listener,
        r3_ready_router(ControlReadySource::new(pool, data_dir)),
    )
    .await
    .map_err(|_| "OPERATOR_READINESS_SERVE_FAILED")
}
