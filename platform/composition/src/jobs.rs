//! Native general jobs entrypoint.
//!
//! The reviewed jobs-role manifest is the only target source. The attested
//! projection supervisor claims only families with a native handler; every
//! other outbox family remains with the retained TypeScript `runOne` loop and
//! is listed in `docs/status/rust-migration-inventory.json`.
//!
//! Native worker cycles driven here:
//!
//! * `position-gpo-worker` for every reviewed Holding;
//! * `user-management-worker` for every Company with an `um_attachments` row;
//! * `request-ai-drain-worker` for every reviewed Holding;
//! * `sales-notification-worker` for every reviewed Holding;
//! * `customer-portal-invitation-worker` for every reviewed Holding;
//! * `pos-stripe-worker` (`complete_sale` only) for every reviewed Holding;
//!   other `pos_jobs` kinds and provider flows stay with the TS POS pulse;
//! * `executive-generation-worker` for every reviewed Holding, on the
//!   120s AI-drain cadence and ungated for beta Holdings (matching the
//!   retained TypeScript sweep; the native worker fails closed until its
//!   context port lands, so no job is claimed before then);
//! * `beta-webhook-legacy` once per cycle on the control pool (no Holding
//!   loop): drains pending `stripe_inbox` rows with no `billing_accounts`
//!   customer match through `apply_legacy_stripe_event` — the legacy tail
//!   of the TS billing drain. Per-Holding billing-account events stay
//!   with the retained TS billing drain.
//!
//! Each Holding is attested on both tracks: outbox claims and owner sources
//! use HoldingWrite, while Work projection receipts/checkpoints use the
//! separate HoldingRead database.
//!
//! Retained TS drains (and their owners) are documented at the call sites in
//! `scripts/local/jobs.ts`: Legal reminders/invitations/AI/source checks, POS
//! Stripe jobs other than native `complete_sale`, Support SLA targets,
//! attachments, billing, directory provisioning, expense/finance AI and the
//! scheduled People/Finance sweeps. Those drains need a separate reviewed
//! runtime configuration (Legal runtime JSON, POS provider env or
//! `DevelopmentApiConfiguration`) and are not implicitly enabled by the
//! jobs-role manifest. Precise blockers: POS `complete_sale` is cycle-owned
//! above (other `pos_jobs` kinds and provider flows are TS); Support SLA has a native
//! drain but its target Companies exist only in `support_sla_writes`; Legal
//! reminders/invitations still carry TS application logic. The beta
//! legacy inbox tail above is native; the rest of billing (per-Holding
//! events, jobs, invoices) remains TS. None may be split across two loops.
use crate::records_request_ai;
use crate::user_management_worker;
use crate::workflow_projection_worker::ProjectionHolding;
use crate::{
    customer_portal_invitation_worker, executive_generation_worker, pos_stripe_worker,
    position_gpo_worker, sales_notification_worker, workflow_projection_worker,
};
use erpx_identity_access_server::public::SystemAccountClock;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseBinding, DatabaseManifest, DatabasePool, MigrationTrack, PoolLimits,
    attest_outbox_holding, connect_pool, load_migrations,
};
use erpx_platform_runtime_server::public::{
    EnvHealthSource, HEALTH_FRESH_MILLIS, HealthSource, PreviewRaw, ScannerRaw,
};
use erpx_platform_shared_server::public::Clock;
#[cfg(feature = "existing-business")]
use erpx_billing_server::public::jobs::{
    BillingJobProcessor, PgBillingJobRepository, drain_billing_jobs,
};
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

const CYCLE: Duration = Duration::from_secs(10);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(20);
const GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE: &str = "GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE";
#[cfg(feature = "existing-business")]
const BILLING_JOB_PROCESSOR_UNAVAILABLE: &str = "BILLING_JOB_PROCESSOR_UNAVAILABLE";
#[cfg(feature = "existing-business")]
const BILLING_DRAIN_LIMIT: u32 = 10;

struct Configuration {
    control: DatabasePool,
    holdings: Vec<ProjectionHolding>,
    beta: BTreeSet<String>,
}

