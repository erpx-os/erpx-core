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
#[cfg(feature = "position-gpo-connector")]
use crate::directory_operation_worker;
use crate::user_management_worker;
use crate::workflow_projection_worker::ProjectionHolding;
use crate::{
    customer_portal_invitation_worker, executive_generation_worker, people_lifecycle_worker,
    pos_stripe_worker, position_gpo_worker, provisioning_worker, sales_notification_worker,
    workflow_projection_worker,
};
use erpx_identity_access_server::public::SystemAccountClock;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseBinding, DatabaseManifest, DatabasePool, MigrationTrack, PoolLimits,
    attest_outbox_holding, connect_pool, load_migrations,
};
use erpx_platform_runtime_server::public::{EnvHealthSource, HealthSource, PreviewRaw, ScannerRaw};
#[cfg(test)]
use erpx_platform_runtime_server::public::HEALTH_FRESH_MILLIS;
use erpx_platform_shared_server::public::Clock;
#[cfg(feature = "existing-business")]
use erpx_billing_server::public::jobs::{
    BillingJobEvidencePort, BillingJobProcessor, BillingJobProviderPort,
    ConcreteBillingJobProcessor, DrainOutcome, PgBillingJobEvidence, PgBillingJobRepository,
    drain_billing_jobs,
};
#[cfg(feature = "existing-business")]
use crate::graph_wake::{WakeConfig, WakeKind, WakeReport, wake_due_once};
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::{BusinessError, CompanyId, HoldingId, TimestampMillis};
#[cfg(feature = "existing-business")]
use erpx_workflow_server::public::graph_approval::{
    ApprovalDecision, ApprovalStatus, PgGraphApprovalStore,
};
#[cfg(feature = "existing-business")]
use erpx_workflow_server::public::graph_revision::PgGraphRevisionStore;
#[cfg(feature = "existing-business")]
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

const CYCLE: Duration = Duration::from_secs(10);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(20);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(30);
const GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE: &str = "GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE";
#[cfg(feature = "existing-business")]
const GRAPH_WAKE_LIMIT: i64 = 10;
#[cfg(feature = "existing-business")]
const GRAPH_WAKE_CLAIM_SPAN_MS: i64 = 60_000;
#[cfg(feature = "existing-business")]
const GRAPH_WAKE_LEASE_SPAN_MS: i64 = 600_000;
#[cfg(feature = "existing-business")]
static GRAPH_WAKE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "existing-business")]
const GRAPH_VIP_LIMIT: i64 = 10;
#[cfg(feature = "existing-business")]
const GRAPH_VIP_SOURCE_UNAVAILABLE: &str = "GRAPH_APPROVED_VIP_SOURCE_UNAVAILABLE";
#[cfg(feature = "existing-business")]
const GRAPH_VIP_GRANT_UNAVAILABLE: &str = "GRAPH_APPROVED_VIP_GRANT_SOURCE_UNAVAILABLE";
#[cfg(feature = "existing-business")]
const BILLING_JOB_PROCESSOR_UNAVAILABLE: &str = "BILLING_JOB_PROCESSOR_UNAVAILABLE";
#[cfg(feature = "existing-business")]
const BILLING_DRAIN_LIMIT: u32 = 10;
#[cfg(feature = "existing-business")]
const BILLING_NATIVE_EXCLUSIVE_OWNER_REQUIRED: &str = "BILLING_NATIVE_EXCLUSIVE_OWNER_REQUIRED";
#[cfg(feature = "existing-business")]
const BILLING_SANDBOX_PROVIDER_UNAVAILABLE: &str = "BILLING_SANDBOX_PROVIDER_UNAVAILABLE";
#[cfg(feature = "existing-business")]
const BILLING_DRAIN_OWNER_INVALID: &str = "BILLING_DRAIN_OWNER_INVALID";

#[derive(Clone)]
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

type SeenFailures = BTreeSet<(String, String)>;

fn cancelled(cancel: &watch::Receiver<bool>) -> bool {
    *cancel.borrow()
}

fn worker_report_seen<E: std::fmt::Display>(
    worker: &str,
    holding: Option<&str>,
    result: Result<String, E>,
    seen: &mut SeenFailures,
) -> Value {
    match result {
        Ok(detail) => json!({"worker": worker, "holdingId": holding, "ok": true, "detail": detail}),
        Err(error) => {
            let code = error.to_string();
            if seen.insert((worker.to_owned(), code.clone())) {
                eprintln!(
                    "{}",
                    json!({
                        "event": "jobs_worker_failed",
                        "worker": worker,
                        "holdingId": holding,
                        "code": code,
                    })
                );
            }
            json!({
                "worker": worker,
                "holdingId": holding,
                "ok": false,
                "code": code,
            })
        }
    }
}

const GRAPH_PENDING_SQL: &str = "SELECT EXISTS(SELECT 1 FROM outbox_events o WHERE o.aggregate_type='graph_run' AND o.published_at IS NULL AND o.processed_at IS NULL AND o.dead_letter_at IS NULL AND NOT erpx_native_outbox_owned(o) AND o.graph_uncertain_at IS NULL AND NOT ((o.graph_claim_token IS NULL) <> (o.graph_claim_until IS NULL)) AND NOT (o.graph_claim_token IS NOT NULL AND o.graph_claim_until >= (extract(epoch FROM clock_timestamp()) * 1000)::bigint))";

