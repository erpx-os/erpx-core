//! Native `request.ai.prepare` drain use case.
//!
//! The caller owns the single serializable Holding transaction and the
//! commit/rollback. This layer claims each due proposal, rechecks Records
//! authority (live assignment grant plus the requester's/assignee's own
//! request row and version), calls the injected provider, writes the
//! result/usage rows and clears the two Workflow-owned assertion keys in the
//! same unit. A per-item stale/failed outcome is recorded on the proposal;
//! only persistence failures abort the drain for a caller retry.
use crate::domain::request_ai_drain::{ClaimedProposal, DrainedActor, RequestSnapshot};
use crate::domain::request_ai_drain as domain;
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

/// Provider output for one claimed proposal. `result_json` must satisfy the
/// retained `requestAiResult` shape; tokens are bounded non-negative counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderOutput {
    pub result_json: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

impl ProviderOutput {
    pub fn new(result_json: String, input_tokens: i64, output_tokens: i64) -> Self {
        Self {
            result_json,
            input_tokens,
            output_tokens,
        }
    }
}

pub type ProviderFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProviderOutput, BusinessError>> + Send + 'a>>;

/// Owner-injected AI call. Composition supplies the real transport; the
/// focused PG test supplies a canned success/failure. The provider never
/// touches the database.
pub trait RequestAiProvider: Send + Sync {
    fn generate<'a>(
        &'a self,
        proposal: &'a ClaimedProposal,
        request: &'a RequestSnapshot,
    ) -> ProviderFuture<'a>;
}

pub trait RequestAiDrainStore: Send {
    fn in_transaction(&self) -> bool;
    fn due_rows<'a>(
        &'a mut self,
        now: i64,
        request_id: Option<&'a str>,
    ) -> impl Future<Output = Result<Vec<String>, BusinessError>> + Send + 'a;
    fn claim<'a>(
        &'a mut self,
        proposal_id: &'a str,
        lease: &'a str,
        now: i64,
    ) -> impl Future<Output = Result<Option<ClaimedProposal>, BusinessError>> + Send + 'a;
    fn live_grant<'a>(
        &'a mut self,
        actor: &'a DrainedActor,
    ) -> impl Future<Output = Result<bool, BusinessError>> + Send + 'a;
    fn request_snapshot<'a>(
        &'a mut self,
        request_id: &'a str,
        company_id: &'a str,
    ) -> impl Future<Output = Result<Option<RequestSnapshot>, BusinessError>> + Send + 'a;
    fn write_ready<'a>(
        &'a mut self,
        proposal_id: &'a str,
        lease: &'a str,
        company_id: &'a str,
        result_json: &'a str,
        now: i64,
    ) -> impl Future<Output = Result<bool, BusinessError>> + Send + 'a;
    fn write_usage_succeeded<'a>(
        &'a mut self,
        proposal_id: &'a str,
        company_id: &'a str,
        input_tokens: i64,
        output_tokens: i64,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send + 'a;
    fn write_changed<'a>(
        &'a mut self,
        proposal_id: &'a str,
        lease: &'a str,
        company_id: &'a str,
        state: &'a str,
        message: &'a str,
        now: i64,
    ) -> impl Future<Output = Result<bool, BusinessError>> + Send + 'a;
    fn write_usage_failed<'a>(
        &'a mut self,
        proposal_id: &'a str,
        company_id: &'a str,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send + 'a;
    fn sweep_expired<'a>(
        &'a mut self,
        now: i64,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send + 'a;
    fn clear_success_assertions<'a>(
        &'a mut self,
        lease: &'a str,
    ) -> impl Future<Output = Result<(), BusinessError>> + Send + 'a;
}

/// Per-drain counts. A replay after a completed drain reports zeros.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DrainOutcome {
    pub processed: usize,
    pub succeeded: usize,
    pub stale: usize,
    pub failed: usize,
}

/// Job-level view of one native drain unit. The jobs runtime logs and
/// aggregates this instead of depending on the unit's raw counters.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DrainJobReport {
    pub processed: usize,
    pub succeeded: usize,
    pub stale: usize,
    pub failed: usize,
}

impl From<DrainOutcome> for DrainJobReport {
    fn from(value: DrainOutcome) -> Self {
        Self {
            processed: value.processed,
            succeeded: value.succeeded,
            stale: value.stale,
            failed: value.failed,
        }
    }
}

impl DrainJobReport {
    /// Whether the unit claimed any proposal. A `false` result means the next
    /// durable tick has no caught-up work for this filter.
    pub fn has_work(&self) -> bool {
        self.processed > 0
    }

