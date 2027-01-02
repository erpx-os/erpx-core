use crate::domain::canonical_original::ORIGINAL_LIMIT;
use erpx_platform_runtime_server::public::malware_scan::{
    ClamScan, MalwareScanPort as SharedMalwareScanPort, ScanIdentity, ScanOutcome,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    sync::Semaphore,
};

#[derive(Clone)]
pub struct ClamAvConfig {
    pub socket: PathBuf,
    pub database_directory: PathBuf,
    pub maximum_definition_age: Duration,
    pub command_timeout: Duration,
    pub scan_timeout: Duration,
    pub concurrent_scans: usize,
}

use crate::domain::malware_scan::{MalwareScan, MalwareVerdict, ScannerReadiness};

/// Trusted local ClamAV backend: the configured daemon socket, or the
/// on-demand `clamscan` process behind [`ClamScan`]. Input filenames and
/// document URLs are never sent or interpreted as commands.
#[derive(Clone)]
pub struct ClamAvScanner {
    backend: Backend,
}

#[derive(Clone)]
enum Backend {
    Daemon {
        config: ClamAvConfig,
        admission: Arc<Semaphore>,
    },
    OnDemand(ClamScan),
}

impl ClamAvScanner {
    pub fn new(config: ClamAvConfig) -> Result<Self, BusinessError> {
        if !config.socket.is_absolute()
            || !config.database_directory.is_absolute()
            || !(1..=16).contains(&config.concurrent_scans)
            || config.maximum_definition_age < Duration::from_secs(60)
            || config.maximum_definition_age.as_millis() > 9_007_199_254_740_991
            || config.command_timeout < Duration::from_millis(25)
            || config.command_timeout > Duration::from_secs(5)
            || config.scan_timeout < Duration::from_millis(25)
            || config.scan_timeout > Duration::from_secs(30)
        {
            return Err(failure("CLAMD_CONFIGURATION"));
        }
        Ok(Self {
            backend: Backend::Daemon {
                admission: Arc::new(Semaphore::new(config.concurrent_scans)),
                config,
            },
        })
    }

    pub fn on_demand(scanner: ClamScan) -> Self {
        Self {
            backend: Backend::OnDemand(scanner),
        }
    }

    pub fn from_env() -> Result<Self, BusinessError> {
        let use_clamd = erpx_platform_runtime_server::public::malware_scan::use_clamd_from_env()
            .map_err(|code| failure(translate(code)))?;
        if use_clamd {
            let socket = PathBuf::from(
                env_configured("ERPX_CLAMD_SOCKET").ok_or(failure("CLAMD_CONFIGURATION"))?,
            );
            let database = PathBuf::from(
                env_configured("ERPX_CLAMAV_DATABASE_DIR").ok_or(failure("CLAMD_CONFIGURATION"))?,
            );
            if !socket.is_absolute() || !database.is_absolute() {
                return Err(failure("CLAMD_CONFIGURATION"));
            }
            let max_definition_age_ms = env_configured("ERPX_CLAMAV_MAX_DEFINITION_AGE_MS")
                .and_then(|value| value.trim().parse::<u64>().ok())
                .filter(|value| *value >= 60_000)
                .unwrap_or(24 * 60 * 60_000);
            return Self::new(ClamAvConfig {
                socket,
                database_directory: database,
                maximum_definition_age: Duration::from_millis(max_definition_age_ms),
                command_timeout: Duration::from_millis(env_timeout_ms(
                    "ERPX_CLAMD_COMMAND_TIMEOUT_MS",
                    5_000,
                    5_000,
                )),
                scan_timeout: Duration::from_millis(env_timeout_ms(
                    "ERPX_CLAMD_SCAN_TIMEOUT_MS",
                    30_000,
                    30_000,
                )),
                concurrent_scans: 4,
            });
        }
        Ok(Self::on_demand(
            ClamScan::from_env().map_err(|code| failure(translate(code)))?,
        ))
    }

    pub async fn readiness(
        &self,
        clock: &(impl Clock + Sync),
    ) -> Result<ScannerReadiness, BusinessError> {
        match &self.backend {
            Backend::Daemon {
                config,
                admission: _,
            } => daemon_readiness(config, clock).await,
            Backend::OnDemand(scanner) => {
                let identity = SharedMalwareScanPort::readiness(scanner, clock.now().get())
                    .await
                    .map_err(|code| failure(translate(code)))?;
                Ok(ScannerReadiness {
                    engine: identity.engine,
                    definition_updated_at: TimestampMillis::new(identity.definition_updated_at_ms),
                })
            }
        }
    }