async fn graph_pending(pool: &DatabasePool) -> bool {
    sqlx::query_scalar::<_, bool>(GRAPH_PENDING_SQL)
        .fetch_one(pool.raw())
        .await
        .unwrap_or(true)
}

fn graph_dispatch_report_seen(
    holding_id: &str,
    pending: bool,
    seen: &mut SeenFailures,
) -> Option<Value> {
    pending.then(|| {
        worker_report_seen(
            "graph-dispatch",
            Some(holding_id),
            Err(GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE),
            seen,
        )
    })
}

#[cfg(feature = "existing-business")]
fn graph_wake_config() -> WakeConfig {
    let seq = GRAPH_WAKE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let pid = std::process::id();
    WakeConfig {
        worker_id: format!("jobs-graph-timer-{pid}"),
        owner_token: format!("jobs-graph-timer-{pid}-{seq}"),
        limit: GRAPH_WAKE_LIMIT,
        claim_span_ms: GRAPH_WAKE_CLAIM_SPAN_MS,
        lease_span_ms: GRAPH_WAKE_LEASE_SPAN_MS,
    }
}

#[cfg(feature = "existing-business")]
fn graph_wake_detail(reports: &[WakeReport]) -> String {
    let (mut resumed, mut replayed, mut deferred, mut cancelled, mut stale) = (0, 0, 0, 0, 0);
    for report in reports {
        match report.kind {
            WakeKind::Resumed => resumed += 1,
            WakeKind::ResumedReplayed => replayed += 1,
            WakeKind::Deferred { .. } => deferred += 1,
            WakeKind::Cancelled { .. } => cancelled += 1,
            WakeKind::Stale => stale += 1,
        }
    }
    format!(
        "claimed={} resumed={} replayed={} deferred={} cancelled={} stale={}",
        reports.len(),
        resumed,
        replayed,
        deferred,
        cancelled,
        stale
    )
}

#[cfg(feature = "existing-business")]
fn graph_wake_error_code(error: PgTransactionError<BusinessError>) -> String {
    match error {
        PgTransactionError::Business(error) => error.code.to_owned(),
        PgTransactionError::Persistence(error) => error.code.to_owned(),
    }
}

#[cfg(feature = "existing-business")]
async fn run_graph_wake(
    pool: &DatabasePool,
    clock: &Arc<dyn Clock + Send + Sync>,
) -> Result<String, String> {
    let reports = wake_due_once(pool, &**clock, &graph_wake_config())
        .await
        .map_err(graph_wake_error_code)?;
    Ok(graph_wake_detail(&reports))
}

#[cfg(feature = "existing-business")]
const GRAPH_VIP_SQL: &str = "SELECT a.company_id,a.product,a.workflow,a.run_key,a.node_id,a.iteration FROM workflow_graph_approvals a JOIN workflow_graph_runs r ON r.company_id=a.company_id AND r.product=a.product AND r.workflow=a.workflow AND r.run_key=a.run_key WHERE a.state->>'status'='approved' AND a.state->>'decision'='approve' AND r.cursor_node=a.node_id AND r.status IN ('pending','running','paused') AND (r.lease_until IS NULL OR r.lease_until<(extract(epoch FROM clock_timestamp())*1000)::bigint) ORDER BY a.company_id,a.product,a.workflow,a.run_key,a.node_id,a.iteration LIMIT $1";

#[cfg(feature = "existing-business")]
fn vip_verified(
    approved: bool,
    approve: bool,
    decider: bool,
    key: bool,
    decided_at: Option<i64>,
    expires_at: i64,
    revision: u64,
    now: i64,
) -> bool {
    now > 0
        && approved
        && approve
        && decider
        && key
        && revision != 0
        && decided_at.is_some_and(|decided_at| decided_at <= now && now < expires_at)
}

#[cfg(feature = "existing-business")]
fn graph_vip_detail(candidates: usize, verified: usize) -> String {
    format!("candidates={candidates} verified={verified}")
}