impl Configuration {
    async fn close(self) {
        for holding in self.holdings {
            holding.write.close().await;
            holding.read.close().await;
        }
        self.control.close().await;
    }
}

fn pool_limits() -> PoolLimits {
    PoolLimits {
        max_connections: 3,
        acquire_timeout: Duration::from_secs(5),
    }
}

async fn open(path: &Path) -> Result<Configuration, &'static str> {
    if !path.is_absolute() {
        return Err("JOBS_ABSOLUTE_MANIFEST_REQUIRED");
    }
    let manifest = DatabaseManifest::load(path)
        .await
        .map_err(|_| "JOBS_MANIFEST_INVALID")?;
    let root = Path::new("/nonexistent/erpx-migration-root-absent");
    let write_files = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .map_err(|_| "JOBS_SCHEMA_UNAVAILABLE")?;
    let read_files = load_migrations(&root, MigrationTrack::HoldingRead)
        .await
        .map_err(|_| "JOBS_SCHEMA_UNAVAILABLE")?;
    let control_config = manifest
        .database(DatabaseBinding::ControlWrite)
        .map_err(|_| "JOBS_CONTROL_DATABASE_INVALID")?;
    let control = connect_pool(&control_config, pool_limits())
        .await
        .map_err(|_| "JOBS_DATABASE_UNAVAILABLE")?;
    // Control is the reviewed slug source for the request-AI provider gate.
    let slugs = sqlx::query_as::<_, (String, String)>(
        "SELECT holding_id, slug FROM holding_bindings WHERE status='active'",
    )
    .fetch_all(control.raw())
    .await
    .map_err(|_| "JOBS_HOLDING_BINDINGS_UNAVAILABLE")?
    .into_iter()
    .collect::<std::collections::BTreeMap<String, String>>();
    let admission = crate::workflow_projection_worker::projection_admission_from_env()?;
    let mut holdings = Vec::new();
    for holding_id in manifest.holdings() {
        let write_config = manifest
            .database(DatabaseBinding::HoldingWrite(holding_id.to_owned()))
            .map_err(|_| "JOBS_HOLDING_DATABASE_INVALID")?;
        let read_config = manifest
            .database(DatabaseBinding::HoldingRead(holding_id.to_owned()))
            .map_err(|_| "JOBS_HOLDING_READ_DATABASE_INVALID")?;
        let write = connect_pool(&write_config, pool_limits())
            .await
            .map_err(|_| "JOBS_DATABASE_UNAVAILABLE")?;
        let read = connect_pool(&read_config, pool_limits())
            .await
            .map_err(|_| "JOBS_DATABASE_UNAVAILABLE")?;
        let proof = attest_outbox_holding(
            &write,
            holding_id,
            write_config.database_name(),
            MigrationTrack::HoldingWrite,
            &write_files,
        )
        .await
        .map_err(|_| "JOBS_SCHEMA_MISMATCH")?;
        attest_outbox_holding(
            &read,
            holding_id,
            read_config.database_name(),
            MigrationTrack::HoldingRead,
            &read_files,
        )
        .await
        .map_err(|_| "JOBS_READ_SCHEMA_MISMATCH")?;
        let holding_slug = slugs
            .get(holding_id)
            .cloned()
            .ok_or("JOBS_HOLDING_BINDING_REQUIRED")?;
        holdings.push(ProjectionHolding {
            holding_id: holding_id.to_owned(),
            holding_slug,
            write,
            read,
            attestation: proof,
            admission: admission.clone(),
        });
    }
    if holdings.is_empty() {
        return Err("JOBS_HOLDING_REQUIRED");
    }
    let beta = manifest
        .holdings()
        .filter(|holding_id| manifest.holding_is_beta(holding_id))
        .map(str::to_owned)
        .collect();
    Ok(Configuration {
        control,
        holdings,
        beta,
    })
}