    pub async fn scan(
        &self,
        bytes: &[u8],
        clock: &(impl Clock + Sync),
    ) -> Result<MalwareScan, BusinessError> {
        match &self.backend {
            Backend::Daemon { config, admission } => {
                daemon_scan(config, admission, bytes, clock).await
            }
            Backend::OnDemand(scanner) => {
                let (identity, outcome) =
                    SharedMalwareScanPort::scan(scanner, bytes, clock.now().get())
                        .await
                        .map_err(|code| failure(translate(code)))?;
                let readiness = ScannerReadiness {
                    engine: identity.engine,
                    definition_updated_at: TimestampMillis::new(identity.definition_updated_at_ms),
                };
                let verdict = match outcome {
                    ScanOutcome::Clean => MalwareVerdict::Clean,
                    ScanOutcome::Infected(signature) => {
                        if signature.is_empty()
                            || signature.chars().any(char::is_whitespace)
                            || signature.starts_with("Heuristics.Limits.Exceeded.")
                        {
                            return Err(failure("CLAMD_SCAN_RESPONSE"));
                        }
                        MalwareVerdict::Infected { signature }
                    }
                };
                Ok(MalwareScan { verdict, readiness })
            }
        }
    }
}

async fn daemon_readiness(
    config: &ClamAvConfig,
    clock: &(impl Clock + Sync),
) -> Result<ScannerReadiness, BusinessError> {
    tokio::time::timeout(config.command_timeout, async {
        let (pong, engine, definition) = tokio::try_join!(
            daemon_command(config, "PING"),
            daemon_command(config, "VERSION"),
            daemon_newest_definition(config)
        )?;
        if pong != "PONG" || !engine.starts_with("ClamAV ") {
            return Err(failure("CLAMD_UNHEALTHY"));
        }
        let age = clock.now().get().saturating_sub(definition.get());
        if age > config.maximum_definition_age.as_millis() as i64 {
            return Err(failure("CLAMAV_DEFINITIONS_STALE"));
        }
        Ok(ScannerReadiness {
            engine,
            definition_updated_at: definition,
        })
    })
    .await
    .map_err(|_| failure("CLAMD_COMMAND_TIMEOUT"))?
}

async fn daemon_scan(
    config: &ClamAvConfig,
    admission: &Arc<Semaphore>,
    bytes: &[u8],
    clock: &(impl Clock + Sync),
) -> Result<MalwareScan, BusinessError> {
    if bytes.is_empty() || bytes.len() > ORIGINAL_LIMIT {
        return Err(failure("CLAMD_STREAM_LIMIT"));
    }
    // Admission, readiness, writes and the response share one total deadline.
    // Dropping this future closes the socket and releases its owned permit.
    tokio::time::timeout(config.scan_timeout, async {
        let _permit = admission
            .acquire()
            .await
            .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
        let readiness = daemon_readiness(config, clock).await?;
        let mut socket = UnixStream::connect(&config.socket)
            .await
            .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
        socket
            .write_all(b"zINSTREAM\0")
            .await
            .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
        for chunk in bytes.chunks(64 * 1024) {
            socket
                .write_all(&(chunk.len() as u32).to_be_bytes())
                .await
                .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
            socket
                .write_all(chunk)
                .await
                .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
        }
        socket
            .write_all(&[0; 4])
            .await
            .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
        let response = read_response(&mut socket).await?;
        let verdict = if response == "stream: OK" {
            MalwareVerdict::Clean
        } else if let Some(signature) = response
            .strip_prefix("stream: ")
            .and_then(|s| s.strip_suffix(" FOUND"))
        {
            if signature.is_empty()
                || signature.contains(['\r', '\n'])
                || signature.starts_with("Heuristics.Limits.Exceeded.")
            {
                return Err(failure("CLAMD_SCAN_RESPONSE"));
            }
            MalwareVerdict::Infected {
                signature: signature.to_owned(),
            }
        } else {
            return Err(failure("CLAMD_SCAN_RESPONSE"));
        };
        Ok(MalwareScan { verdict, readiness })
    })
    .await
    .map_err(|_| failure("CLAMD_SCAN_TIMEOUT"))?
}

async fn daemon_command(config: &ClamAvConfig, command: &str) -> Result<String, BusinessError> {
    let mut socket = UnixStream::connect(&config.socket)
        .await
        .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
    socket
        .write_all(format!("z{command}\0").as_bytes())
        .await
        .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
    read_response(&mut socket).await
}