#[cfg(feature = "existing-business")]
async fn run_graph_vip(
    pool: &DatabasePool,
    clock: &Arc<dyn Clock + Send + Sync>,
) -> Result<String, String> {
    let rows = sqlx::query_as::<_, (String, String, String, String, String, i64)>(GRAPH_VIP_SQL)
        .bind(GRAPH_VIP_LIMIT)
        .fetch_all(pool.raw())
        .await
        .map_err(|_| GRAPH_VIP_SOURCE_UNAVAILABLE.to_owned())?;
    let candidates = rows.len();
    let now = clock.now().get();
    let runs = PgGraphRunStore::new();
    let revisions = PgGraphRevisionStore::new();
    let approvals = PgGraphApprovalStore::new();
    let mut verified = 0_usize;
    for (company, product, workflow, run_key, node_id, iteration) in rows {
        let Ok(company) = CompanyId::new(company) else {
            continue;
        };
        let Ok(iteration) = u32::try_from(iteration) else {
            continue;
        };
        let scope = GraphRunScope {
            company,
            product,
            workflow,
            run_key,
        };
        let mut tx = match pool.raw().begin().await {
            Ok(tx) => tx,
            Err(_) => return Err(GRAPH_VIP_SOURCE_UNAVAILABLE.to_owned()),
        };
        let ready = match runs.load(&mut tx, &scope).await {
            Ok(Some(run))
                if run.cursor_node.as_deref() == Some(node_id.as_str())
                    && matches!(run.status.as_str(), "pending" | "running" | "paused")
                    && !run.checkpoint.is_finished() =>
            {
                let revision = revisions
                    .revision(
                        &mut tx,
                        &scope.company,
                        &scope.product,
                        &scope.workflow,
                        run.version,
                    )
                    .await;
                match revision {
                    Ok(Some(revision))
                        if revision.validate().is_ok()
                            && run.checkpoint.verify_document(&revision.document).is_ok()
                            && revision.document.node(&node_id).is_some() =>
                    {
                        match approvals.load_locked(&mut tx, &scope, &node_id, iteration).await {
                            Ok(Some(state)) => {
                                let scope = state.scope();
                                scope.tenant_id() == run.company.as_str()
                                    && scope.run_id() == run.run_key
                                    && scope.node_id() == node_id.as_str()
                                    && scope.iteration() == iteration
                                    && state.pin().graph_revision()
                                        == u64::try_from(run.version).unwrap_or(0)
                                    && vip_verified(
                                        state.status() == ApprovalStatus::Approved,
                                        state.decision() == Some(ApprovalDecision::Approve),
                                        state
                                            .decided_by()
                                            .is_some_and(|decider| !decider.trim().is_empty()),
                                        state
                                            .decision_key()
                                            .is_some_and(|key| !key.trim().is_empty()),
                                        state.decided_at(),
                                        state.expires_at(),
                                        state.revision(),
                                        now,
                                    )
                                    && state.resume().is_ok()
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        let _ = tx.rollback().await;
        if ready {
            verified += 1;
        }
    }
    if verified > 0 {
        Err(GRAPH_VIP_GRANT_UNAVAILABLE.to_owned())
    } else {
        Ok(graph_vip_detail(candidates, verified))
    }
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
fn billing_promptpay(
    config: bool,
    sandbox: bool,
    promptpay: bool,
) -> Result<bool, &'static str> {
    if !config {
        return Err(BILLING_NATIVE_EXCLUSIVE_OWNER_REQUIRED);
    }
    if !sandbox {
        return Err(BILLING_SANDBOX_PROVIDER_UNAVAILABLE);
    }
    Ok(promptpay)
}

#[cfg(feature = "existing-business")]
fn billing_drain_owner(raw: Option<&str>) -> Result<bool, &'static str> {
    match raw {
        None | Some("typescript") => Ok(false),
        Some("rust-sandbox") => Ok(true),
        Some(_) => Err(BILLING_DRAIN_OWNER_INVALID),
    }
}

#[cfg(feature = "existing-business")]
fn billing_gate(
    owner: Option<&str>,
    config: bool,
    sandbox: bool,
    promptpay: bool,
) -> Result<Option<bool>, &'static str> {
    if !billing_drain_owner(owner)? {
        return Ok(None);
    }
    billing_promptpay(config, sandbox, promptpay).map(Some)
}

#[cfg(feature = "existing-business")]
fn billing_gate_from_env() -> Result<Option<bool>, String> {
    let owner = match std::env::var("ERPX_BILLING_DRAIN_OWNER") {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err(BILLING_DRAIN_OWNER_INVALID.to_owned());
        }
        Err(std::env::VarError::NotPresent) => None,
    };
    billing_gate(
        owner.as_deref(),
        std::env::var_os("ERPX_NATIVE_BILLING_CONFIG").is_some(),
        std::env::var("STRIPE_SECRET_KEY").is_ok_and(|key| key.starts_with("sk_test_")),
        std::env::var("ERPX_BILLING_PROMPTPAY_SANDBOX").is_ok_and(|value| value == "true"),
    )
    .map_err(str::to_owned)
}

#[cfg(feature = "legal-document-worker")]
fn legal_documents_config() -> Result<Option<String>, &'static str> {
    legal_documents_config_from(std::env::var("ERPX_LEGAL_RUNTIME_WORKER_CONFIG"))
}

#[cfg(feature = "legal-document-worker")]
fn legal_documents_config_from(
    raw: Result<String, std::env::VarError>,
) -> Result<Option<String>, &'static str> {
    match raw {
        Ok(value) if value.is_empty() => Err("LEGAL_RUNTIME_WORKER_CONFIGURATION_INVALID"),
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err("LEGAL_RUNTIME_WORKER_CONFIGURATION_INVALID")
        }
        Err(std::env::VarError::NotPresent) => Ok(None),
    }
}

#[cfg(feature = "legal-document-worker")]
const LEGAL_DOCUMENTS_OWNER_INVALID: &str = "LEGAL_DOCUMENTS_OWNER_INVALID";

#[cfg(feature = "legal-document-worker")]
fn legal_documents_owner(raw: Option<&str>) -> Result<bool, &'static str> {
    match raw {
        None | Some("typescript") => Ok(false),
        Some("rust") => Ok(true),
        Some(_) => Err(LEGAL_DOCUMENTS_OWNER_INVALID),
    }
}

#[cfg(feature = "legal-document-worker")]
fn legal_documents_owner_from_env() -> Result<bool, &'static str> {
    match std::env::var("ERPX_LEGAL_DOCUMENTS_OWNER") {
        Ok(value) => legal_documents_owner(Some(&value)),
        Err(std::env::VarError::NotUnicode(_)) => Err(LEGAL_DOCUMENTS_OWNER_INVALID),
        Err(std::env::VarError::NotPresent) => legal_documents_owner(None),
    }
}