fn worker_report<E: std::fmt::Display>(
    worker: &str,
    holding: Option<&str>,
    result: Result<String, E>,
) -> Value {
    match result {
        Ok(_) => json!({"worker": worker, "holdingId": holding, "ok": true}),
        Err(error) => {
            let code = error.to_string();
            eprintln!(
                "{}",
                json!({
                    "event": "jobs_worker_failed",
                    "worker": worker,
                    "holdingId": holding,
                    "code": code,
                })
            );
            json!({
                "worker": worker,
                "holdingId": holding,
                "ok": false,
                "code": code,
            })
        }
    }
}

fn graph_dispatch_report(holding_id: &str) -> Value {
    worker_report(
        "graph-dispatch",
        Some(holding_id),
        Err(GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE),
    )
}

#[cfg(feature = "existing-business")]
fn billing_error_code(error: PgTransactionError<BusinessError>) -> String {
    match error {
        PgTransactionError::Business(error) => error.code.to_owned(),
        PgTransactionError::Persistence(error) => error.code.to_owned(),
    }
}

#[cfg(feature = "existing-business")]
fn require_billing_processor<'a>(
    processor: Option<&'a dyn BillingJobProcessor>,
) -> Result<&'a dyn BillingJobProcessor, String> {
    processor.ok_or_else(|| BILLING_JOB_PROCESSOR_UNAVAILABLE.to_owned())
}

#[cfg(feature = "existing-business")]
async fn run_billing_drain(
    pool: &DatabasePool,
    holding_id: &str,
    now: TimestampMillis,
    processor: Option<&dyn BillingJobProcessor>,
) -> Result<String, String> {
    let processor = require_billing_processor(processor)?;
    let mut repository = PgBillingJobRepository::new(pool.clone());
    let outcome = drain_billing_jobs(
        &mut repository,
        processor,
        holding_id,
        now,
        BILLING_DRAIN_LIMIT,
    )
    .await
    .map_err(billing_error_code)?;
    Ok(format!(
        "claimed={} completed={} rescheduled={} attention={} skippedLocked={}",
        outcome.claimed, outcome.completed, outcome.rescheduled, outcome.attention,
        outcome.skipped_locked
    ))
}

fn wrap_scanner(raw: ScannerRaw, expected: &str) -> Value {
    let matches = !raw.ready
        || raw
            .engine
            .as_deref()
            .is_some_and(|engine| engine.starts_with(&format!("ClamAV {expected}/")));
    let kept = raw.error.clone().filter(|error| {
        ["CLAMD_", "CLAMAV_", "ERPX_CLAMD_"]
            .iter()
            .any(|prefix| error.starts_with(prefix))
    });
    let error = if !matches {
        Some("CLAMAV_ENGINE_VERSION_MISMATCH".to_owned())
    } else if kept.is_some() {
        kept
    } else if raw.error.is_some() {
        Some("CLAMD_UNAVAILABLE".to_owned())
    } else {
        None
    };
    json!({
        "enabled": raw.enabled,
        "ready": raw.ready && matches,
        "engine": raw.engine,
        "definitionUpdatedAt": raw.definition_updated_at,
        "error": error,
    })
}

fn wrap_preview(raw: PreviewRaw) -> Value {
    let kept = raw.error.clone().filter(|error| {
        error.starts_with("ERPX_HEIF_")
            || error.starts_with("ERPX_PDFTOPPM_")
            || error.starts_with("ERPX_FILES_PREVIEW_")
    });
    let error = if kept.is_some() {
        kept
    } else if raw.error.is_some() {
        Some("ATTACHMENT_PREVIEW_TOOLS_UNAVAILABLE".to_owned())
    } else {
        None
    };
    json!({"ready": raw.ready, "error": error})
}

fn attachment_details(
    scanner: ScannerRaw,
    preview: PreviewRaw,
    expected: &str,
    frozen: bool,
) -> Value {
    let scanner = wrap_scanner(scanner, expected);
    let preview = wrap_preview(preview);
    let ready = scanner["enabled"].as_bool() == Some(true)
        && scanner["ready"].as_bool() == Some(true)
        && preview["ready"].as_bool() == Some(true);
    json!({
        "ready": ready,
        "scanner": scanner,
        "preview": preview,
        "uploadFrozen": frozen,
    })
}