    /// Whether every claimed proposal reached `ready` in this unit.
    pub fn all_succeeded(&self) -> bool {
        self.processed > 0 && self.succeeded == self.processed
    }
}

/// Whether a failed drain unit should be handed back to the durable runner.
/// Only persistence/unavailability failures are retryable; caller input and
/// clock errors are not.
pub fn should_retry(error: &BusinessError) -> bool {
    matches!(
        error.code,
        "REQUEST_AI_DRAIN_UNAVAILABLE" | "REQUEST_AI_DRAIN_TRANSACTION_REQUIRED"
    )
}

fn failed_message(error: &BusinessError) -> &'static str {
    if domain::is_stale_code(error.code) {
        error.message
    } else {
        "AI could not prepare a valid suggestion. Continue manually or retry."
    }
}

fn failure_state(error: &BusinessError) -> &'static str {
    if domain::is_stale_code(error.code) {
        "stale"
    } else {
        "failed"
    }
}

async fn run_one<S: RequestAiDrainStore>(
    store: &mut S,
    proposal_id: &str,
    now: i64,
    provider: &impl RequestAiProvider,
) -> Result<Option<&'static str>, BusinessError> {
    let lease = domain::lease_token(now, proposal_id);
    let Some(claimed) = store.claim(proposal_id, &lease, now).await? else {
        return Ok(None);
    };
    run_claimed(store, &claimed, &lease, now, provider).await
}

async fn run_claimed<S: RequestAiDrainStore>(
    store: &mut S,
    claimed: &ClaimedProposal,
    lease: &str,
    now: i64,
    provider: &impl RequestAiProvider,
) -> Result<Option<&'static str>, BusinessError> {
    let actor = match domain::parse_actor(&claimed.actor_json) {
        Ok(actor) => actor,
        Err(error) => {
            return record_failure(
                store,
                &claimed.id,
                lease,
                &claimed.company_id,
                "failed",
                error.message,
                now,
            )
            .await
            .map(|()| Some("failed"));
        }
    };
    if actor.company_id != claimed.company_id
        || !store.live_grant(&actor).await?
    {
        return record_stale(
            store,
            &claimed.id,
            lease,
            &claimed.company_id,
            "Your access changed. Review the request before retrying.",
            now,
        )
        .await
        .map(|()| Some("stale"));
    }
    let Some(snapshot) = store.request_snapshot(
        &claimed.request_id,
        &claimed.company_id,
    )
    .await?
    else {
        return record_stale(
            store,
            &claimed.id,
            lease,
            &claimed.company_id,
            "The request or provider changed. Prepare a fresh suggestion.",
            now,
        )
        .await
        .map(|()| Some("stale"));
    };
    let allowed = snapshot.requester_user_id == actor.user_id
        || snapshot.assignee_user_id.as_deref() == Some(actor.user_id.as_str());
    if !allowed {
        return record_stale(
            store,
            &claimed.id,
            lease,
            &claimed.company_id,
            "Only a person preparing or handling this step can request AI suggestions.",
            now,
        )
        .await
        .map(|()| Some("stale"));
    }
    if snapshot.version != claimed.source_version {
        return record_stale(
            store,
            &claimed.id,
            lease,
            &claimed.company_id,
            "The request or provider changed. Prepare a fresh suggestion.",
            now,
        )
        .await
        .map(|()| Some("stale"));
    }
    let output = match provider.generate(claimed, &snapshot).await {
        Ok(output) => output,
        Err(error) => {
            let state = failure_state(&error);
            let message = failed_message(&error);
            return record_failure(
                store,
                &claimed.id,
                lease,
                &claimed.company_id,
                state,
                message,
                now,
            )
            .await
            .map(|()| Some(state));
        }
    };
    if output.input_tokens < 0 || output.output_tokens < 0 {
        return record_failure(
            store,
            &claimed.id,
            lease,
            &claimed.company_id,
            "failed",
            "AI could not prepare a valid suggestion. Continue manually or retry.",
            now,
        )
        .await
        .map(|()| Some("failed"));
    }
    if domain::validate_result_json(&output.result_json).is_err() {
        return record_failure(
            store,
            &claimed.id,
            lease,
            &claimed.company_id,
            "failed",
            "AI could not prepare a valid suggestion. Continue manually or retry.",
            now,
        )
        .await
        .map(|()| Some("failed"));
    }
    if !store.write_ready(
        &claimed.id,
        lease,
        &claimed.company_id,
        &output.result_json,
        now,
    )
    .await?
    {
        return Ok(None);
    }
    store.write_usage_succeeded(
        &claimed.id,
        &claimed.company_id,
        output.input_tokens,
        output.output_tokens,
    )
    .await?;
    store.clear_success_assertions(lease).await?;
    Ok(Some("ready"))
}