#[cfg(feature = "existing-business")]
pub fn bind_billing_processor<P, E>(
    provider: Option<P>,
    evidence: Option<E>,
    promptpay: bool,
    projection_enabled: bool,
) -> Result<ConcreteBillingJobProcessor<P, E>, String>
where
    P: BillingJobProviderPort,
    E: BillingJobEvidencePort,
{
    ConcreteBillingJobProcessor::new(provider, evidence, promptpay, projection_enabled)
        .map_err(|error| error.code.to_owned())
}

#[cfg(feature = "existing-business")]
fn billing_evidence(
    control: &DatabasePool,
    finance: &DatabasePool,
    holding_id: &str,
) -> Option<PgBillingJobEvidence> {
    HoldingId::new(holding_id).ok().map(|holding_id| {
        PgBillingJobEvidence::with_finance(control.clone(), holding_id, finance.clone())
    })
}

#[cfg(feature = "existing-business")]
fn billing_outcome_report(outcome: &DrainOutcome) -> String {
    format!(
        "claimed={} completed={} rescheduled={} attention={} eventsApplied={} eventsRescheduled={} mirrored={} skippedLocked={}",
        outcome.claimed,
        outcome.completed,
        outcome.rescheduled,
        outcome.attention,
        outcome.events_applied,
        outcome.events_rescheduled,
        outcome.mirrored,
        outcome.skipped_locked
    )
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
    Ok(billing_outcome_report(&outcome))
}