async fn write_heartbeat(
    control: &DatabasePool,
    clock: &Arc<dyn Clock + Send + Sync>,
) -> Result<(), &'static str> {
    match tokio::time::timeout(HEARTBEAT_TIMEOUT, write_heartbeat_inner(control, clock)).await {
        Ok(result) => result,
        Err(_) => Err("JOBS_HEARTBEAT_TIMEOUT"),
    }
}

const HEARTBEAT_UPSERT_SQL: &str = "INSERT INTO runtime_health(service,heartbeat_at,details_json) VALUES($1,$2,$3) ON CONFLICT(service) DO UPDATE SET heartbeat_at=excluded.heartbeat_at,details_json=((CASE WHEN jsonb_typeof(runtime_health.details_json::jsonb)='object' THEN runtime_health.details_json::jsonb ELSE '{}'::jsonb END)||(CASE WHEN jsonb_typeof(excluded.details_json::jsonb)='object' THEN excluded.details_json::jsonb ELSE '{}'::jsonb END))::text";

async fn write_heartbeat_inner(
    control: &DatabasePool,
    clock: &Arc<dyn Clock + Send + Sync>,
) -> Result<(), &'static str> {
    let source = EnvHealthSource::default();
    let (scanner, preview) = source.app_probes().await;
    let details = json!({
        "attachments": attachment_details(
            scanner,
            preview,
            &source.expected_clamav_version(),
            source.upload_frozen(),
        ),
    })
    .to_string();
    let now = clock.now().get();
    if now < 0 {
        return Err("JOBS_HEARTBEAT_CLOCK_INVALID");
    }
    sqlx::query(HEARTBEAT_UPSERT_SQL)
    .bind("jobs")
    .bind(now)
    .bind(details)
    .execute(control.raw())
    .await
    .map_err(|_| "JOBS_HEARTBEAT_WRITE_FAILED")?;
    Ok(())
}

async fn run_worker_cycle(
    path: &Path,
    config: &Configuration,
    clock: &Arc<dyn Clock + Send + Sync>,
    request_ai: bool,
    executive_generation: bool,
    cycle_heartbeat: bool,
) -> Vec<Value> {
    let mut reports = Vec::new();
    if cycle_heartbeat {
        reports.push(worker_report(
            "jobs-heartbeat",
            None,
            write_heartbeat(&config.control, clock)
                .await
                .map(|_| "ok".to_owned()),
        ));
    }
    for holding in &config.holdings {
        let holding_id = &holding.holding_id;
        if !config.beta.contains(holding_id) {
            reports.push(worker_report(
                "position-gpo",
                Some(holding_id),
                position_gpo_worker::run_once_file(path, holding_id).await,
            ));
        }
        reports.push(worker_report(
            "sales-notification",
            Some(holding_id),
            sales_notification_worker::run_once_file(path, holding_id).await,
        ));
        reports.push(worker_report(
            "customer-portal-invitation",
            Some(holding_id),
            customer_portal_invitation_worker::run_once_file(path, holding_id).await,
        ));
        reports.push(worker_report(
            "pos-complete-sale",
            Some(holding_id),
            pos_stripe_worker::run_once_file(path, holding_id).await,
        ));
        #[cfg(feature = "existing-business")]
        reports.push(worker_report(
            "billing",
            Some(holding_id),
            run_billing_drain(&config.control, holding_id, clock.now(), None).await,
        ));
        reports.push(graph_dispatch_report(holding_id));
        if request_ai {
            reports.push(worker_report(
                "request-ai",
                Some(holding_id),
                records_request_ai::worker::run_once_with_slug_file(
                    path,
                    holding_id,
                    &holding.holding_slug,
                    None,
                )
                .await,
            ));
        }
        if executive_generation {
            reports.push(worker_report(
                "executive-generation",
                Some(holding_id),
                executive_generation_worker::run_once_with_slug_file(
                    path,
                    holding_id,
                    &holding.holding_slug,
                )
                .await,
            ));
        }
    }
    reports.push(worker_report(
        "user-management",
        None,
        user_management_worker::run_all_file(path).await,
    ));
    #[cfg(feature = "existing-business")]
    reports.push(worker_report(
        "beta-webhook-legacy",
        None,
        crate::beta_webhook::drain_legacy_beta_events(&config.control, clock.clone())
            .await
            .map(|report| {
                format!(
                    "examined={} acknowledged={} retried={}",
                    report.examined, report.acknowledged, report.retried
                )
            })
            .map_err(|error| error.code),
    ));
    reports
}

