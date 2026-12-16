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
use erpx_platform_shared_server::public::Clock;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

const CYCLE: Duration = Duration::from_secs(10);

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
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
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

async fn run_worker_cycle(
    path: &Path,
    config: &Configuration,
    clock: &Arc<dyn Clock + Send + Sync>,
    request_ai: bool,
    executive_generation: bool,
) -> Vec<Value> {
    let mut reports = Vec::new();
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
    let workers = run_worker_cycle(path, &config, &worker_clock, true, true).await;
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
                break supervisor.await.map_err(|_| "JOBS_SUPERVISOR_PANICKED")?;
            }
            result = &mut supervisor => {
                break result.map_err(|_| "JOBS_SUPERVISOR_PANICKED")?;
            }
            _ = ticker.tick() => {
                // The AI drains poll the provider on the retained 120s cadence;
                // directory reconciliation stays on every 10s tick.
                let ai_due = ticks % 12 == 0;
                let _ = run_worker_cycle(path, &config, &worker_clock, ai_due, ai_due).await;
                ticks = ticks.wrapping_add(1);
            }
        }
    };
    config.close().await;
    outcome
}
