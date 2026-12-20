//! Sandbox `PortalScanNow` for development profiles without a native Files
//! scan worker: composition constructs it only where the deterministic
//! sandbox scanner is the intended authority. A disabled construction keeps
//! the exact fail-closed readiness of `UnavailablePortalScanNow`; an
//! enabled construction reads the staged bytes through the verified reader,
//! applies the deterministic verdict, and settles the source with the same
//! states the Files scan receipt writes (claim `quarantined->scanning`,
//! then `clean`/`infected` attempts, `available`/`malware_rejected`
//! sources, `ready` intent on clean).
use std::collections::BTreeMap;
use std::sync::Arc;

use erpx_files_server::public::canonical_original::ORIGINAL_LIMIT;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sqlx::Row;

use super::application::{
    PortalByteStore, PortalFuture, PortalScanNow, PortalScanReadiness, PortalScanState,
};

pub const SANDBOX_SCAN_ENGINE: &str = "sandbox-deterministic";
pub const SANDBOX_SOURCE_SQL: &str =
    "SELECT object_key,bytes,checksum_sha256,source_state,media_type FROM attachments WHERE id=$1";
pub const SANDBOX_CLAIM_SOURCE_SQL: &str = "UPDATE attachments \
SET source_state='scanning' WHERE id=$1 AND source_state='quarantined'";
pub const SANDBOX_SETTLE_ATTEMPT_SQL: &str = "UPDATE attachment_scan_attempts \
SET state=$1,scanner_engine=$2,scanner_signature=$3,scanner_definition_at=$4,result_code=$5,completed_at=$6,claim_until=NULL \
WHERE attachment_id=$7 AND state='pending'";
pub const SANDBOX_SETTLE_SOURCE_SQL: &str = "UPDATE attachments \
SET source_state=$1,detected_media_type=COALESCE(detected_media_type,media_type),scanned_at=$2,scanner_definition_at=$3 \
WHERE id=$4 AND source_state='scanning'";
pub const SANDBOX_SETTLE_INTENT_SQL: &str = "UPDATE upload_intents \
SET status='ready',updated_at=$1 FROM attachments a \
WHERE a.upload_id=upload_intents.id AND a.id=$2 AND upload_intents.status='uploaded'";

const EICAR_SIGNATURE: &[u8] =
    b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*";

/// Map a persisted `attachments.source_state` to the portal verdict.
pub fn sandbox_state_of(source_state: &str) -> PortalScanState {
    match source_state {
        "available" => PortalScanState::Available,
        "malware_rejected" => PortalScanState::MalwareRejected,
        _ => PortalScanState::Unavailable,
    }
}

/// The deterministic sandbox verdict over verified bytes: oversize refuses
/// as unavailable, the EICAR test signature is the only rejection, every
/// other verified byte string is clean.
pub fn sandbox_scan_verdict_with_limit(bytes: &[u8], limit: usize) -> PortalScanState {
    if bytes.len() > limit {
        return PortalScanState::Unavailable;
    }
    if bytes
        .windows(EICAR_SIGNATURE.len())
        .any(|w| w == EICAR_SIGNATURE)
    {
        return PortalScanState::MalwareRejected;
    }
    PortalScanState::Available
}

pub fn sandbox_scan_verdict(bytes: &[u8]) -> PortalScanState {
    sandbox_scan_verdict_with_limit(bytes, ORIGINAL_LIMIT)
}

fn scan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_UNAVAILABLE",
        "The native Legal portal is unavailable.",
    )
}

/// Per-Holding sandbox scan port. `enabled` is the composition opt-in for
/// sandbox profiles only; with `enabled=false` readiness refuses exactly
/// like the unmounted port and `scan_now` never settles a source.
pub struct SandboxPortalScanNow {
    pools: BTreeMap<String, DatabasePool>,
    readers: BTreeMap<String, Arc<dyn PortalByteStore>>,
    clock: Arc<dyn Clock + Send + Sync>,
    enabled: bool,
}