async fn record_stale<S: RequestAiDrainStore>(
    store: &mut S,
    proposal_id: &str,
    lease: &str,
    company_id: &str,
    message: &'static str,
    now: i64,
) -> Result<(), BusinessError> {
    record_failure(store, proposal_id, lease, company_id, "stale", message, now).await
}

async fn record_failure<S: RequestAiDrainStore>(
    store: &mut S,
    proposal_id: &str,
    lease: &str,
    company_id: &str,
    state: &str,
    message: &str,
    now: i64,
) -> Result<(), BusinessError> {
    if store.write_changed(proposal_id, lease, company_id, state, message, now)
        .await?
    {
        store.write_usage_failed(proposal_id, company_id).await?;
    }
    Ok(())
}

/// Drain due `request_ai_proposals` on the caller's transaction.
///
/// `request_id` filters one request (`None` drains every due proposal);
/// `now` is the caller clock in milliseconds. The provider is called once
/// per claimed row while the lease is held. Sweeps for expired running
/// proposals and orphaned reserved usage always run in the same unit,
/// matching the retained `drainRequestAi` tail.
pub async fn drain_request_ai<S: RequestAiDrainStore>(
    store: &mut S,
    request_id: Option<&str>,
    now: i64,
    provider: &impl RequestAiProvider,
) -> Result<DrainOutcome, BusinessError> {
    let filter = domain::validate_request_filter(request_id)?;
    let now = domain::validate_now(now)?;
    if !store.in_transaction() {
        return Err(domain::transaction_required());
    }
    let due = store.due_rows(now, filter.as_deref()).await?;
    let mut outcome = DrainOutcome::default();
    for proposal_id in due {
        match run_one(store, &proposal_id, now, provider).await? {
            None => {}
            Some("ready") => {
                outcome.processed += 1;
                outcome.succeeded += 1;
            }
            Some("stale") => {
                outcome.processed += 1;
                outcome.stale += 1;
            }
            Some(_) => {
                outcome.processed += 1;
                outcome.failed += 1;
            }
        }
    }
    store.sweep_expired(now).await?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StaticProvider {
        output: Result<ProviderOutput, BusinessError>,
    }

    impl RequestAiProvider for StaticProvider {
        fn generate<'a>(
            &'a self,
            _proposal: &'a ClaimedProposal,
            _request: &'a RequestSnapshot,
        ) -> ProviderFuture<'a> {
            let output = self.output.clone();
            Box::pin(async move { output })
        }
    }

    #[test]
    fn job_report_aggregates_a_drain_outcome() {
        let report = DrainJobReport::from(DrainOutcome {
            processed: 3,
            succeeded: 2,
            stale: 1,
            failed: 0,
        });
        assert_eq!(report.processed, 3);
        assert_eq!(report.succeeded, 2);
        assert!(report.has_work());
        assert!(!report.all_succeeded());

        let empty = DrainJobReport::from(DrainOutcome::default());
        assert!(!empty.has_work());
        assert!(!empty.all_succeeded());

        let all_ready = DrainJobReport::from(DrainOutcome {
            processed: 2,
            succeeded: 2,
            stale: 0,
            failed: 0,
        });
        assert!(all_ready.has_work());
        assert!(all_ready.all_succeeded());
    }

    #[test]
    fn only_persistence_failures_are_retryable() {
        let unavailable = domain::drain_unavailable();
        assert!(should_retry(&unavailable));
        let transaction = domain::transaction_required();
        assert!(should_retry(&transaction));
        assert!(!should_retry(&domain::request_filter_invalid()));
        assert!(!should_retry(&domain::now_invalid()));
    }

    #[test]
    fn failure_classification_matches_the_retained_stale_list() {
        let stale = BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "AI_STALE",
            "stale",
        );
        assert_eq!(failure_state(&stale), "stale");
        assert_eq!(failed_message(&stale), "stale");
        let failed = BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Unavailable,
            "AI_UNAVAILABLE",
            "down",
        );
        assert_eq!(failure_state(&failed), "failed");
        assert_eq!(
            failed_message(&failed),
            "AI could not prepare a valid suggestion. Continue manually or retry."
        );
    }
}