fn pass_json(report: &erpx_platform_runtime_server::public::postgres::OutboxPassReport) -> Value {
    json!({
        "passes": 1,
        "completed": report.completed,
        "retried": report.retried,
        "deadLettered": report.dead_lettered,
        "rejected": report.rejected,
    })
}

/// Run one attested projection pass plus one bounded cycle of every native
/// worker that the jobs-role manifest fully configures.
pub async fn run_once_file(path: &Path) -> Result<String, &'static str> {
    let config = open(path).await?;
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(SystemAccountClock);
    workflow_projection_worker::record_projection_attestation(
        &config.control,
        config.holdings.clone(),
        clock.clone(),
    )
    .await?;
    let worker_clock = clock.clone();
    let report =
        workflow_projection_worker::run_workflow_projection_once(config.holdings.clone(), clock)
            .await?;
    let workers = run_worker_cycle(path, &config, &worker_clock, true, true, true).await;
    config.close().await;
    Ok(json!({"supervisor": pass_json(&report), "workers": workers}).to_string())
}

/// Run the native jobs supervisor until shutdown. Worker-cycle failures are
/// logged per worker and never stop the attested outbox supervisor; a
/// supervisor failure ends the process so the service manager can restart it.
pub async fn run_loop_file(
    path: &Path,
    shutdown: impl std::future::Future<Output = ()> + Send,
) -> Result<(), &'static str> {
    let config = open(path).await?;
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(SystemAccountClock);
    workflow_projection_worker::record_projection_attestation(
        &config.control,
        config.holdings.clone(),
        clock.clone(),
    )
    .await?;
    eprintln!(
        "{}",
        json!({"event": "jobs_started", "holdings": config.holdings.len()})
    );
    let (stop, mut stopped) = watch::channel(false);
    let holdings = config.holdings.clone();
    let worker_clock = clock.clone();
    let mut supervisor = tokio::spawn(async move {
        workflow_projection_worker::run_workflow_projection_supervisor(
            holdings,
            clock,
            async move {
                let _ = stopped.changed().await;
            },
        )
        .await
    });
    let mut shutdown = Box::pin(shutdown);
    let mut ticker = tokio::time::interval(CYCLE);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut ticks = 0_u64;
    let outcome = loop {
        tokio::select! {
            _ = &mut shutdown => {
                let _ = stop.send(true);
                break supervisor
                    .await
                    .map_err(|_| "JOBS_SUPERVISOR_PANICKED")
                    .and_then(|result| result);
            }
            result = &mut supervisor => {
                break result
                    .map_err(|_| "JOBS_SUPERVISOR_PANICKED")
                    .and_then(|result| result);
            }
            _ = ticker.tick() => {
                // The AI drains poll the provider on the retained 120s cadence;
                // directory reconciliation stays on every 10s tick.
                let ai_due = ticks % 12 == 0;
                let _ =
                    run_worker_cycle(path, &config, &worker_clock, ai_due, ai_due, true).await;
                ticks = ticks.wrapping_add(1);
            }
        }
    };
    config.close().await;
    outcome
}

#[cfg(test)]
mod tests {
    use super::{
        GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE, HEARTBEAT_UPSERT_SQL, HEALTH_FRESH_MILLIS,
        HEARTBEAT_TIMEOUT, PreviewRaw, ScannerRaw, attachment_details, graph_dispatch_report,
    };