async fn daemon_newest_definition(config: &ClamAvConfig) -> Result<TimestampMillis, BusinessError> {
    let mut latest = 0i64;
    for name in ["daily.cvd", "daily.cld", "main.cvd", "main.cld"] {
        if let Ok(meta) = tokio::fs::metadata(config.database_directory.join(name)).await {
            if !meta.is_file() {
                continue;
            }
            if let Ok(when) = meta.modified().and_then(|time| {
                time.duration_since(UNIX_EPOCH)
                    .map_err(std::io::Error::other)
            }) {
                let millis = i64::try_from(when.as_millis())
                    .map_err(|_| failure("CLAMAV_DEFINITIONS_MISSING"))?;
                latest = latest.max(millis);
            }
        }
    }
    if latest == 0 {
        return Err(failure("CLAMAV_DEFINITIONS_MISSING"));
    }
    Ok(TimestampMillis::new(latest))
}

async fn read_response(socket: &mut UnixStream) -> Result<String, BusinessError> {
    let mut response = Vec::with_capacity(256);
    let mut chunk = [0u8; 256];
    loop {
        let count = socket
            .read(&mut chunk)
            .await
            .map_err(|_| failure("CLAMD_UNAVAILABLE"))?;
        if count == 0 {
            return Err(failure("CLAMD_TRUNCATED_RESPONSE"));
        }
        if let Some(end) = chunk[..count].iter().position(|b| *b == 0) {
            if response.len() + end > 4096 {
                return Err(failure("CLAMD_RESPONSE_LIMIT"));
            }
            response.extend_from_slice(&chunk[..end]);
            let text = std::str::from_utf8(&response)
                .map_err(|_| failure("CLAMD_SCAN_RESPONSE"))?
                .trim();
            if text.is_empty() {
                return Err(failure("CLAMD_EMPTY_RESPONSE"));
            }
            return Ok(text.to_owned());
        }
        if response.len() + count > 4096 {
            return Err(failure("CLAMD_RESPONSE_LIMIT"));
        }
        response.extend_from_slice(&chunk[..count]);
    }
}
fn translate(code: &'static str) -> &'static str {
    match code {
        "CLAMSCAN_SCAN_TIMEOUT" => "CLAMD_SCAN_TIMEOUT",
        "CLAMSCAN_STREAM_LIMIT" => "CLAMD_STREAM_LIMIT",
        "CLAMSCAN_SCAN_RESPONSE" => "CLAMD_SCAN_RESPONSE",
        "CLAMAV_DEFINITIONS_MISSING"
        | "CLAMAV_DEFINITIONS_STALE"
        | "CLAMAV_DEFINITIONS_INVALID" => code,
        _ => "CLAMD_UNAVAILABLE",
    }
}

fn failure(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "The private malware scanner is unavailable.",
    )
}

fn env_configured(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn env_timeout_ms(name: &str, fallback: u64, max: u64) -> u64 {
    env_configured(name)
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| *value >= 25 && *value <= max)
        .unwrap_or(fallback)
}

struct FixedClock(i64);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

impl crate::application::malware_scan::MalwareScanner for ClamAvScanner {
    async fn scan(
        &self,
        bytes: &[u8],
        clock: &(impl Clock + Sync),
    ) -> Result<MalwareScan, BusinessError> {
        ClamAvScanner::scan(self, bytes, clock).await
    }
}

impl SharedMalwareScanPort for ClamAvScanner {
    async fn readiness(&self, now_ms: i64) -> Result<ScanIdentity, &'static str> {
        ClamAvScanner::readiness(self, &FixedClock(now_ms))
            .await
            .map(|readiness| ScanIdentity {
                engine: readiness.engine,
                definition_updated_at_ms: readiness.definition_updated_at.get(),
            })
            .map_err(|error| error.code)
    }

    async fn scan(
        &self,
        bytes: &[u8],
        now_ms: i64,
    ) -> Result<(ScanIdentity, ScanOutcome), &'static str> {
        ClamAvScanner::scan(self, bytes, &FixedClock(now_ms))
            .await
            .map(|scan| {
                let identity = ScanIdentity {
                    engine: scan.readiness.engine,
                    definition_updated_at_ms: scan.readiness.definition_updated_at.get(),
                };
                let outcome = match scan.verdict {
                    MalwareVerdict::Clean => ScanOutcome::Clean,
                    MalwareVerdict::Infected { signature } => ScanOutcome::Infected(signature),
                };
                (identity, outcome)
            })
            .map_err(|error| error.code)
    }
}