impl SandboxPortalScanNow {
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool, Arc<dyn PortalByteStore>)>,
        clock: Arc<dyn Clock + Send + Sync>,
        enabled: bool,
    ) -> Result<Self, BusinessError> {
        let mut pools = BTreeMap::new();
        let mut readers = BTreeMap::new();
        for (holding_id, pool, reader) in entries {
            if holding_id.is_empty()
                || pools.insert(holding_id.clone(), pool).is_some()
                || readers.insert(holding_id, reader).is_some()
            {
                return Err(BusinessError::invalid(
                    "LEGAL_PORTAL_CONFIG_INVALID",
                    "Use exact distinct per-Holding portal pools.",
                ));
            }
        }
        Ok(Self {
            pools,
            readers,
            clock,
            enabled,
        })
    }

    pub fn disabled(clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            pools: BTreeMap::new(),
            readers: BTreeMap::new(),
            clock,
            enabled: false,
        }
    }
}

impl PortalScanNow for SandboxPortalScanNow {
    fn readiness<'a>(&'a self) -> PortalFuture<'a, PortalScanReadiness> {
        let enabled = self.enabled;
        Box::pin(async move {
            Ok(PortalScanReadiness {
                scanner_enabled: enabled,
                scanner_ready: enabled,
                preview_ready: enabled,
            })
        })
    }

    fn scan_now<'a>(
        &'a self,
        context_key: &'a str,
        source_id: &'a str,
    ) -> PortalFuture<'a, PortalScanState> {
        if !self.enabled {
            return Box::pin(async move { Err(scan_unavailable()) });
        }
        let pool = self.pools.get(context_key).cloned();
        let reader = self.readers.get(context_key).cloned();
        let clock = self.clock.clone();
        let source_id = source_id.to_owned();
        Box::pin(async move {
            let pool = pool.ok_or_else(scan_unavailable)?;
            let reader = reader.ok_or_else(scan_unavailable)?;
            let row = sqlx::query(SANDBOX_SOURCE_SQL)
                .bind(&source_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| scan_unavailable())?
                .ok_or_else(scan_unavailable)?;
            let state: String = row
                .try_get("source_state")
                .map_err(|_| scan_unavailable())?;
            if state == "available" || state == "malware_rejected" {
                return Ok(sandbox_state_of(&state));
            }
            if state != "quarantined" {
                return Err(scan_unavailable());
            }
            let object_key: String = row.try_get("object_key").map_err(|_| scan_unavailable())?;
            let checksum: String = row
                .try_get("checksum_sha256")
                .map_err(|_| scan_unavailable())?;
            let size: i64 = row.try_get("bytes").map_err(|_| scan_unavailable())?;
            let size = usize::try_from(size).map_err(|_| scan_unavailable())?;
            if size == 0 || size > ORIGINAL_LIMIT {
                return Err(scan_unavailable());
            }
            let bytes = reader
                .read_verified(&object_key, size, &checksum, ORIGINAL_LIMIT)
                .await?;
            let verdict = sandbox_scan_verdict(&bytes);
            if verdict == PortalScanState::Unavailable {
                return Err(scan_unavailable());
            }
            let now = clock.now().get();
            let settled_source = source_id.clone();
            let settled_verdict = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let source_id = settled_source.clone();
                    Box::pin(async move {
                        let connection = &mut *connection;
                        let (attempt_state, source_state, result_code, signature): (
                            &str,
                            &str,
                            &str,
                            Option<&str>,
                        ) = if verdict == PortalScanState::Available {
                            ("clean", "available", "OK", None)
                        } else {
                            (
                                "infected",
                                "malware_rejected",
                                "FOUND",
                                Some("EICAR-STANDARD-ANTIVIRUS-TEST-FILE"),
                            )
                        };
                        let claimed = sqlx::query(SANDBOX_CLAIM_SOURCE_SQL)
                            .bind(&source_id)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| scan_unavailable())?
                            .rows_affected();
                        if claimed != 1 {
                            return Err(PgTransactionError::Business(scan_unavailable()));
                        }
                        sqlx::query(SANDBOX_SETTLE_ATTEMPT_SQL)
                            .bind(attempt_state)
                            .bind(SANDBOX_SCAN_ENGINE)
                            .bind(signature)
                            .bind(now)
                            .bind(result_code)
                            .bind(now)
                            .bind(&source_id)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| scan_unavailable())?;
                        let settled = sqlx::query(SANDBOX_SETTLE_SOURCE_SQL)
                            .bind(source_state)
                            .bind(now)
                            .bind(now)
                            .bind(&source_id)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| scan_unavailable())?
                            .rows_affected();
                        if settled != 1 {
                            return Err(PgTransactionError::Business(scan_unavailable()));
                        }
                        if verdict == PortalScanState::Available {
                            sqlx::query(SANDBOX_SETTLE_INTENT_SQL)
                                .bind(now)
                                .bind(&source_id)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| scan_unavailable())?;
                        }
                        Ok(verdict)
                    })
                })
                .await
                .map_err(|_| scan_unavailable())?;
            Ok(settled_verdict)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::TimestampMillis;

    struct FixedClock(i64);
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    #[test]
    fn verdict_clean_eicar_and_oversize() {
        assert_eq!(
            sandbox_scan_verdict(b"%PDF-1.7 clean body"),
            PortalScanState::Available
        );
        let mut infected = b"prefix ".to_vec();
        infected.extend_from_slice(EICAR_SIGNATURE);
        assert_eq!(
            sandbox_scan_verdict(&infected),
            PortalScanState::MalwareRejected
        );
        assert_eq!(
            sandbox_scan_verdict_with_limit(b"12345", 4),
            PortalScanState::Unavailable
        );
        assert_eq!(
            sandbox_scan_verdict_with_limit(b"1234", 4),
            PortalScanState::Available
        );
    }

    #[test]
    fn persisted_state_mapping_is_exact() {
        assert_eq!(sandbox_state_of("available"), PortalScanState::Available);
        assert_eq!(
            sandbox_state_of("malware_rejected"),
            PortalScanState::MalwareRejected
        );
        for state in ["quarantined", "pending", "scan_error", "revoked", ""] {
            assert_eq!(
                sandbox_state_of(state),
                PortalScanState::Unavailable,
                "{state}"
            );
        }
    }

    #[tokio::test]
    async fn disabled_sandbox_refuses_readiness_and_scan() {
        let scan = SandboxPortalScanNow::disabled(Arc::new(FixedClock(7)));
        assert_eq!(
            scan.readiness().await.unwrap(),
            PortalScanReadiness {
                scanner_enabled: false,
                scanner_ready: false,
                preview_ready: false,
            }
        );
        let error = scan.scan_now("holding-1", "source-1").await.unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn enabled_sandbox_reports_ready_and_refuses_unknown_holding() {
        let scan =
            SandboxPortalScanNow::for_holdings(Vec::new(), Arc::new(FixedClock(7)), true).unwrap();
        assert_eq!(
            scan.readiness().await.unwrap(),
            PortalScanReadiness {
                scanner_enabled: true,
                scanner_ready: true,
                preview_ready: true,
            }
        );
        let error = scan.scan_now("holding-9", "source-1").await.unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_UNAVAILABLE");
    }

    #[test]
    fn settlement_sql_guards_the_pending_and_quarantined_states() {
        assert!(SANDBOX_CLAIM_SOURCE_SQL.contains("source_state='scanning'"));
        assert!(SANDBOX_CLAIM_SOURCE_SQL.contains("source_state='quarantined'"));
        assert!(SANDBOX_SETTLE_ATTEMPT_SQL.contains("state='pending'"));
        assert!(SANDBOX_SETTLE_SOURCE_SQL.contains("source_state='scanning'"));
        assert!(!SANDBOX_SETTLE_SOURCE_SQL.contains("'pending'"));
        assert!(SANDBOX_SETTLE_INTENT_SQL.contains("status='ready'"));
        assert!(SANDBOX_SETTLE_INTENT_SQL.contains("upload_intents.status='uploaded'"));
        assert!(SANDBOX_SOURCE_SQL.contains("FROM attachments WHERE id=$1"));
    }

    #[test]
    fn empty_dispatch_table_constructs_but_never_reads_ready() {
        let scan =
            SandboxPortalScanNow::for_holdings(Vec::new(), Arc::new(FixedClock(7)), false).unwrap();
        assert!(!scan.enabled);
        assert!(scan.pools.is_empty() && scan.readers.is_empty());
    }
}