    fn scanner(ready: bool, engine: Option<&str>, error: Option<&str>) -> ScannerRaw {
        ScannerRaw {
            enabled: true,
            ready,
            engine: engine.map(str::to_owned),
            definition_updated_at: Some(1_700_000_000_000),
            error: error.map(str::to_owned),
        }
    }

    fn preview(ready: bool, error: Option<&str>) -> PreviewRaw {
        PreviewRaw {
            ready,
            error: error.map(str::to_owned),
        }
    }

    #[test]
    fn ready_only_when_scanner_and_preview_ready() {
        let ok = scanner(true, Some("ClamAV 1.5.4/30421"), None);
        let details = attachment_details(ok.clone(), preview(true, None), "1.5.4", true);
        assert_eq!(details["ready"], true);
        assert_eq!(details["uploadFrozen"], true);
        assert_eq!(details["scanner"]["enabled"], true);
        assert_eq!(details["scanner"]["ready"], true);
        assert_eq!(
            details["scanner"]["definitionUpdatedAt"],
            1_700_000_000_000_i64
        );
        assert_eq!(details["scanner"]["error"], serde_json::Value::Null);
        assert_eq!(details["preview"]["ready"], true);
        let thawed = attachment_details(ok, preview(true, None), "1.5.4", false);
        assert_eq!(thawed["ready"], true);
        assert_eq!(thawed["uploadFrozen"], false);
    }

    #[test]
    fn scanner_or_preview_down_is_not_ready() {
        let down = scanner(false, None, Some("CLAMD_TIMEOUT"));
        let details = attachment_details(down, preview(true, None), "1.5.4", false);
        assert_eq!(details["ready"], false);
        assert_eq!(details["scanner"]["ready"], false);
        assert_eq!(details["scanner"]["error"], "CLAMD_TIMEOUT");
        let ok = scanner(true, Some("ClamAV 1.5.4/30421"), None);
        let details = attachment_details(ok, preview(false, Some("boom")), "1.5.4", false);
        assert_eq!(details["ready"], false);
        assert_eq!(details["preview"]["ready"], false);
        assert_eq!(
            details["preview"]["error"],
            "ATTACHMENT_PREVIEW_TOOLS_UNAVAILABLE"
        );
    }

    #[test]
    fn disabled_scanner_is_not_ready() {
        let mut raw = scanner(true, Some("ClamAV 1.5.4/30421"), None);
        raw.enabled = false;
        let details = attachment_details(raw, preview(true, None), "1.5.4", false);
        assert_eq!(details["scanner"]["enabled"], false);
        assert_eq!(details["scanner"]["ready"], true);
        assert_eq!(details["ready"], false);
    }

    #[test]
    fn engine_mismatch_fails_closed() {
        let stale = scanner(true, Some("ClamAV 9.9.9/1"), None);
        let details = attachment_details(stale, preview(true, None), "1.5.4", false);
        assert_eq!(details["scanner"]["ready"], false);
        assert_eq!(
            details["scanner"]["error"],
            "CLAMAV_ENGINE_VERSION_MISMATCH"
        );
        assert_eq!(details["ready"], false);
        let silent = scanner(true, None, None);
        let details = attachment_details(silent, preview(true, None), "1.5.4", false);
        assert_eq!(details["scanner"]["ready"], false);
        assert_eq!(
            details["scanner"]["error"],
            "CLAMAV_ENGINE_VERSION_MISMATCH"
        );
        assert_eq!(details["ready"], false);
    }