fn wrap_scanner(raw: ScannerRaw, expected: &str) -> Value {
    let matches = !raw.ready
        || raw
            .engine
            .as_deref()
            .is_some_and(|engine| engine.starts_with(&format!("ClamAV {expected}/")));
    let kept = raw.error.clone().filter(|error| {
        [
            "CLAMD_",
            "CLAMAV_",
            "CLAMSCAN_",
            "ERPX_CLAMD_",
            "ERPX_CLAMAV_",
            "ERPX_CLAMSCAN_",
        ]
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
    people_lifecycle: bool,
    cycle_heartbeat: bool,
    cancel: &watch::Receiver<bool>,
    seen: &mut SeenFailures,
) -> Vec<Value> {
    let mut reports = Vec::new();
    if cancelled(cancel) {
        return reports;
    }
    if cycle_heartbeat {
        reports.push(worker_report_seen(
            "jobs-heartbeat",
            None,
            write_heartbeat(&config.control, clock)
                .await
                .map(|_| "ok".to_owned()),
            seen,
        ));
    }
    for holding in &config.holdings {
        let holding_id = &holding.holding_id;
        if cancelled(cancel) {
            return reports;
        }
        if !config.beta.contains(holding_id) {
            if cancelled(cancel) {
                return reports;
            }
            reports.push(worker_report_seen(
                "position-gpo",
                Some(holding_id),
                position_gpo_worker::run_once_file(path, holding_id).await,
                seen,
            ));
            #[cfg(feature = "position-gpo-connector")]
            {
                if cancelled(cancel) {
                    return reports;
                }
                let companies = sqlx::query_scalar::<_, String>(
                    "SELECT DISTINCT company_id FROM people_directory_operations WHERE status IN ('queued','retry','running','pending_review') ORDER BY company_id",
                )
                .fetch_all(holding.write.raw())
                .await
                .map_err(|_| "DIRECTORY_OPERATION_PERSISTENCE_UNAVAILABLE");
                match companies {
                    Ok(companies) => {
                        for company in companies.iter().filter(|company| !company.is_empty()) {
                            if cancelled(cancel) {
                                return reports;
                            }
                            reports.push(worker_report_seen(
                                "directory-operations",
                                Some(holding_id),
                                directory_operation_worker::run_once_file(path, company).await,
                                seen,
                            ));
                        }
                    }
                    Err(error) => {
                        reports.push(worker_report_seen(
                            "directory-operations",
                            Some(holding_id),
                            Err(error),
                            seen,
                        ));
                    }
                }
            }
            if cancelled(cancel) {
                return reports;
            }
            reports.push(worker_report_seen(
                "provisioning",
                Some(holding_id),
                provisioning_worker::run_once_file(path, holding_id).await,
                seen,
            ));
            if people_lifecycle {
                if cancelled(cancel) {
                    return reports;
                }
                reports.push(worker_report_seen(
                    "people-lifecycle",
                    Some(holding_id),
                    people_lifecycle_worker::run_once_file(path, holding_id).await,
                    seen,
                ));
            }
        }
        if cancelled(cancel) {
            return reports;
        }
        reports.push(worker_report_seen(
            "sales-notification",
            Some(holding_id),
            sales_notification_worker::run_once_file(path, holding_id).await,
            seen,
        ));
        if cancelled(cancel) {
            return reports;
        }
        reports.push(worker_report_seen(
            "customer-portal-invitation",
            Some(holding_id),
            customer_portal_invitation_worker::run_once_file(path, holding_id).await,
            seen,
        ));
        if cancelled(cancel) {
            return reports;
        }
        reports.push(worker_report_seen(
            "pos-complete-sale",
            Some(holding_id),
            pos_stripe_worker::run_once_file(path, holding_id).await,
            seen,
        ));
        if cancelled(cancel) {
            return reports;
        }
        #[cfg(feature = "legal-document-worker")]
        {
            if cancelled(cancel) {
                return reports;
            }
            match legal_documents_owner_from_env() {
                Ok(true) => match legal_documents_config() {
                    Ok(Some(configuration)) => {
                        reports.push(worker_report_seen(
                            "legal-documents",
                            Some(holding_id),
                            crate::legal_runtime_worker::run_owned_once_file(
                                Path::new(&configuration),
                                Some(holding_id),
                            )
                            .await
                            .map(|outcome| outcome.to_string()),
                            seen,
                        ));
                    }
                    Ok(None) | Err(_) => {
                        reports.push(worker_report_seen(
                            "legal-documents",
                            Some(holding_id),
                            Err("LEGAL_RUNTIME_WORKER_CONFIGURATION_INVALID"),
                            seen,
                        ));
                    }
                },
                Ok(false) => {}
                Err(code) => {
                    reports.push(worker_report_seen(
                        "legal-documents",
                        Some(holding_id),
                        Err(code),
                        seen,
                    ));
                }
            }
        }
        #[cfg(feature = "existing-business")]
        match billing_gate_from_env() {
            Ok(Some(promptpay)) => {
                let result = match bind_billing_processor(
                    crate::billing_stripe::SandboxBillingJobProvider::from_env().ok(),
                    billing_evidence(&config.control, &holding.write, holding_id),
                    promptpay,
                    true,
                ) {
                    Ok(processor) => {
                        run_billing_drain(
                            &config.control,
                            holding_id,
                            clock.now(),
                            Some(&processor),
                        )
                        .await
                    }
                    Err(code) => Err(code),
                };
                reports.push(worker_report_seen(
                    "billing",
                    Some(holding_id),
                    result,
                    seen,
                ));
            }
            Ok(None) => {}
            Err(code) => {
                reports.push(worker_report_seen(
                    "billing",
                    Some(holding_id),
                    Err(code),
                    seen,
                ));
            }
        }
        #[cfg(feature = "existing-business")]
        {
            if cancelled(cancel) {
                return reports;
            }
            reports.push(worker_report_seen(
                "graph-timer-wake",
                Some(holding_id),
                run_graph_wake(&holding.write, clock).await,
                seen,
            ));
        }
        #[cfg(feature = "existing-business")]
        {
            if cancelled(cancel) {
                return reports;
            }
            reports.push(worker_report_seen(
                "graph-approved-vip",
                Some(holding_id),
                run_graph_vip(&holding.write, clock).await,
                seen,
            ));
        }
        if cancelled(cancel) {
            return reports;
        }
        if let Some(report) = graph_dispatch_report_seen(
            holding_id,
            graph_pending(&holding.write).await,
            seen,
        ) {
            reports.push(report);
        }
        if request_ai {
            if cancelled(cancel) {
                return reports;
            }
            reports.push(worker_report_seen(
                "request-ai",
                Some(holding_id),
                records_request_ai::worker::run_once_with_slug_file(
                    path,
                    holding_id,
                    &holding.holding_slug,
                    None,
                )
                .await,
                seen,
            ));
        }
        if executive_generation {
            if cancelled(cancel) {
                return reports;
            }
            reports.push(worker_report_seen(
                "executive-generation",
                Some(holding_id),
                executive_generation_worker::run_once_with_slug_file(
                    path,
                    holding_id,
                    &holding.holding_slug,
                )
                .await,
                seen,
            ));
        }
    }
    if cancelled(cancel) {
        return reports;
    }
    reports.push(worker_report_seen(
        "user-management",
        None,
        user_management_worker::run_all_file(path).await,
        seen,
    ));
    if cancelled(cancel) {
        return reports;
    }
    #[cfg(feature = "existing-business")]
    reports.push(worker_report_seen(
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
        seen,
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
        "orphaned": report.orphaned,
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
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let mut seen = SeenFailures::new();
    let workers = run_worker_cycle(
        path,
        &config,
        &worker_clock,
        true,
        true,
        true,
        true,
        &cancel_rx,
        &mut seen,
    )
    .await;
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
    let heartbeat_clock = worker_clock.clone();
    let heartbeat_control = config.control.clone();
    let heartbeat = tokio::spawn(async move {
        let mut seen = SeenFailures::new();
        let mut ticker = tokio::time::interval(CYCLE);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let _ = worker_report_seen(
                "jobs-heartbeat",
                None,
                write_heartbeat(&heartbeat_control, &heartbeat_clock)
                    .await
                    .map(|_| "ok".to_owned()),
                &mut seen,
            );
        }
    });
    let cycle_path = path.to_owned();
    let cycle_config = config.clone();
    let cycle_clock = worker_clock.clone();
    let (cycle_stop, cycle_cancel) = watch::channel(false);
    let mut cycle: tokio::task::JoinHandle<()> = tokio::spawn(async move {
        let mut seen = SeenFailures::new();
        let mut ticker = tokio::time::interval(CYCLE);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut ticks = 0_u64;
        loop {
            ticker.tick().await;
            let ai_due = ticks % 12 == 0;
            let _ = run_worker_cycle(
                &cycle_path,
                &cycle_config,
                &cycle_clock,
                ai_due,
                ai_due,
                ai_due,
                false,
                &cycle_cancel,
                &mut seen,
            )
            .await;
            if cancelled(&cycle_cancel) {
                break;
            }
            ticks = ticks.wrapping_add(1);
        }
    });
    let mut shutdown = Box::pin(shutdown);
    let mut cycle_done = false;
    let mut supervisor_done = false;
    let outcome = loop {
        tokio::select! {
            _ = &mut shutdown => {
                let _ = stop.send(true);
                let _ = cycle_stop.send(true);
                supervisor_done = true;
                break (&mut supervisor)
                    .await
                    .map_err(|_| "JOBS_SUPERVISOR_PANICKED")
                    .and_then(|result| result);
            }
            result = &mut supervisor => {
                supervisor_done = true;
                break result
                    .map_err(|_| "JOBS_SUPERVISOR_PANICKED")
                    .and_then(|result| result);
            }
            result = &mut cycle => {
                cycle_done = true;
                break result.map(|_| ()).map_err(|_| "JOBS_WORKER_PANICKED");
            }
        }
    };
    heartbeat.abort();
    let _ = heartbeat.await;
    if !supervisor_done {
        let _ = stop.send(true);
        if tokio::time::timeout(SHUTDOWN_GRACE, &mut supervisor).await.is_err() {
            supervisor.abort();
            let _ = supervisor.await;
        }
    }
    if !cycle_done {
        let _ = cycle_stop.send(true);
        if tokio::time::timeout(SHUTDOWN_GRACE, &mut cycle).await.is_err() {
            cycle.abort();
            let _ = cycle.await;
        }
    }
    config.close().await;
    outcome
}

#[cfg(test)]
mod tests {
    use super::{
        GRAPH_DISPATCH_OWNER_SENDER_UNAVAILABLE, GRAPH_PENDING_SQL, HEARTBEAT_UPSERT_SQL,
        HEALTH_FRESH_MILLIS, HEARTBEAT_TIMEOUT, PreviewRaw, ScannerRaw, SeenFailures,
        attachment_details, cancelled, graph_dispatch_report_seen, pass_json, worker_report_seen,
    };
    #[cfg(feature = "existing-business")]
    use super::{
        GRAPH_VIP_GRANT_UNAVAILABLE, GRAPH_VIP_LIMIT, GRAPH_VIP_SQL, graph_vip_detail,
        vip_verified,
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
    fn pass_json_includes_the_orphaned_count() {
        let mut report =
            erpx_platform_runtime_server::public::postgres::OutboxPassReport::default();
        report.orphaned = 2;
        assert_eq!(pass_json(&report)["orphaned"], serde_json::json!(2));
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
    fn graph_dispatch_report_only_when_pending() {
        let mut seen = SeenFailures::new();
        assert!(graph_dispatch_report_seen("holding-1", false, &mut seen).is_none());
        let report = graph_dispatch_report_seen("holding-1", true, &mut seen)
            .expect("pending graph dispatch is named");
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
        assert!(GRAPH_PENDING_SQL.contains("o.aggregate_type='graph_run'"));
        assert!(GRAPH_PENDING_SQL.contains("o.published_at IS NULL"));
        assert!(GRAPH_PENDING_SQL.contains("o.processed_at IS NULL"));
        assert!(GRAPH_PENDING_SQL.contains("o.dead_letter_at IS NULL"));
        assert!(GRAPH_PENDING_SQL.contains("NOT erpx_native_outbox_owned(o)"));
        assert!(GRAPH_PENDING_SQL.contains("o.graph_uncertain_at IS NULL"));
        assert!(GRAPH_PENDING_SQL.contains(
            "NOT ((o.graph_claim_token IS NULL) <> (o.graph_claim_until IS NULL))"
        ));
        assert!(GRAPH_PENDING_SQL.contains(
            "o.graph_claim_token IS NOT NULL AND o.graph_claim_until >= (extract(epoch FROM clock_timestamp()) * 1000)::bigint"
        ));
    }

    #[test]
    fn repeated_failure_is_seen_once_but_still_reported() {
        let mut seen = SeenFailures::new();
        let first: Result<String, &'static str> = Err("BILLING_DRAIN_FAILED");
        let report = worker_report_seen("billing", Some("holding-1"), first, &mut seen);
        assert_eq!(report["ok"], false);
        assert_eq!(report["code"], "BILLING_DRAIN_FAILED");
        assert!(seen.contains(&("billing".to_owned(), "BILLING_DRAIN_FAILED".to_owned())));
        let second: Result<String, &'static str> = Err("BILLING_DRAIN_FAILED");
        let report = worker_report_seen("billing", Some("holding-2"), second, &mut seen);
        assert_eq!(report["holdingId"], "holding-2");
        assert_eq!(report["ok"], false);
        assert_eq!(seen.len(), 1);
        let ok: Result<String, &'static str> = Ok("claimed=0".to_owned());
        let report = worker_report_seen("billing", Some("holding-1"), ok, &mut seen);
        assert_eq!(report["ok"], true);
        assert_eq!(seen.len(), 1);
    }

    #[test]
    fn cancelled_tracks_the_watch_flag() {
        use tokio::sync::watch;
        let (tx, rx) = watch::channel(false);
        assert!(!cancelled(&rx));
        assert!(tx.send(true).is_ok());
        assert!(cancelled(&rx));
    }

    #[test]
    fn worker_report_includes_success_detail() {
        let mut seen = SeenFailures::new();
        let ok: Result<String, &'static str> = Ok("claimed=3 completed=2".to_owned());
        let report = worker_report_seen("billing", Some("holding-1"), ok, &mut seen);
        assert_eq!(report["worker"], "billing");
        assert_eq!(report["holdingId"], "holding-1");
        assert_eq!(report["ok"], true);
        assert_eq!(report["detail"], "claimed=3 completed=2");
        let failed: Result<String, &'static str> = Err("BILLING_DRAIN_FAILED");
        let report = worker_report_seen("billing", Some("holding-1"), failed, &mut seen);
        assert_eq!(report["ok"], false);
        assert_eq!(report["code"], "BILLING_DRAIN_FAILED");
        assert!(report.get("detail").is_none());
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
    #[tokio::test]
    async fn billing_evidence_binds_holding_finance_and_fails_closed() {
        use erpx_billing_server::public::jobs::BillingJobEvidencePort;
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config =
            DatabaseConfig::from_url("postgres://user@localhost/erpx_billing_jobs_composition_test")
                .unwrap();
        let control = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        let finance = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        let evidence = super::billing_evidence(&control, &finance, "h001")
            .expect("valid holding binds evidence");
        assert!(!evidence.finance_ready().await.unwrap());
        assert!(super::billing_evidence(&control, &finance, "").is_none());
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

    #[cfg(feature = "existing-business")]
    #[test]
    fn billing_outcome_report_includes_event_and_mirror_counts() {
        use erpx_billing_server::public::jobs::DrainOutcome;
        let outcome = DrainOutcome {
            claimed: 3,
            completed: 2,
            rescheduled: 1,
            attention: 0,
            events_applied: 4,
            events_rescheduled: 1,
            mirrored: 5,
            skipped_locked: false,
        };
        assert_eq!(
            super::billing_outcome_report(&outcome),
            "claimed=3 completed=2 rescheduled=1 attention=0 eventsApplied=4 eventsRescheduled=1 mirrored=5 skippedLocked=false"
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn billing_gate_rejects_dual_loop_before_dispatch() {
        assert_eq!(
            super::billing_promptpay(false, true, true),
            Err(super::BILLING_NATIVE_EXCLUSIVE_OWNER_REQUIRED)
        );
        assert_eq!(
            super::BILLING_NATIVE_EXCLUSIVE_OWNER_REQUIRED,
            "BILLING_NATIVE_EXCLUSIVE_OWNER_REQUIRED"
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn billing_gate_rejects_non_sandbox_before_claims() {
        assert_eq!(
            super::billing_promptpay(true, false, true),
            Err(super::BILLING_SANDBOX_PROVIDER_UNAVAILABLE)
        );
        assert_eq!(
            super::BILLING_SANDBOX_PROVIDER_UNAVAILABLE,
            "BILLING_SANDBOX_PROVIDER_UNAVAILABLE"
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn billing_gate_passes_promptpay_only_when_exclusive_sandbox() {
        assert_eq!(super::billing_promptpay(true, true, true), Ok(true));
        assert_eq!(super::billing_promptpay(true, true, false), Ok(false));
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn billing_owner_selection_requires_exact_rust_sandbox() {
        assert_eq!(super::billing_drain_owner(None), Ok(false));
        assert_eq!(super::billing_drain_owner(Some("typescript")), Ok(false));
        assert_eq!(super::billing_drain_owner(Some("rust-sandbox")), Ok(true));
        assert_eq!(
            super::billing_drain_owner(Some("native")),
            Err(super::BILLING_DRAIN_OWNER_INVALID)
        );
        assert_eq!(
            super::billing_drain_owner(Some("")),
            Err(super::BILLING_DRAIN_OWNER_INVALID)
        );
        assert_eq!(
            super::BILLING_DRAIN_OWNER_INVALID,
            "BILLING_DRAIN_OWNER_INVALID"
        );
    }

    #[cfg(feature = "legal-document-worker")]
    #[test]
    fn legal_documents_owner_selection_defaults_to_typescript() {
        assert_eq!(super::legal_documents_owner(None), Ok(false));
        assert_eq!(super::legal_documents_owner(Some("typescript")), Ok(false));
        assert_eq!(super::legal_documents_owner(Some("rust")), Ok(true));
        assert_eq!(
            super::legal_documents_owner(Some("")),
            Err(super::LEGAL_DOCUMENTS_OWNER_INVALID)
        );
        assert_eq!(
            super::legal_documents_owner(Some("native")),
            Err(super::LEGAL_DOCUMENTS_OWNER_INVALID)
        );
        assert_eq!(
            super::LEGAL_DOCUMENTS_OWNER_INVALID,
            "LEGAL_DOCUMENTS_OWNER_INVALID"
        );
    }

    #[cfg(feature = "legal-document-worker")]
    #[test]
    fn legal_documents_config_mapping_fails_closed() {
        assert_eq!(
            super::legal_documents_config_from(Ok("/reviewed/legal-runtime.json".to_owned())),
            Ok(Some("/reviewed/legal-runtime.json".to_owned()))
        );
        assert_eq!(
            super::legal_documents_config_from(Err(std::env::VarError::NotPresent)),
            Ok(None)
        );
        assert_eq!(
            super::legal_documents_config_from(Ok(String::new())),
            Err("LEGAL_RUNTIME_WORKER_CONFIGURATION_INVALID")
        );
        assert_eq!(
            super::legal_documents_config_from(Err(std::env::VarError::NotUnicode(
                std::ffi::OsString::from("x")
            ))),
            Err("LEGAL_RUNTIME_WORKER_CONFIGURATION_INVALID")
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn billing_gate_inactive_without_owner_despite_config() {
        assert_eq!(super::billing_gate(None, true, true, true), Ok(None));
        assert_eq!(
            super::billing_gate(Some("typescript"), true, true, true),
            Ok(None)
        );
        assert_eq!(
            super::billing_gate(Some("rust-sandbox"), true, true, true),
            Ok(Some(true))
        );
        assert_eq!(
            super::billing_gate(Some("rust-sandbox"), true, true, false),
            Ok(Some(false))
        );
        assert_eq!(
            super::billing_gate(Some("rust-sandbox"), false, true, true),
            Err(super::BILLING_NATIVE_EXCLUSIVE_OWNER_REQUIRED)
        );
        assert_eq!(
            super::billing_gate(Some("rust-sandbox"), true, false, true),
            Err(super::BILLING_SANDBOX_PROVIDER_UNAVAILABLE)
        );
        assert_eq!(
            super::billing_gate(Some("bogus"), true, true, true),
            Err(super::BILLING_DRAIN_OWNER_INVALID)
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

    #[cfg(feature = "existing-business")]
    #[test]
    fn graph_wake_config_is_bounded_and_unique_per_batch() {
        use erpx_platform_runtime_server::public::postgres::PgTransactionError;
        use erpx_platform_shared_server::public::{BusinessError, FailureKind};
        let first = super::graph_wake_config();
        assert!(first.validate().is_ok());
        assert_eq!(first.limit, super::GRAPH_WAKE_LIMIT);
        assert_eq!(super::GRAPH_WAKE_LIMIT, 10);
        assert_eq!(first.claim_span_ms, 60_000);
        assert_eq!(first.lease_span_ms, 600_000);
        let second = super::graph_wake_config();
        assert!(second.validate().is_ok());
        assert_eq!(first.worker_id, second.worker_id);
        assert_ne!(first.owner_token, second.owner_token);
        assert_eq!(
            super::graph_wake_error_code(PgTransactionError::Business(BusinessError::new(
                FailureKind::Conflict,
                "GRAPH_WAKE_INVALID",
                "Invalid wake configuration.",
            ))),
            "GRAPH_WAKE_INVALID"
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn graph_wake_detail_counts_each_kind() {
        use crate::graph_wake::{CancelReason, DeferredReason, WakeKind, WakeReport};
        fn report(kind: WakeKind) -> WakeReport {
            WakeReport {
                company: "company-1".to_owned(),
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                run_key: "run-1".to_owned(),
                timer_key: "timer-1".to_owned(),
                node_id: "wait".to_owned(),
                kind,
                claim_fence: 1,
                lease_fence: None,
            }
        }
        let reports = vec![
            report(WakeKind::Resumed),
            report(WakeKind::ResumedReplayed),
            report(WakeKind::Deferred {
                reason: DeferredReason::NotDue,
            }),
            report(WakeKind::Cancelled {
                reason: CancelReason::RunMissing,
            }),
            report(WakeKind::Stale),
            report(WakeKind::Resumed),
        ];
        assert_eq!(
            super::graph_wake_detail(&reports),
            "claimed=6 resumed=2 replayed=1 deferred=1 cancelled=1 stale=1"
        );
        assert_eq!(
            super::graph_wake_detail(&[]),
            "claimed=0 resumed=0 replayed=0 deferred=0 cancelled=0 stale=0"
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn vip_candidates_match_only_approved_cursor_runs() {
        assert!(GRAPH_VIP_SQL.contains("FROM workflow_graph_approvals a"));
        assert!(GRAPH_VIP_SQL.contains("JOIN workflow_graph_runs r"));
        assert!(GRAPH_VIP_SQL.contains("a.state->>'status'='approved'"));
        assert!(GRAPH_VIP_SQL.contains("a.state->>'decision'='approve'"));
        assert!(GRAPH_VIP_SQL.contains("r.cursor_node=a.node_id"));
        assert!(GRAPH_VIP_SQL.contains("r.status IN ('pending','running','paused')"));
        assert!(GRAPH_VIP_SQL.contains("r.lease_until IS NULL OR r.lease_until<"));
        assert!(GRAPH_VIP_SQL.contains("LIMIT $1"));
        assert_eq!(GRAPH_VIP_LIMIT, 10);
        assert_eq!(
            GRAPH_VIP_GRANT_UNAVAILABLE,
            "GRAPH_APPROVED_VIP_GRANT_SOURCE_UNAVAILABLE"
        );
        assert_eq!(graph_vip_detail(0, 0), "candidates=0 verified=0");
        assert_eq!(graph_vip_detail(3, 1), "candidates=3 verified=1");
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn vip_verified_requires_current_approval_and_decision() {
        assert!(vip_verified(true, true, true, true, Some(100), 200, 1, 150));
        assert!(vip_verified(true, true, true, true, Some(150), 200, 1, 150));
        assert!(!vip_verified(true, true, true, true, Some(100), 200, 1, 200));
        assert!(!vip_verified(true, true, true, true, Some(151), 200, 1, 150));
        assert!(!vip_verified(true, true, true, true, None, 200, 1, 150));
        assert!(!vip_verified(false, true, true, true, Some(100), 200, 1, 150));
        assert!(!vip_verified(true, false, true, true, Some(100), 200, 1, 150));
        assert!(!vip_verified(true, true, false, true, Some(100), 200, 1, 150));
        assert!(!vip_verified(true, true, true, false, Some(100), 200, 1, 150));
        assert!(!vip_verified(true, true, true, true, Some(100), 200, 0, 150));
        assert!(!vip_verified(true, true, true, true, Some(100), 200, 1, 0));
    }
}