    #[test]
    fn errors_are_bounded_without_paths() {
        let leaky = scanner(
            false,
            None,
            Some("connect /private/secret/clamd.sock failed"),
        );
        let details = attachment_details(leaky, preview(true, None), "1.5.4", false);
        assert_eq!(details["scanner"]["error"], "CLAMD_UNAVAILABLE");
        let ok = scanner(true, Some("ClamAV 1.5.4/30421"), None);
        let details = attachment_details(
            ok,
            preview(false, Some("/opt/homebrew/bin/pdftoppm missing")),
            "1.5.4",
            false,
        );
        assert_eq!(
            details["preview"]["error"],
            "ATTACHMENT_PREVIEW_TOOLS_UNAVAILABLE"
        );
        let ok = scanner(true, Some("ClamAV 1.5.4/30421"), None);
        let details = attachment_details(
            ok,
            preview(false, Some("ERPX_HEIF_CONVERT_ABSOLUTE_REQUIRED")),
            "1.5.4",
            false,
        );
        assert_eq!(
            details["preview"]["error"],
            "ERPX_HEIF_CONVERT_ABSOLUTE_REQUIRED"
        );
    }

    #[test]
    fn graph_dispatch_sender_unavailable_is_named_not_success() {
        let report = graph_dispatch_report("holding-1");
        assert_eq!(report["worker"], "graph-dispatch");
        assert_eq!(report["holdingId"], "holding-1");
        assert_eq!(report["ok"], false);
        assert_eq!(
            report["code"],
            GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE
        );
        assert_eq!(
            GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE,
            "GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE"
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn billing_processor_absent_fails_closed() {
        use super::require_billing_processor;
        use erpx_billing_server::public::jobs::BillingJobProcessor;
        let absent: Option<&dyn BillingJobProcessor> = None;
        let error = require_billing_processor(absent)
            .err()
            .expect("absent processor fails closed");
        assert_eq!(error, "BILLING_JOB_PROCESSOR_UNAVAILABLE");
        assert_eq!(
            super::BILLING_JOB_PROCESSOR_UNAVAILABLE,
            "BILLING_JOB_PROCESSOR_UNAVAILABLE"
        );
        assert_eq!(super::BILLING_DRAIN_LIMIT, 10);
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn billing_repository_sql_matches_owner_binds() {
        use erpx_billing_server::public::jobs::{BillingJobRepository, PgBillingJobRepository};
        use erpx_platform_runtime_server::public::postgres::{
            PersistenceError, PgTransactionError,
        };
        use erpx_platform_shared_server::public::{BusinessError, FailureKind};

        fn assert_repository<R: BillingJobRepository<Error = PgTransactionError<BusinessError>>>() {}
        assert_repository::<PgBillingJobRepository>();
        assert_eq!(
            super::billing_error_code(PgTransactionError::Business(BusinessError::new(
                FailureKind::Conflict,
                "BILLING_JOB_LEASE_STALE",
                "Billing job lease is stale.",
            ))),
            "BILLING_JOB_LEASE_STALE"
        );
        assert_eq!(
            super::billing_error_code(PgTransactionError::Persistence(
                PersistenceError::new("BILLING_JOB_TENANT_LOCK_REQUIRED")
            )),
            "BILLING_JOB_TENANT_LOCK_REQUIRED"
        );
    }

    #[test]
    fn heartbeat_write_is_bounded_inside_freshness_window() {
        assert_eq!(HEALTH_FRESH_MILLIS, 45_000);
        assert_eq!(HEARTBEAT_TIMEOUT, std::time::Duration::from_secs(20));
        assert!(HEARTBEAT_TIMEOUT < std::time::Duration::from_millis(HEALTH_FRESH_MILLIS as u64));
    }

    #[test]
    fn heartbeat_upsert_preserves_siblings_replaces_attachments() {
        let sql = HEARTBEAT_UPSERT_SQL;
        assert!(sql.contains("ON CONFLICT(service) DO UPDATE SET heartbeat_at=excluded.heartbeat_at"));
        assert!(sql.contains("details_json=(("));
        assert_eq!(sql.matches("jsonb_typeof(").count(), 2);
        assert_eq!(sql.matches("ELSE '{}'::jsonb").count(), 2);
        let existing = sql
            .find("runtime_health.details_json::jsonb")
            .expect("existing operand");
        let merge = sql.find("||").expect("concat");
        let excluded = sql
            .find("excluded.details_json::jsonb")
            .expect("excluded operand");
        assert!(existing < merge && merge < excluded);
        assert!(sql.ends_with(")::text"));
    }
}
